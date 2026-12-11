import AppKit
import ApplicationServices
import Darwin
import os

/// Debug-level only: kept in memory while streamed (`log stream --level debug`), never written to disk.
private let quitLog = Logger(subsystem: Bundle.main.bundleIdentifier ?? "AeronTools", category: "LastWindowQuit")

/// Automatically terminates regular macOS applications when their last standard window closes.
/// Event-driven via `NSWorkspace` application/Space notifications and per-app `AXObserver` callbacks.
@MainActor
final class LastWindowQuitController {
    static let shared = LastWindowQuitController()

    /// Bundle identifiers that should never be auto-terminated when their last window closes.
    nonisolated static let excludedBundleIdentifiers: Set<String> = [
        "com.apple.finder"
    ]

    /// Window subroles that count as open user windows keeping an application alive.
    /// Includes system dialogs and sheets so alerts, in-process Open/Save panels, and modal assistants
    /// (such as Xcode's new-project flow) never trigger a premature quit.
    nonisolated static let qualifyingWindowSubroles: Set<String> = [
        kAXStandardWindowSubrole as String,
        kAXDialogSubrole as String,
        kAXSystemDialogSubrole as String,
        kAXSheetRole as String
    ]

    /// Non-window subroles we don't need to attach destroy observers to when newly created.
    nonisolated private static let ignoredCreationSubroles: Set<String> = [
        kAXFloatingWindowSubrole as String,
        kAXSystemFloatingWindowSubrole as String,
        "AXPopover",
        "AXHelpTag"
    ]

    /// Window-server state of a candidate app right before deciding whether to terminate it.
    nonisolated enum WindowServerPresence: Equatable, Sendable {
        case none
        case openSavePanel
        case openMenu
        case modalPanelOnScreen
        case windowInOtherSpace
        case windowOnCurrentScreen
    }

    nonisolated enum TerminationStepResult: Equatable, Sendable {
        case continueWaiting
        case abort
        case terminate
    }

    /// Tracks consecutive zero-window checks so brief window-to-window transitions (e.g. Xcode or Zed closing a
    /// welcome/empty window while opening a project or spawning an Open/Save panel) and slow close animations settle
    /// reliably without false quits or premature give-ups.
    nonisolated struct TerminationCheckState: Equatable, Sendable {
        static let stepIntervalMs = 300
        static let activeQuietMs = 1200
        static let inactiveQuietMs = 600
        static let maxFadeWaitMs = 1500
        static let maxTotalWaitMs = 6000

        private(set) var elapsedMs = 0
        private(set) var zeroWindowMs = 0
        private(set) var onScreenWaitMs = 0

        init() {}

        mutating func evaluate(
            stepMs: Int = stepIntervalMs,
            axWindowCount: Int?,
            windowServer: WindowServerPresence,
            isActive: Bool
        ) -> TerminationStepResult {
            elapsedMs += stepMs

            if let axWindowCount, axWindowCount > 0 {
                return .abort
            }

            // AX could not answer: the app is busy loading a project or closing a heavy window.
            // Reset the quiet counter and keep waiting up to the overall deadline.
            guard axWindowCount != nil else {
                zeroWindowMs = 0
                onScreenWaitMs = 0
                return elapsedMs >= Self.maxTotalWaitMs ? .abort : .continueWaiting
            }

            switch windowServer {
            case .openSavePanel, .openMenu, .modalPanelOnScreen, .windowInOtherSpace:
                return .abort

            case .windowOnCurrentScreen:
                zeroWindowMs = 0
                onScreenWaitMs += stepMs
                if onScreenWaitMs >= Self.maxFadeWaitMs || elapsedMs >= Self.maxTotalWaitMs {
                    return .abort
                }
                return .continueWaiting

            case .none:
                onScreenWaitMs = 0
                zeroWindowMs += stepMs
                let requiredQuietMs = isActive ? Self.activeQuietMs : Self.inactiveQuietMs
                if zeroWindowMs >= requiredQuietMs {
                    return .terminate
                }
                return elapsedMs >= Self.maxTotalWaitMs ? .abort : .continueWaiting
            }
        }
    }

