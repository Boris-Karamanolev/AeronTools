import Foundation
import AppKit
import CoreGraphics
import Observation

// MARK: - Wireless Virtual Display & Streaming Coordinator

@Observable
@MainActor
public final class WirelessDisplayManager {
    public static let shared = WirelessDisplayManager()

    // MARK: - Persistent Settings
    // Stored in the shared engine preferences (`wirelessDisplay`, see AppPreferencesStore).

    @ObservationIgnored private let prefs = AppPreferencesStore.shared
    private var settings: CoreWirelessDisplaySettings { prefs.values.wirelessDisplay }

    var connectionMode: CoreWirelessConnectionMode {
        get { settings.connectionMode }
        set {
            prefs.update { $0.wirelessDisplay.connectionMode = newValue }
            if newValue == .hotspotScreenOnly {
                captivePortalBypassEnabled = true
            }
        }
    }

    var serverPort: UInt16 {
        get { (1024...65535).contains(settings.serverPort) ? settings.serverPort : 8080 }
        set { prefs.update { $0.wirelessDisplay.serverPort = newValue } }
    }

    var captivePortalBypassEnabled: Bool {
        get { settings.captivePortalBypass }
        set {
            prefs.update { $0.wirelessDisplay.captivePortalBypass = newValue }
            syncLiveServerConfig()
        }
    }

    /// What is streamed and how. The connection settings in it are changed through the properties above,
    /// which also act on the change.
    var config: CoreWirelessDisplaySettings {
        get { settings }
        set {
            let oldValue = settings
            prefs.update { $0.wirelessDisplay = newValue }
            syncLiveConfig(from: oldValue)
        }
    }

    // MARK: - Runtime State

    private(set) var isStreaming: Bool = false {
        didSet { DisplayStateModel.shared.updateCaffeine() }
    }
    private(set) var isStartingOrStopping: Bool = false

    private(set) var previewImage: CGImage?
    private(set) var measuredFPS: Double = 0
    private(set) var frameKB: Int = 0
    private(set) var activeDisplayID: CGDirectDisplayID?

    private(set) var networkInterfaces: [NetworkInterfaceAddress] = []
    private(set) var hasScreenRecordingPermission: Bool = false
    /// The random token of the running session. The stream server refuses every request without it,
    /// so it is part of the address the user opens. Nil while nothing is streaming.
    private(set) var sessionToken: String?

    private(set) var diagnostics: [DiagnosticEntry] = []

    // MARK: - Subsystems

    @ObservationIgnored private let virtualDisplayManager = VirtualDisplayManager()
    @ObservationIgnored private let webServer: StreamingWebServer
    @ObservationIgnored private let touchManager: TouchInjectionManager
    @ObservationIgnored private var pipeline: ScreenCapturePipeline?
    /// Bumped by every start, stop, and rebuild. Async work that resumes with an older value has been
    /// superseded and must discard what it created instead of installing it.
    @ObservationIgnored private var sessionGeneration: UInt64 = 0
    /// The most recently scheduled rebuild; rebuilds run one at a time.
    @ObservationIgnored private var rebuildTask: Task<Void, Never>?
    @ObservationIgnored private let previewVisibilityLock = NSLock()
    @ObservationIgnored private nonisolated(unsafe) var _isPreviewVisible: Bool = false
    /// Exists while the hotspot bridge is set up. Deleting it makes the helper started with the bridge
    /// take the redirect and the address alias down again.
    @ObservationIgnored private var hotspotBridgeSentinel: URL?

    private init() {
        let server = StreamingWebServer()
        webServer = server
        // A viewer that goes away mid-press can't send the "up"; the injector asks the server who is left.
        touchManager = TouchInjectionManager(hasActiveViewers: { server.hasActiveViewers() })

        guard !AppDelegate.isRunningTests else { return }

        refreshPermissions()
        refreshNetworkInterfaces()
        setupCallbacks()
    }

    // MARK: - Computed Properties

    var primaryStreamURL: String {
        streamURL(host: networkInterfaces.first?.ipAddress ?? "127.0.0.1")
    }

    /// The address for the Tesla browser once the hotspot bridge is configured.
    var hotspotStreamURL: String {
        streamURL(host: HotspotBridge.aliasAddress)
    }