    nonisolated static func shouldTrackApplication(
        bundleIdentifier: String?,
        activationPolicy: NSApplication.ActivationPolicy,
        isTerminated: Bool,
        isCurrentProcess: Bool
    ) -> Bool {
        guard !isCurrentProcess, !isTerminated, activationPolicy == .regular else {
            return false
        }
        if let bundleIdentifier, excludedBundleIdentifiers.contains(bundleIdentifier) {
            return false
        }
        return true
    }

    /// Whether an AX element represents a primary user window that qualifies an app for auto-quit once closed.
    nonisolated static func isPrimaryWindow(role: String?, subrole: String?) -> Bool {
        role == (kAXWindowRole as String) && subrole == (kAXStandardWindowSubrole as String)
    }

    /// Whether an AX element represents an open window, dialog, or modal sheet that keeps the app alive.
    nonisolated static func isQualifyingWindow(role: String?, subrole: String?, isModal: Bool = false) -> Bool {
        if role == (kAXSheetRole as String) {
            return true
        }
        guard role == (kAXWindowRole as String) else {
            return false
        }
        if isModal {
            return true
        }
        guard let subrole else {
            return false
        }
        return qualifyingWindowSubroles.contains(subrole)
    }

    /// Smallest size of a window that counts as the app's own window in the space check: skips the toolbar strip and
    /// title-bar helpers macOS gives a full-screen window, and other small utility windows.
    nonisolated static let minimumSpaceWindowSide: Double = 100

    nonisolated private static let normalWindowLayer = Int(CGWindowLevelForKey(.normalWindow))
    nonisolated private static let modalPanelWindowLayer = Int(CGWindowLevelForKey(.modalPanelWindow))
    nonisolated private static let popUpMenuWindowLayer = Int(CGWindowLevelForKey(.popUpMenuWindow))

    /// Evaluates the window server list for `pid` to detect:
    /// - active out-of-process Open/Save panels (`com.apple.appkit.xpc.openAndSavePanelService`),
    /// - open menu bar menus owned by an active app,
    /// - on-screen modal panels (`kCGModalPanelWindowLevel`),
    /// - normal windows in other Spaces (desktops or full-screen) that Accessibility omits, and
    /// - normal windows still on screen in the current Space (fading out or non-AX windows).
    nonisolated static func windowServerPresence(
        pid: pid_t,
        appName: String?,
        isActive: Bool,
        windows: [[String: Any]],
        currentSpaces: Set<Int>,
        spaces: (Int) -> [Int],
        isOpenSavePanelPID: (pid_t) -> Bool = { defaultIsOpenSavePanelPID($0) }
    ) -> WindowServerPresence {
        var sawWindowInOtherSpace = false
        var sawWindowOnCurrentScreen = false
        var openSavePanelCache: [pid_t: Bool] = [:]

        for window in windows {
            guard let ownerPIDInt = window[kCGWindowOwnerPID as String] as? Int,
                  let layer = window[kCGWindowLayer as String] as? Int else {
                continue
            }
            let ownerPID = pid_t(ownerPIDInt)
            let alpha = (window[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1
            guard alpha > 0 else { continue }
            let isOnscreen = (window[kCGWindowIsOnscreen as String] as? Bool) == true

            // If the app is active and has a pulled-down menu on screen, don't quit out from under the user.
            if ownerPID == pid && isActive && isOnscreen && layer == popUpMenuWindowLayer {
                return .openMenu
            }

            guard let bounds = window[kCGWindowBounds as String] as? [String: Any],
                  let width = (bounds["Width"] as? NSNumber)?.doubleValue,
                  let height = (bounds["Height"] as? NSNumber)?.doubleValue,
                  width >= minimumSpaceWindowSide,
                  height >= minimumSpaceWindowSide else {
                continue
            }

            if ownerPID == pid {
                if layer == modalPanelWindowLayer && isOnscreen {
                    return .modalPanelOnScreen
                }
                guard layer == normalWindowLayer,
                      let id = window[kCGWindowNumber as String] as? Int else {
                    continue
                }
                if isOnscreen {
                    sawWindowOnCurrentScreen = true
                } else {
                    let windowSpaces = Set(spaces(id))
                    if !windowSpaces.isEmpty && windowSpaces.isDisjoint(with: currentSpaces) {
                        sawWindowInOtherSpace = true
                    }
                }
                continue
            }

            // Detect out-of-process NSOpenPanel / NSSavePanel windows (e.g. Xcode New/Open Project, Zed Open Folder).
            guard isOnscreen, layer >= normalWindowLayer && layer <= 20 else { continue }
            let ownerName = window[kCGWindowOwnerName as String] as? String ?? ""
            let isPanelProcess: Bool
            if ownerNameMatchesOpenSavePanel(ownerName) {
                isPanelProcess = true
            } else if let cached = openSavePanelCache[ownerPID] {
                isPanelProcess = cached
            } else {
                let checked = isOpenSavePanelPID(ownerPID)
                openSavePanelCache[ownerPID] = checked
                isPanelProcess = checked
            }

            if isPanelProcess && openSavePanelBelongsToApp(ownerName: ownerName, appName: appName) {
                return .openSavePanel
            }
        }

        if sawWindowInOtherSpace {
            return .windowInOtherSpace
        }
        if sawWindowOnCurrentScreen {
            return .windowOnCurrentScreen
        }
        return .none
    }

    /// Whether `pid` still has an open window the window server lists (`windows`, from `CGWindowListCopyWindowInfo`)
    /// that Accessibility can miss: one on screen, or one in a Space no display is showing (`currentSpaces` are the
    /// ones shown), such as a full-screen window or one on another desktop. Accessibility only reports the windows
    /// of the current Space. A closed window an app keeps in memory stays in its Space but off screen, so one in a
    /// shown Space and off screen doesn't count. `spaces` gives the Spaces a window ID is in.
    nonisolated static func hasWindowInAnySpace(
        pid: pid_t,
        windows: [[String: Any]],
        currentSpaces: Set<Int>,
        spaces: (Int) -> [Int]
    ) -> Bool {
        let presence = windowServerPresence(
            pid: pid,
            appName: nil,
            isActive: false,
            windows: windows,
            currentSpaces: currentSpaces,
            spaces: spaces,
            isOpenSavePanelPID: { _ in false }
        )
        switch presence {
        case .windowOnCurrentScreen, .windowInOtherSpace, .modalPanelOnScreen:
            return true
        case .none, .openSavePanel, .openMenu:
            return false
        }
    }

    nonisolated private static func ownerNameMatchesOpenSavePanel(_ ownerName: String) -> Bool {
        guard !ownerName.isEmpty else { return false }
        let lowered = ownerName.lowercased()
        return lowered.contains("open and save panel")
            || lowered.contains("openandsavepanel")
            || lowered.contains("powerbox")
    }

    nonisolated private static func openSavePanelBelongsToApp(
        ownerName: String,
        appName: String?
    ) -> Bool {
        // Modern macOS names per-app panel services e.g. "Open and Save Panel Service (Xcode)".
        // When a specific host app is named in parentheses, only protect that app.
        let hasParenthesizedOwner = ownerName.contains("(") && ownerName.contains(")")
        if hasParenthesizedOwner {
            guard let appName, !appName.isEmpty else { return false }
            return ownerName.localizedCaseInsensitiveContains("(\(appName))")
        }
        // Without a parenthesized host name, err on the side of safety while an Open/Save panel is on screen.
        return true
    }

    nonisolated private static func defaultIsOpenSavePanelPID(_ pid: pid_t) -> Bool {
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
        let length = proc_pidpath(pid, &buffer, UInt32(buffer.count))
        guard length > 0 else { return false }
        let path = String(decoding: buffer.prefix(Int(length)).map { UInt8(bitPattern: $0) }, as: UTF8.self)
        return path.localizedCaseInsensitiveContains("openAndSavePanelService")
    }

    private typealias MainConnectionFunc = @convention(c) () -> Int32
    private typealias CopySpacesForWindowsFunc = @convention(c) (Int32, Int32, CFArray) -> Unmanaged<CFArray>?
    private typealias CopyManagedDisplaySpacesFunc = @convention(c) (Int32) -> Unmanaged<CFArray>?

    /// SkyLight's Space lookups, loaded once: the Spaces a window is in, and the Space each display shows. Nil if this
    /// macOS doesn't have them.
    private static let spaceLookup: (windowSpaces: (Int) -> [Int], currentSpaces: () -> Set<Int>)? = {
        let handle = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY)
        guard let connectionSymbol = dlsym(handle, "SLSMainConnectionID"),
              let spacesSymbol = dlsym(handle, "SLSCopySpacesForWindows"),
              let displaysSymbol = dlsym(handle, "SLSCopyManagedDisplaySpaces") else {
            return nil
        }
        let connection = unsafeBitCast(connectionSymbol, to: MainConnectionFunc.self)()
        let copySpaces = unsafeBitCast(spacesSymbol, to: CopySpacesForWindowsFunc.self)
        let copyDisplays = unsafeBitCast(displaysSymbol, to: CopyManagedDisplaySpacesFunc.self)
        return (
            windowSpaces: { windowID in
                // 0x7: the window's Spaces of every kind (desktop, full-screen, and so on).
                copySpaces(connection, 0x7, [windowID] as CFArray)?.takeRetainedValue() as? [Int] ?? []
            },
            currentSpaces: {
                let displays = copyDisplays(connection)?.takeRetainedValue() as? [[String: Any]] ?? []
                return Set(displays.compactMap { ($0["Current Space"] as? [String: Any])?["id64"] as? Int })
            }
        )
    }()

    private struct WindowServerSnapshot {
        let windows: [[String: Any]]
        let currentSpaces: Set<Int>
        let spaces: (Int) -> [Int]
    }

    private static func captureWindowServerSnapshot() -> WindowServerSnapshot? {
        guard let windows = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]] else {
            return nil
        }
        if let spaceLookup, case let current = spaceLookup.currentSpaces(), !current.isEmpty {
            return WindowServerSnapshot(windows: windows, currentSpaces: current, spaces: spaceLookup.windowSpaces)
        }
        return WindowServerSnapshot(windows: windows, currentSpaces: [], spaces: { _ in [] })
    }

    private static func windowServerPresence(
        for app: NSRunningApplication,
        snapshot: WindowServerSnapshot?
    ) -> WindowServerPresence {
        guard let snapshot else {
            return .windowOnCurrentScreen
        }
        return windowServerPresence(
            pid: app.processIdentifier,
            appName: app.localizedName,
            isActive: app.isActive,
            windows: snapshot.windows,
            currentSpaces: snapshot.currentSpaces,
            spaces: snapshot.spaces
        )
    }

    private struct ObservedApp {
        let pid: pid_t
        let appElement: AXUIElement
        let observer: AXObserver
        var hasHadStandardWindow: Bool = false
        /// App-level AX notifications that are already subscribed (or reported unsupported by the app).
        var settledNotifications: Set<String> = []
        var checkGeneration: UInt64 = 0
        var checkTask: Task<Void, Never>?
        var postCreateSyncTask: Task<Void, Never>?

        var isSubscribed: Bool {
            settledNotifications.count >= LastWindowQuitController.appNotifications.count
        }
    }

    private var isEnabled = false
    private var isRunning = false
    private var workspaceObservers: [NSObjectProtocol] = []
    private var observedApps: [pid_t: ObservedApp] = [:]
    /// Retry tasks for newly launched apps, kept separately from `observedApps` so apps that launch as
    /// `.accessory`/`.prohibited` before switching to `.regular` (or take several seconds to become AX-ready)
    /// are still picked up cleanly.
    private var launchSyncTasks: [pid_t: Task<Void, Never>] = [:]

    private init() {
        AccessibilityPermission.shared.onChange { [weak self] in
            guard let self, self.isEnabled else { return }
            AccessibilityPermission.shared.isGranted ? self.start() : self.stop()
        }
    }

    func setEnabled(_ enabled: Bool) {
        isEnabled = enabled
        enabled ? start() : stop()
    }

    private func start() {
        guard !isRunning else { return }

        let permission = AccessibilityPermission.shared
        permission.request()
        // Started again from the permission change handler once the user grants access.
        guard permission.isGranted else { return }

        isRunning = true

        // Every Accessibility read below is synchronous and runs on the main thread; the default
        // timeout is several seconds, long enough for one hung app to freeze the menu bar. The timeout
        // is otherwise kept per element, and a window is its own element, so it is set on the
        // system-wide element, which makes it this process's default for all of them. A call that
        // times out reads as "unknown", which never quits an app.
        AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), Self.axMessagingTimeout)

        let center = NSWorkspace.shared.notificationCenter
        workspaceObservers = [
            center.addObserver(
                forName: NSWorkspace.didLaunchApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.handleAppLaunched(app)
                }
            },
            center.addObserver(
                forName: NSWorkspace.didActivateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.handleAppActivated(app)
                }
            },
            center.addObserver(
                forName: NSWorkspace.didDeactivateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.handleAppDeactivated(app)
                }
            },
            center.addObserver(
                forName: NSWorkspace.didUnhideApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.observeIfEligible(app)
                    self.cancelTerminationCheck(for: app.processIdentifier)
                    _ = self.syncWindows(for: app.processIdentifier)
                }
            },
            center.addObserver(
                forName: NSWorkspace.activeSpaceDidChangeNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.handleActiveSpaceChanged()
                }
            },
            center.addObserver(
                forName: NSWorkspace.didTerminateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.stopObserving(pid: app.processIdentifier)
                }
            }
        ]

        // Seed existing running apps using a single window-server snapshot so apps whose windows live on
        // another Space are still recognized as having open windows from the start.
        let snapshot = Self.captureWindowServerSnapshot()
        for app in NSWorkspace.shared.runningApplications {
            observeIfEligible(app, initialSnapshot: snapshot)
        }
    }

    private func stop() {
        guard isRunning else { return }
        isRunning = false

        let center = NSWorkspace.shared.notificationCenter
        for token in workspaceObservers {
            center.removeObserver(token)
        }
        workspaceObservers.removeAll()

        for task in launchSyncTasks.values {
            task.cancel()
        }
        launchSyncTasks.removeAll()

        let pids = Array(observedApps.keys)
        for pid in pids {
            stopObserving(pid: pid)
        }
    }

    private func shouldManage(_ app: NSRunningApplication) -> Bool {
        let currentPID = ProcessInfo.processInfo.processIdentifier
        return Self.shouldTrackApplication(
            bundleIdentifier: app.bundleIdentifier,
            activationPolicy: app.activationPolicy,
            isTerminated: app.isTerminated,
            isCurrentProcess: app.processIdentifier == currentPID
        )
    }

    private func handleAppLaunched(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        guard pid != ProcessInfo.processInfo.processIdentifier, !app.isTerminated else { return }
        if let bundleID = app.bundleIdentifier, Self.excludedBundleIdentifiers.contains(bundleID) {
            return
        }

        observeIfEligible(app)

        // Apps often take several seconds to become AX-ready, create their first window, or transition from
        // `.accessory`/`.prohibited` to `.regular`. Retry with backoff until subscribed and a window is seen.
        launchSyncTasks[pid]?.cancel()
        launchSyncTasks[pid] = Task { @MainActor [weak self] in
            defer { self?.launchSyncTasks.removeValue(forKey: pid) }
            for delayMs in [300, 700, 1500, 3000, 5000] {
                try? await Task.sleep(for: .milliseconds(delayMs))
                guard !Task.isCancelled, let self, self.isRunning else { return }
                guard let runningApp = NSRunningApplication(processIdentifier: pid),
                      !runningApp.isTerminated else {
                    return
                }
                self.observeIfEligible(runningApp)
                if self.observedApps[pid] != nil {
                    _ = self.syncWindows(for: pid)
                    if let entry = self.observedApps[pid], entry.isSubscribed && entry.hasHadStandardWindow {
                        return
                    }
                }
            }
        }
    }

    private func handleAppActivated(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        observeIfEligible(app)
        // Explicitly switching back to an app (e.g. clicking its Dock icon or opening a file into it)
        // cancels any pending quit so the app has room to open a new window.
        cancelTerminationCheck(for: pid)
        _ = syncWindows(for: pid)

        // Catch any other observed app whose last window closed via `orderOut:` or while unfocused without
        // emitting a destroy notification.
        reconcileObservedApps(excluding: pid)
    }

    private func handleAppDeactivated(_ app: NSRunningApplication) {
        let pid = app.processIdentifier
        guard let entry = observedApps[pid],
              entry.hasHadStandardWindow,
              entry.checkTask == nil,
              shouldManage(app),
              !app.isHidden else {
            return
        }
        if syncWindows(for: pid) == 0 {
            scheduleTerminationCheck(for: pid, restartExisting: false)
        }
    }

    private func handleActiveSpaceChanged() {
        // Re-sync windows on the newly shown Space so previously off-Space windows register destroy observers
        // and mark `hasHadStandardWindow`.
        for pid in Array(observedApps.keys) {
            _ = syncWindows(for: pid)
        }
    }

    private func reconcileObservedApps(excluding activePID: pid_t) {
        let candidates = observedApps.values.filter { $0.pid != activePID && $0.hasHadStandardWindow && $0.checkTask == nil }
        guard !candidates.isEmpty, let snapshot = Self.captureWindowServerSnapshot() else { return }

        for entry in candidates {
            guard let app = NSRunningApplication(processIdentifier: entry.pid),
                  shouldManage(app),
                  !app.isHidden else {
                continue
            }
            let presence = Self.windowServerPresence(for: app, snapshot: snapshot)
            guard presence == .none else { continue }
            if syncWindows(for: entry.pid) == 0 {
                scheduleTerminationCheck(for: entry.pid, restartExisting: false)
            }
        }
    }

    private static let axMessagingTimeout: Float = 0.25

    private func observeIfEligible(_ app: NSRunningApplication, initialSnapshot: WindowServerSnapshot? = nil) {
        guard shouldManage(app) else { return }
        let pid = app.processIdentifier
        guard observedApps[pid] == nil else { return }
        quitLog.debug("\(pid, privacy: .public): observing \(app.bundleIdentifier ?? "?", privacy: .public)")

        var observer: AXObserver?
        guard AXObserverCreate(pid, lastWindowAXObserverCallback, &observer) == .success,
              let observer else {
            return
        }

        let appElement = AXUIElementCreateApplication(pid)
        CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)

        observedApps[pid] = ObservedApp(
            pid: pid,
            appElement: appElement,
            observer: observer
        )
        subscribeIfNeeded(pid: pid)

        _ = syncWindows(for: pid)

        if observedApps[pid]?.hasHadStandardWindow == false,
           let initialSnapshot,
           Self.hasWindowInAnySpace(
               pid: pid,
               windows: initialSnapshot.windows,
               currentSpaces: initialSnapshot.currentSpaces,
               spaces: initialSnapshot.spaces
           ) {
            observedApps[pid]?.hasHadStandardWindow = true
        }
    }

    /// App-level AX notifications. An app that has only just launched often answers `.cannotComplete`, so any
    /// unsettled notification is retried on the next window check until subscribed or reported unsupported.
    private static let appNotifications: [String] = [
        kAXWindowCreatedNotification as String,
        kAXMainWindowChangedNotification as String,
        kAXFocusedWindowChangedNotification as String,
        kAXSheetCreatedNotification as String,
        kAXApplicationHiddenNotification as String
    ]

    private func subscribeIfNeeded(pid: pid_t) {
        guard let entry = observedApps[pid], !entry.isSubscribed else { return }
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))
        var settled = entry.settledNotifications
        var pendingErrors: [Int32] = []

        for notification in Self.appNotifications where !settled.contains(notification) {
            let result = AXObserverAddNotification(entry.observer, entry.appElement, notification as CFString, refcon)
            switch result {
            case .success, .notificationAlreadyRegistered, .notificationUnsupported:
                settled.insert(notification)
            default:
                pendingErrors.append(result.rawValue)
            }
        }

        observedApps[pid]?.settledNotifications = settled
        if !pendingErrors.isEmpty {
            quitLog.debug("\(pid, privacy: .public): pending AX subscriptions \(pendingErrors, privacy: .public)")
        }
    }

    private func stopObserving(pid: pid_t) {
        launchSyncTasks.removeValue(forKey: pid)?.cancel()
        guard let entry = observedApps.removeValue(forKey: pid) else { return }
        entry.checkTask?.cancel()
        entry.postCreateSyncTask?.cancel()
        CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(entry.observer), .commonModes)
    }

    private func cancelTerminationCheck(for pid: pid_t) {
        guard var entry = observedApps[pid] else { return }
        entry.checkGeneration &+= 1
        entry.checkTask?.cancel()
        entry.checkTask = nil
        observedApps[pid] = entry
    }

    fileprivate func handleAXNotification(pid: pid_t, element: AXUIElement, notification: String) {
        guard isRunning, observedApps[pid] != nil else { return }
        quitLog.debug("\(pid, privacy: .public): \(notification, privacy: .public)")

        if notification == (kAXWindowCreatedNotification as String) {
            // A window was just created: cancel any pending termination immediately and attach a destroy observer
            // even if the window hasn't finished populating its AXSubrole yet.
            cancelTerminationCheck(for: pid)
            registerDestroyNotificationOnCreatedWindow(element, pid: pid)
            let count = syncWindows(for: pid)
            if count == nil || count == 0 || observedApps[pid]?.hasHadStandardWindow == false {
                schedulePostCreateSync(for: pid)
            }
            return
        }

        if notification == (kAXSheetCreatedNotification as String)
            || notification == (kAXApplicationHiddenNotification as String) {
            cancelTerminationCheck(for: pid)
            return
        }

        if notification == (kAXUIElementDestroyedNotification as String) {
            if observedApps[pid]?.hasHadStandardWindow == true {
                scheduleTerminationCheck(for: pid, restartExisting: true)
            }
            return
        }

        if notification == (kAXMainWindowChangedNotification as String)
            || notification == (kAXFocusedWindowChangedNotification as String) {
            if let count = syncWindows(for: pid) {
                if count > 0 {
                    cancelTerminationCheck(for: pid)
                } else if observedApps[pid]?.hasHadStandardWindow == true {
                    scheduleTerminationCheck(for: pid, restartExisting: false)
                }
            }
        }
    }

    private func schedulePostCreateSync(for pid: pid_t) {
        guard observedApps[pid] != nil else { return }
        observedApps[pid]?.postCreateSyncTask?.cancel()
        observedApps[pid]?.postCreateSyncTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled, let self, self.isRunning, self.observedApps[pid] != nil else { return }
            _ = self.syncWindows(for: pid)
            self.observedApps[pid]?.postCreateSyncTask = nil
        }
    }

    private func scheduleTerminationCheck(for pid: pid_t, restartExisting: Bool) {
        guard var entry = observedApps[pid] else { return }
        if !restartExisting && entry.checkTask != nil {
            return
        }
        entry.checkGeneration &+= 1
        let generation = entry.checkGeneration
        entry.checkTask?.cancel()
        entry.checkTask = Task { @MainActor [weak self] in
            defer {
                if let self, self.observedApps[pid]?.checkGeneration == generation {
                    self.observedApps[pid]?.checkTask = nil
                }
            }
            var state = TerminationCheckState()
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(TerminationCheckState.stepIntervalMs))
                guard !Task.isCancelled, let self, self.isRunning else { return }
                guard let currentEntry = self.observedApps[pid],
                      currentEntry.checkGeneration == generation,
                      currentEntry.hasHadStandardWindow else {
                    return
                }
                guard let app = NSRunningApplication(processIdentifier: pid),
                      self.shouldManage(app),
                      !app.isHidden else {
                    return
                }

                let remaining = self.syncWindows(for: pid)
                let presence: WindowServerPresence
                if remaining == 0 {
                    let snapshot = Self.captureWindowServerSnapshot()
                    presence = Self.windowServerPresence(for: app, snapshot: snapshot)
                } else {
                    presence = .none
                }

                let decision = state.evaluate(
                    axWindowCount: remaining,
                    windowServer: presence,
                    isActive: app.isActive
                )
                quitLog.debug(
                    "\(pid, privacy: .public): check at \(state.elapsedMs, privacy: .public) ms, ax=\(String(describing: remaining), privacy: .public), ws=\(String(describing: presence), privacy: .public), active=\(app.isActive, privacy: .public) -> \(String(describing: decision), privacy: .public)"
                )

                switch decision {
                case .continueWaiting:
                    continue
                case .abort:
                    return
                case .terminate:
                    self.observedApps[pid]?.hasHadStandardWindow = false
                    app.terminate()
                    return
                }
            }
        }
        observedApps[pid] = entry
    }

    /// Queries the app's current accessible windows (including focused/main window fallbacks), registers destroy
    /// notifications on each qualifying window, and returns the number of qualifying open windows (or `nil` if the
    /// AX query could not complete).
    private func syncWindows(for pid: pid_t) -> Int? {
        subscribeIfNeeded(pid: pid)
        guard let entry = observedApps[pid] else { return nil }

        var rawWindows: CFTypeRef?
        let result = AXUIElementCopyAttributeValue(entry.appElement, kAXWindowsAttribute as CFString, &rawWindows)
        var windows: [AXUIElement]
        switch result {
        case .success:
            windows = (rawWindows as? [AXUIElement]) ?? []
        case .noValue, .attributeUnsupported:
            windows = []
        default:
            return nil
        }

        // Also inspect focused and main windows: some modal dialogs or remote panels are exposed there even when
        // omitted from `kAXWindowsAttribute`.
        for attribute in [kAXFocusedWindowAttribute as CFString, kAXMainWindowAttribute as CFString] {
            var elementRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(entry.appElement, attribute, &elementRef) == .success,
               let elementRef,
               CFGetTypeID(elementRef) == AXUIElementGetTypeID() {
                let candidate = unsafeBitCast(elementRef, to: AXUIElement.self)
                if !windows.contains(where: { CFEqual($0, candidate) }) {
                    windows.append(candidate)
                }
            }
        }

        var qualifyingCount = 0
        var sawStandardWindow = false
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))

        for window in windows {
            let role = Self.stringAttribute(kAXRoleAttribute as CFString, of: window)
            let subrole = Self.stringAttribute(kAXSubroleAttribute as CFString, of: window)
            let isModal: Bool
            if Self.isQualifyingWindow(role: role, subrole: subrole) {
                isModal = false
            } else if role == (kAXWindowRole as String) {
                isModal = Self.boolAttribute(kAXModalAttribute as CFString, of: window)
            } else {
                isModal = false
            }
            guard Self.isQualifyingWindow(role: role, subrole: subrole, isModal: isModal) else { continue }

            qualifyingCount += 1
            if Self.isPrimaryWindow(role: role, subrole: subrole) {
                sawStandardWindow = true
            }
            AXObserverAddNotification(entry.observer, window, kAXUIElementDestroyedNotification as CFString, refcon)
        }

        if sawStandardWindow {
            observedApps[pid]?.hasHadStandardWindow = true
        }

        return qualifyingCount
    }

    private func registerDestroyNotificationOnCreatedWindow(_ window: AXUIElement, pid: pid_t) {
        guard let entry = observedApps[pid] else { return }
        let role = Self.stringAttribute(kAXRoleAttribute as CFString, of: window)
        let subrole = Self.stringAttribute(kAXSubroleAttribute as CFString, of: window)

        if let subrole, Self.ignoredCreationSubroles.contains(subrole) {
            return
        }
        if let role, role != (kAXWindowRole as String) && role != (kAXSheetRole as String) {
            return
        }
        if Self.isPrimaryWindow(role: role, subrole: subrole) {
            observedApps[pid]?.hasHadStandardWindow = true
        }
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))
        AXObserverAddNotification(entry.observer, window, kAXUIElementDestroyedNotification as CFString, refcon)
    }

    private static func stringAttribute(_ attribute: CFString, of element: AXUIElement) -> String? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute, &value) == .success else {
            return nil
        }
        return value as? String
    }

    private static func boolAttribute(_ attribute: CFString, of element: AXUIElement) -> Bool {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute, &value) == .success else {
            return false
        }
        return (value as? Bool) ?? false
    }
}

private nonisolated func lastWindowAXObserverCallback(
    observer: AXObserver,
    element: AXUIElement,
    notification: CFString,
    refcon: UnsafeMutableRawPointer?
) {
    guard let refcon else { return }
    let pid = pid_t(Int(bitPattern: refcon))
    let name = notification as String
    MainActor.assumeIsolated {
        LastWindowQuitController.shared.handleAXNotification(pid: pid, element: element, notification: name)
    }
}