    /// The viewer's address on `host`. While a session runs it carries that session's token.
    private func streamURL(host: String) -> String {
        Self.streamURL(host: host, port: serverPort, sessionToken: sessionToken)
    }

    nonisolated static func streamURL(host: String, port: UInt16, sessionToken: String?) -> String {
        let base = "http://\(host):\(port)"
        guard let sessionToken, !sessionToken.isEmpty else { return base }
        return "\(base)/?\(StreamRequestRouter.tokenQueryKey)=\(sessionToken)"
    }

    var hasActiveVirtualDisplay: Bool {
        isStreaming && virtualDisplayManager.activeDisplayID != nil
    }

    func setPreviewVisible(_ visible: Bool) {
        previewVisibilityLock.lock()
        _isPreviewVisible = visible
        previewVisibilityLock.unlock()
    }

    nonisolated private func isPreviewCurrentlyVisible() -> Bool {
        previewVisibilityLock.lock()
        defer { previewVisibilityLock.unlock() }
        return _isPreviewVisible
    }

    // MARK: - Live Config Sync

    private func syncLiveServerConfig() {
        touchManager.updateTarget(displayID: activeDisplayID, isEnabled: config.allowTouch)
        guard isStreaming else { return }
        webServer.updateConfiguration(
            config: config,
            captivePortalBypass: captivePortalBypassEnabled
        )
    }

    private func syncLiveConfig(from oldConfig: CoreWirelessDisplaySettings) {
        touchManager.updateTarget(displayID: activeDisplayID, isEnabled: config.allowTouch)
        guard isStreaming else { return }
        pipeline?.jpegQuality = config.jpegQuality
        syncLiveServerConfig()

        let needsRebuild =
            oldConfig.preset != config.preset ||
            oldConfig.scale != config.scale ||
            oldConfig.source != config.source ||
            oldConfig.fps != config.fps

        if needsRebuild {
            scheduleRebuild()
        }
    }

    /// Queues a rebuild behind any in-flight one. Rapid config changes coalesce: superseded
    /// rebuilds are skipped, and one already in flight discards its result when it finishes.
    private func scheduleRebuild() {
        sessionGeneration &+= 1
        let generation = sessionGeneration
        let previous = rebuildTask
        rebuildTask = Task { @MainActor [weak self] in
            await previous?.value
            guard let self, generation == self.sessionGeneration else { return }
            await self.rebuildPipelineWhileStreaming(generation: generation)
        }
    }

    // MARK: - Callbacks

    private func setupCallbacks() {
        webServer.onLog = { [weak self] level, msg in
            Task { @MainActor [weak self] in
                self?.log(level, msg)
            }
        }

        webServer.onListenerFailure = { [weak self] message in
            Task { @MainActor [weak self] in
                guard let self, self.isStreaming else { return }
                self.log(.error, "Web server failed: \(message)")
                await self.stopSession()
            }
        }

        let touchMgr = self.touchManager
        webServer.onTouchEvent = { payload in
            // Direct low-latency injection on `touchManager.eventQueue` without waiting for `@MainActor`
            touchMgr.injectTouch(payload)
        }

        // macOS posts no notification for Screen Recording changes; they're made in System Settings,
        // so re-check whenever the user comes back to the app.
        NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { WirelessDisplayManager.shared.refreshPermissions() }
        }
    }

    // MARK: - Permissions & Network Discovery

    func refreshPermissions() {
        hasScreenRecordingPermission = CGPreflightScreenCaptureAccess()
    }

    func requestScreenRecordingPermission() {
        _ = CGRequestScreenCaptureAccess()
        refreshPermissions()
        log(.info, "Requested Screen Recording permission. Enable Aeron Tools in System Settings > Privacy & Security.")
    }

    func refreshNetworkInterfaces() {
        networkInterfaces = NetworkEnvironmentService.activeIPv4Interfaces()
    }

    // MARK: - Session Control

    func toggleSession() {
        Task { @MainActor in
            if isStreaming {
                await stopSession()
            } else {
                await startSession()
            }
        }
    }

    func startSession() async {
        guard !isStreaming, !isStartingOrStopping else { return }
        isStartingOrStopping = true
        defer {
            isStartingOrStopping = false
            StatusBarController.shared.updateIcon()
        }

        refreshPermissions()
        refreshNetworkInterfaces()

        if !hasScreenRecordingPermission {
            _ = CGRequestScreenCaptureAccess()
            refreshPermissions()
        }

        log(.info, "Starting Wireless Display (\(config.preset.shortName)) in [\(connectionMode.title)] mode…")

        sessionGeneration &+= 1
        let generation = sessionGeneration
        let (displayID, createdPipeline, createdVirtualDisplay) = await createAndStartPipeline(for: config)
        guard generation == sessionGeneration else {
            await discardSupersededPipeline(createdPipeline, virtualDisplay: createdVirtualDisplay)
            return
        }
        self.activeDisplayID = displayID
        self.pipeline = createdPipeline
        self.touchManager.updateTarget(displayID: displayID, isEnabled: config.allowTouch)

        // The port is only known to be free once the listener reports ready, so the session isn't
        // called started before that.
        let token = StreamRequestRouter.makeSessionToken()
        do {
            try await webServer.start(
                port: serverPort,
                pipeline: createdPipeline,
                config: config,
                captivePortalBypass: captivePortalBypassEnabled,
                sessionToken: token
            )
        } catch {
            // A stop while the listener was starting has already torn the session down.
            guard generation == sessionGeneration else { return }
            log(.error, "Failed to start web server on port \(serverPort): \(error.localizedDescription)")
            await stopSession()
            return
        }
        guard generation == sessionGeneration else { return }
        sessionToken = token
        isStreaming = true
        DisplayStateModel.shared.refreshDisplays()
        log(.success, "Wireless Display ready at \(primaryStreamURL)")
    }

    func stopSession() async {
        guard isStreaming || pipeline != nil || virtualDisplayManager.activeDisplayID != nil else { return }
        isStartingOrStopping = true
        defer {
            isStartingOrStopping = false
            StatusBarController.shared.updateIcon()
        }

        // Invalidate any in-flight rebuild so it tears down its pipeline instead of installing it.
        sessionGeneration &+= 1

        // Safety check: if the built-in MacBook screen was turned off and no physical external displays
        // are connected, restore the built-in screen before detaching the virtual display.
        let displayModel = DisplayStateModel.shared
        if displayModel.isBuiltinTurnedOff && !displayModel.hasExternalDisplays {
            displayModel.turnOnBuiltin()
            log(.info, "Restored built-in MacBook display before detaching wireless screen.")
        }

        webServer.stop()
        // No viewer can reach the session any more, so nothing else would let go of a held button.
        touchManager.releaseHeldButtonAndWait()
        removeHotspotBridge()

        if let existingPipeline = pipeline {
            await existingPipeline.stop()
        }
        pipeline = nil
        virtualDisplayManager.destroyVirtualDisplay()

        previewImage = nil
        measuredFPS = 0
        frameKB = 0
        activeDisplayID = nil
        sessionToken = nil
        isStreaming = false

        displayModel.refreshDisplays()
        log(.info, "Stopped Wireless Display session and detached virtual display.")
    }

    /// Synchronous teardown used during `applicationWillTerminate`.
    func stopSessionForTermination() {
        webServer.stop()
        touchManager.releaseHeldButtonAndWait()
        removeHotspotBridge()
        virtualDisplayManager.destroyVirtualDisplay()
        pipeline = nil
        activeDisplayID = nil
        sessionToken = nil
        isStreaming = false
    }

    private func rebuildPipelineWhileStreaming(generation: UInt64) async {
        guard isStreaming else { return }

        // Released while the display it was pressed on still exists.
        touchManager.releaseHeldButtonAndWait()
        if let existing = pipeline {
            await existing.stop()
        }
        // A stop or newer rebuild during the await above owns the session state now.
        guard generation == sessionGeneration else { return }
        pipeline = nil
        virtualDisplayManager.destroyVirtualDisplay()
        previewImage = nil
        measuredFPS = 0
        frameKB = 0
        activeDisplayID = nil

        let (displayID, newPipeline, newVirtualDisplay) = await createAndStartPipeline(for: config)
        guard generation == sessionGeneration else {
            await discardSupersededPipeline(newPipeline, virtualDisplay: newVirtualDisplay)
            return
        }
        activeDisplayID = displayID
        pipeline = newPipeline
        touchManager.updateTarget(displayID: displayID, isEnabled: config.allowTouch)

        webServer.updatePipeline(newPipeline)
        syncLiveServerConfig()
    }

    /// Stops a pipeline whose session was stopped or superseded while it was starting, so its
    /// capture doesn't keep encoding frames in the background. The virtual display is only
    /// destroyed if it is still the one this pipeline created; virtual display IDs can be reused,
    /// so identity is compared rather than the display ID.
    private func discardSupersededPipeline(_ stalePipeline: ScreenCapturePipeline, virtualDisplay: NSObject?) async {
        await stalePipeline.stop()
        if let virtualDisplay, virtualDisplayManager.activeDisplay?.backingObject === virtualDisplay {
            virtualDisplayManager.destroyVirtualDisplay()
        }
    }

    private func createAndStartPipeline(
        for config: CoreWirelessDisplaySettings
    ) async -> (CGDirectDisplayID, ScreenCapturePipeline, virtualDisplay: NSObject?) {
        var createdVirtualDisplay: NSObject?
        let targetDisplayID: CGDirectDisplayID
        if config.source == .virtualExtended {
            if let vID = virtualDisplayManager.createVirtualDisplay(
                name: "Aeron Tools Wireless",
                config: config
            ) {
                targetDisplayID = vID
                createdVirtualDisplay = virtualDisplayManager.activeDisplay?.backingObject
                log(.success, "Created Virtual Display (ID \(vID)) · \(config.logicalWidth)×\(config.logicalHeight)")
            } else {
                targetDisplayID = CGMainDisplayID()
                log(.warning, "Virtual Display unavailable; mirroring MacBook Screen (\(targetDisplayID)) instead.")
            }
        } else {
            targetDisplayID = CGMainDisplayID()
            log(.info, "Mirroring MacBook Screen (\(targetDisplayID)).")
        }

        try? await Task.sleep(nanoseconds: 150_000_000)

        let server = self.webServer
        let callbacks = ScreenCapturePipeline.Callbacks(
            onEncodedFrame: { data, index in
                server.notifyNewFrame(data: data, index: index)
            },
            hasActiveViewers: {
                server.hasActiveViewers()
            },
            shouldGeneratePreview: { [weak self] in
                self?.isPreviewCurrentlyVisible() ?? false
            },
            onPreviewFrame: { [weak self] cgImg, fps, bytes in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if let cgImg {
                        self.previewImage = cgImg
                    }
                    self.measuredFPS = fps
                    self.frameKB = max(1, bytes / 1024)
                }
            },
            onCaptureStopped: { [weak self] stopped, message in
                Task { @MainActor [weak self] in
                    await self?.captureStopped(stopped, message: message)
                }
            }
        )
        let newPipeline = ScreenCapturePipeline(
            targetDisplayID: targetDisplayID,
            width: config.preset.width,
            height: config.preset.height,
            fps: Int(config.fps),
            jpegQuality: config.jpegQuality,
            callbacks: callbacks
        )

        do {
            try await newPipeline.start()
            log(.success, "ScreenCaptureKit pipeline active at \(config.fps) FPS.")
        } catch {
            log(.warning, "Live capture awaiting Screen Recording permission (\(error.localizedDescription)). Serving test pattern.")
        }

        return (targetDisplayID, newPipeline, createdVirtualDisplay)
    }

    /// The system ended a pipeline's capture. If that pipeline is the session's, the session has no
    /// picture left to send, so it stops and says why instead of going on showing "Streaming".
    private func captureStopped(_ stopped: ScreenCapturePipeline, message: String) async {
        guard stopped === pipeline else {
            // A pipeline that was being replaced or thrown away.
            log(.warning, "Screen capture ended: \(message)")
            return
        }
        log(.error, "Screen capture stopped: \(message). Wireless Display was turned off.")
        await stopSession()
    }

    // MARK: - Tesla Hotspot Bridge Helper (`198.18.0.1` Alias)

    /// Adds the `198.18.0.1` alias and a port-80 redirect for the Tesla browser, after an administrator
    /// prompt. Both are taken down again when the session stops or the app exits.
    func applyTeslaHotspotAliasWithAdminPrompt() {
        // `serverPort` is already held to 1024...65535.
        let port = serverPort

        // A helper from an earlier setup takes that one down; this setup gets its own marker file.
        removeHotspotBridge()
        let sentinel = FileManager.default.temporaryDirectory
            .appendingPathComponent("aerontools-hotspot-bridge-\(UUID().uuidString)")
        guard FileManager.default.createFile(atPath: sentinel.path, contents: nil) else {
            log(.error, "Hotspot alias failed: could not write to the temporary folder.")
            return
        }
        hotspotBridgeSentinel = sentinel

        let command = HotspotBridge.installCommand(
            port: port,
            appProcessID: ProcessInfo.processInfo.processIdentifier,
            sentinelPath: sentinel.path
        )
        let appleScriptSource = HotspotBridge.appleScript(runningAsAdministrator: command)

        log(.info, "Configuring bridge100 alias \(HotspotBridge.aliasAddress) for Tesla browser…")
        // The administrator prompt stays up for as long as the user takes. `osascript` shows it from its
        // own process, so the main thread, and with it the popover, the media keys, the hotkeys and
        // the Accessibility callbacks, keeps running; the result comes back here when it is answered.
        Task { @MainActor [weak self] in
            let failure = await HotspotBridge.runAppleScript(appleScriptSource)
            guard let self else { return }
            // Stopping the session or starting the setup again meanwhile has replaced this marker.
            let isCurrent = self.hotspotBridgeSentinel == sentinel
            if let failure {
                self.log(.error, "Hotspot alias failed: \(failure)")
                // Nothing was set up, or the helper that would undo it never started.
                if isCurrent {
                    self.removeHotspotBridge()
                } else {
                    try? FileManager.default.removeItem(at: sentinel)
                }
            } else if isCurrent {
                self.log(.success, "Configured \(HotspotBridge.aliasAddress) on bridge100! Open \(self.hotspotStreamURL) in Tesla browser.")
                self.refreshNetworkInterfaces()
            }
            // Otherwise the helper found its marker gone and has already taken the bridge down again.
        }
    }

    /// Tells the helper started with the hotspot bridge to remove the redirect and the alias. It runs as
    /// root already, so this needs no second administrator prompt; it also acts when the app exits.
    private func removeHotspotBridge() {
        guard let sentinel = hotspotBridgeSentinel else { return }
        hotspotBridgeSentinel = nil
        try? FileManager.default.removeItem(at: sentinel)
    }

    // MARK: - Utilities

    func copyURLToClipboard(_ urlString: String? = nil) {
        let target = urlString ?? primaryStreamURL
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(target, forType: .string)
        log(.info, "Copied \(target) to clipboard.")
    }

    func openInLocalBrowser() {
        if let url = URL(string: primaryStreamURL) {
            NSWorkspace.shared.open(url)
        }
    }

    func log(_ level: DiagnosticEntry.Level, _ message: String) {
        let entry = DiagnosticEntry(timestamp: Date(), level: level, message: message)
        diagnostics.insert(entry, at: 0)
        if diagnostics.count > 80 {
            diagnostics.removeLast(diagnostics.count - 80)
        }
    }
}

// MARK: - Hotspot Bridge Script

/// The root shell command behind "Configure 198.18.0.1": an interface alias plus a port-80 redirect.
nonisolated enum HotspotBridge {
    static let aliasAddress = "198.18.0.1"
    static let interface = "bridge100"

    /// The redirect lives in its own pf anchor, so the main ruleset and other software's rules are
    /// never replaced and removing it is one flush of this anchor.
    ///
    /// The anchor sits under `com.apple/`: pf only evaluates anchors the main ruleset refers to, and
    /// the ruleset macOS ships (`/etc/pf.conf`) refers to `rdr-anchor "com.apple/*"` and nothing else.
    /// A top-level anchor would load without error and never match a packet.
    static let pfAnchor = "com.apple/com.aeronlabs.aerontools"

    /// Sets the bridge up, then leaves a root helper in the background that takes it down again as
    /// soon as the app's process is gone or the file at `sentinelPath` is deleted.
    ///
    /// pf is switched on with `-E`, which hands out a reference; the helper gives exactly that
    /// reference back with `-X`, so pf stays on for Internet Sharing or anything else that needs it.
    static func installCommand(port: UInt16, appProcessID: Int32, sentinelPath: String) -> String {
        let anchor = shellQuoted(pfAnchor)
        let sentinel = shellQuoted(sentinelPath)
        let rule = "rdr pass on \(interface) inet proto tcp from any to \(aliasAddress) port 80 -> 127.0.0.1 port \(port)"
        let teardown = [
            "pfctl -a \(anchor) -F all 2>/dev/null",
            "[ -n \"$T\" ] && pfctl -X \"$T\" 2>/dev/null",
            "ifconfig \(interface) -alias \(aliasAddress) 2>/dev/null"
        ].joined(separator: "; ")
        // Without the redirect the alias answers on no port the Tesla browser can reach, so a ruleset
        // pf refuses fails the whole setup: the alias comes off again and the caller is told.
        let redirectFailed = [
            "ifconfig \(interface) -alias \(aliasAddress) 2>/dev/null",
            "echo \(shellQuoted(redirectFailureMessage)) >&2",
            "exit 1"
        ].joined(separator: "; ")
        return [
            "ifconfig \(interface) alias \(aliasAddress) netmask 255.255.255.0 up || exit 1",
            "echo \(shellQuoted(rule)) | pfctl -a \(anchor) -f - 2>/dev/null || { \(redirectFailed); }",
            "T=$(pfctl -E 2>&1 | awk '/Token/ {print $NF}')",
            "(while kill -0 \(appProcessID) 2>/dev/null && [ -e \(sentinel) ]; do sleep 1; done; \(teardown)) >/dev/null 2>&1 &"
        ].joined(separator: "; ")
    }

    static let redirectFailureMessage = "the port 80 redirect could not be loaded into pf"

    /// AppleScript that runs `command` as root after the system's administrator prompt.
    static func appleScript(runningAsAdministrator command: String) -> String {
        let escaped = command
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        return "do shell script \"\(escaped)\" with administrator privileges"
    }

    /// How a script is run: by `osascript`, in a process of its own.
    static func osascriptInvocation(script: String) -> (executable: URL, arguments: [String]) {
        (URL(fileURLWithPath: "/usr/bin/osascript"), ["-e", script])
    }

    /// Runs `source` with `osascript` and waits for it without blocking any thread. Nil when it
    /// succeeded, otherwise what went wrong.
    static func runAppleScript(_ source: String) async -> String? {
        let invocation = osascriptInvocation(script: source)
        // The error text goes to a file rather than a pipe: a pipe is only at its end once every
        // process holding it has let go, and the script leaves a helper running.
        let errorFile = FileManager.default.temporaryDirectory
            .appendingPathComponent("aerontools-osascript-\(UUID().uuidString).err")
        guard FileManager.default.createFile(atPath: errorFile.path, contents: nil),
              let errorHandle = try? FileHandle(forWritingTo: errorFile) else {
            return "could not write to the temporary folder"
        }

        let process = Process()
        process.executableURL = invocation.executable
        process.arguments = invocation.arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = errorHandle

        let failure: String? = await withCheckedContinuation { continuation in
            process.terminationHandler = { finished in
                let output = (try? String(contentsOf: errorFile, encoding: .utf8)) ?? ""
                continuation.resume(returning: scriptFailure(status: finished.terminationStatus, errorOutput: output))
            }
            do {
                try process.run()
            } catch {
                process.terminationHandler = nil
                continuation.resume(returning: error.localizedDescription)
            }
        }
        try? errorHandle.close()
        try? FileManager.default.removeItem(at: errorFile)
        return failure
    }

    /// What to tell the user about a finished `osascript`: nil when it succeeded. Its own errors read
    /// like `0:92: execution error: User canceled. (-128)`; the position in the script is left out.
    static func scriptFailure(status: Int32, errorOutput: String) -> String? {
        guard status != 0 else { return nil }
        var message = errorOutput.trimmingCharacters(in: .whitespacesAndNewlines)
        if let marker = message.range(of: "execution error: ") {
            message = String(message[marker.upperBound...])
        }
        return message.isEmpty ? "the script could not be run (status \(status))" : message
    }

    private static func shellQuoted(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
