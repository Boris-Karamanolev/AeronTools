import Foundation
import Observation

/// SwiftUI facade over the Rust `AeronEngine`.
///
/// The menu-bar app starts this once. It owns HID input, stores the app's preferences, and decides
/// keep-awake. Display schedules, media keys, and the OSD stay in `DisplayStateModel` and call the
/// engine for the hardware write.
@Observable
@MainActor
public final class SharedCoreEngine {
    public static let shared = SharedCoreEngine()

    /// The accessories the engine last published; nil until it has started. The Mac UI takes only
    /// these from the engine this way: displays, sensors and Game Mode have their own managers.
    public private(set) var accessories: CoreAccessoriesSnapshot?
    /// Keep-awake as the engine last reported it.
    public private(set) var keepAwake = CoreCaffeineState(isActive: false, endsAtMs: nil, isAutomatic: false, isManual: false)

    public nonisolated static var version: String {
        aeronEngineVersion()
    }

    public nonisolated static var defaultPreferences: CoreAppPreferences {
        aeronDefaultPreferences()
    }

    private nonisolated final class EngineBox: @unchecked Sendable {
        let engine: AeronEngine
        init(_ engine: AeronEngine) {
            self.engine = engine
        }
    }

    private var box: EngineBox?
    private var starting: Task<Void, Never>?

    public init() {}

    /// Lazily initializes the underlying Rust `AeronEngine` instance off the main thread
    /// and publishes the accessories it starts with.
    ///
    /// Callers that arrive while the engine is being built wait for that same build. Building a
    /// second engine would drop the first one and two watchers would fight over the HID devices.
    public func startIfNeeded() async {
        if box != nil { return }
        if let starting {
            await starting.value
            return
        }
        // The engine loads the same file, but a setting changed since launch is only in this copy.
        let prefs = AppPreferencesStore.shared.values
        let task = Task { @MainActor in
            let created = await Task.detached(priority: .userInitiated) { () -> (EngineBox, CoreAccessoriesSnapshot) in
                let engine = AeronEngine()
                _ = engine.setPreferences(prefs: prefs)
                return (EngineBox(engine), engine.accessoriesSnapshot())
            }.value
            self.box = created.0
            self.publish(created.1)
        }
        starting = task
        await task.value
    }

    /// Publishes accessory changes as the engine reports them. The hardware watcher inside the engine
    /// is what talks to devices; a dedicated thread blocks until it changes something, so nothing polls.
    public func startWatching() async {
        await startIfNeeded()
        guard let box else { return }
        let changes = AsyncStream<Void>(bufferingPolicy: .bufferingNewest(1)) { continuation in
            let thread = Thread {
                var seen: UInt64 = 0
                while true {
                    seen = box.engine.waitForAccessoriesChange(seen: seen)
                    continuation.yield()
                }
            }
            thread.name = "aeron-accessory-changes"
            thread.qualityOfService = .utility
            thread.start()
        }
        for await _ in changes {
            await pullSnapshot()
        }
    }

    private func pullSnapshot() async {
        guard let box, accessories != nil else { return }
        let latest = await Task.detached(priority: .utility) {
            box.engine.accessoriesSnapshot()
        }.value
        publish(latest)
    }

    /// The one place accessories are published, whoever read them: the watcher, a refresh, wake or a
    /// write. Always called after an await, so the snapshot is compared with what is shown now; an
    /// identical one changes nothing, and a new one also shows the low-battery alerts that are due.
    private func publish(_ snapshot: CoreAccessoriesSnapshot) {
        guard snapshot != accessories else { return }
        accessories = snapshot
        reportBatteryAlerts()
    }

    /// Shows the low-battery notifications the engine says are due after an accessories change.
    private func reportBatteryAlerts() {
        guard let box else { return }
        Task {
            let due = await Task.detached(priority: .utility) { box.engine.takeLowBatteryAlerts() }.value
            for alert in due {
                AccessoryBatteryAlerts.shared.show(alert)
            }
        }
    }

    // MARK: Built-in screen. Quick (no display refresh), so called directly on the main actor.

    /// The engine has been built, so calls into it do something.
    public var isStarted: Bool { box != nil }

    /// Turns the built-in screen off or back on. False when the engine refused (e.g. no external monitor
    /// to switch to) or hasn't started yet.
    public func switchBuiltinDisplay(_ enabled: Bool) -> Bool {
        guard let box else { return false }
        do {
            _ = try box.engine.switchBuiltinDisplay(enabled: enabled)
            return true
        } catch {
            dlog("Built-in display \(enabled ? "on" : "off") failed: \(error)")
            return false
        }
    }

    /// Nil until the engine has started.
    public func builtinDisplayState() -> CoreBuiltinDisplayState? {
        box?.engine.builtinDisplayState()
    }

    /// Power and temperatures, read off the main thread.
    public func telemetry() async -> CoreTelemetry? {
        await startIfNeeded()
        guard let box else { return nil }
        return await Task.detached(priority: .utility) { box.engine.telemetry() }.value
    }

    // MARK: DDC/CI reads. They block on the monitor, so they run off the main thread.

    public func displayHasDDC(_ displayID: String) async -> Bool {
        await startIfNeeded()
        guard let box else { return false }
        return await Task.detached(priority: .userInitiated) { box.engine.displayHasDdc(displayId: displayID) }.value
    }

    public func readDisplayValue(_ vcp: UInt8, from displayID: String) async -> CoreVcpValue? {
        await startIfNeeded()
        guard let box else { return nil }
        return await Task.detached(priority: .userInitiated) {
            box.engine.readDisplayVcp(displayId: displayID, vcp: vcp)
        }.value
    }

    /// The inputs the monitor lists. Takes a few seconds, so callers cache it.
    public func displayInputSources(_ displayID: String) async -> [UInt8]? {
        await startIfNeeded()
        guard let box else { return nil }
        return await Task.detached(priority: .utility) {
            box.engine.displayInputSources(displayId: displayID).map { [UInt8]($0) }
        }.value
    }

    /// Game Mode state, read off the main thread. `refresh` skips the engine's short cache.
    public func gameMode(refresh: Bool) async -> CoreGameModeState? {
        await startIfNeeded()
        guard let box else { return nil }
        return await Task.detached(priority: .userInitiated) { box.engine.gameMode(refresh: refresh) }.value
    }

    /// Sets the Game Mode policy. Nil when it couldn't be set.
    public func setGameMode(_ policy: CoreGameModePolicy) async -> CoreGameModeState? {
        await startIfNeeded()
        guard let box else { return nil }
        return await Task.detached(priority: .userInitiated) { try? box.engine.setGameMode(policy: policy) }.value
    }

    public func refreshAccessoriesAndDocks() async {
        await reprobe { $0.refreshAccessoriesAndDocks() }
    }

    /// Wake re-probes HID on the watcher thread, including devices that reconnected while the Mac slept.
    public func systemDidWake() async {
        await reprobe { $0.systemDidWake() }
    }

    /// Has the engine look at the hardware again, then publishes what it found.
    private func reprobe(_ probe: @escaping @Sendable (AeronEngine) -> Void) async {
        await startIfNeeded()
        guard let box else { return }
        let updated = await Task.detached(priority: .utility) { () -> CoreAccessoriesSnapshot in
            probe(box.engine)
            return box.engine.accessoriesSnapshot()
        }.value
        publish(updated)
    }

    // MARK: Display writes. The engine queues the DDC/CI write and returns nothing to publish.

    public func setDisplayBrightness(displayId: String, level: Float) async {
        await runMutation(key: "setDisplayBrightness.\(displayId)") { engine in
            engine.setDisplayBrightness(displayId: displayId, level: level)
            return nil
        }
    }

    public func setDisplayVolume(displayId: String, level: Float) async {
        await runMutation(key: "setDisplayVolume.\(displayId)") { engine in
            engine.setDisplayVolume(displayId: displayId, level: level)
            return nil
        }
    }

    public func setDisplayMuted(displayId: String, muted: Bool) async {
        await runMutation(key: "setDisplayMuted.\(displayId)") { engine in
            engine.setDisplayMuted(displayId: displayId, muted: muted)
            return nil
        }
    }

    public func setDisplayInput(displayId: String, inputCode: UInt8) async {
        await runMutation(key: "setDisplayInput.\(displayId)") { engine in
            engine.setDisplayInput(displayId: displayId, inputCode: inputCode)
            return nil
        }
    }

    // MARK: Preferences and keep-awake
    // These run one after another in the order they were made, so the keep-awake state shown is
    // never older than the last change.

    @ObservationIgnored private var serialTail: Task<Void, Never>?
    @ObservationIgnored private var pendingPreferences: CoreAppPreferences?
    @ObservationIgnored private var lastConditions: (Bool, Bool, Bool)?
    @ObservationIgnored private var keepAwakeExpiry: Task<Void, Never>?

    /// Saves the preferences through the engine. While a save waits its turn, newer values replace it.
    public func setPreferences(_ prefs: CoreAppPreferences) {
        let queued = pendingPreferences != nil
        pendingPreferences = prefs
        guard !queued else { return }
        enqueue { [weak self] in
            guard let prefs = self?.pendingPreferences else { return nil }
            self?.pendingPreferences = nil
            return { $0.setPreferences(prefs: prefs) }
        }
    }

    /// Manual keep-awake: on until turned off, or for `duration` seconds.
    public func setKeepAwake(_ active: Bool, for duration: TimeInterval? = nil) {
        let seconds = active ? duration.map { UInt64(max(0, $0)) } : nil
        // Show the change at once; the engine's answer follows.
        keepAwake.isManual = active
        keepAwake.endsAtMs = seconds.map { UInt64(Date().timeIntervalSince1970 * 1000) + $0 * 1000 }
        keepAwake.isActive = active || keepAwake.isAutomatic
        enqueue {
            { engine in (try? engine.setKeepAwake(active: active, durationSeconds: seconds)) ?? engine.keepAwakeState() }
        }
    }

    public func toggleKeepAwake() {
        setKeepAwake(!keepAwake.isManual)
    }

    /// Reports the facts the keep-awake rules need. Unchanged facts aren't sent again.
    public func setKeepAwakeConditions(externalDisplayConnected: Bool, onPowerAdapter: Bool, wirelessDisplayStreaming: Bool) {
        let conditions = (externalDisplayConnected, onPowerAdapter, wirelessDisplayStreaming)
        if let lastConditions, lastConditions == conditions { return }
        lastConditions = conditions
        enqueue {
            { engine in
                (try? engine.setKeepAwakeConditions(
                    externalDisplayConnected: externalDisplayConnected,
                    onPowerAdapter: onPowerAdapter,
                    wirelessDisplayStreaming: wirelessDisplayStreaming
                )) ?? engine.keepAwakeState()
            }
        }
    }

    /// Queues an engine call behind the previous one. `makeWork` runs when its turn comes and may
    /// return nil to skip it.
    private func enqueue(_ makeWork: @escaping @MainActor () -> (@Sendable (AeronEngine) -> CoreCaffeineState)?) {
        let previous = serialTail
        serialTail = Task { @MainActor in
            await previous?.value
            await self.startIfNeeded()
            guard let box = self.box, let work = makeWork() else { return }
            let state = await Task.detached(priority: .userInitiated) { work(box.engine) }.value
            self.showKeepAwake(state)
        }
    }

    private func showKeepAwake(_ state: CoreCaffeineState) {
        if state != keepAwake {
            keepAwake = state
        }
        // The engine ends a timer on its own; this only updates what's shown when it does.
        keepAwakeExpiry?.cancel()
        keepAwakeExpiry = nil
        guard let end = state.endsAtMs else { return }
        let remaining = TimeInterval(end) / 1000 - Date().timeIntervalSince1970
        keepAwakeExpiry = Task { [weak self] in
            // Task.sleep runs on the continuous clock, so time spent asleep counts toward the timer.
            try? await Task.sleep(for: .seconds(max(0, remaining) + 0.25))
            guard !Task.isCancelled else { return }
            self?.enqueue { { $0.keepAwakeState() } }
        }
    }

    public func setMxMasterDpi(_ dpi: UInt16) async {
        await runMutation { engine in
            engine.setMxMasterDpi(dpi: dpi)
        }
    }

    public func setMxMasterSmartShift(
        wheelMode: CoreWheelMode,
        smartShiftEnabled: Bool,
        threshold: UInt8
    ) async {
        await runMutation { engine in
            engine.setMxMasterSmartShift(
                wheelMode: wheelMode,
                smartShiftEnabled: smartShiftEnabled,
                threshold: threshold
            )
        }
    }

    public func setMxMasterOptions(_ options: CoreMxMasterOptions) async {
        await runMutation { engine in
            engine.setMxMasterOptions(opts: options)
        }
    }

    public func setLogitechGDpi(_ dpi: UInt16) async {
        await runMutation { engine in
            engine.setLogitechGDpi(dpi: dpi)
        }
    }

    public func setLogitechGReportRate(_ hz: UInt16) async {
        await runMutation { engine in
            engine.setLogitechGReportRate(hz: hz)
        }
    }

    public func setLogitechGTriggers(_ triggers: CoreTriggerSettings) async {
        await runMutation { engine in
            engine.setLogitechGTriggers(triggers: triggers)
        }
    }

    public func setLogitechGOptions(
        backButton: CoreButtonAction,
        forwardButton: CoreButtonAction,
        savesToOnboardProfile: Bool
    ) async {
        await runMutation { engine in
            engine.setLogitechGOptions(
                backButton: backButton,
                forwardButton: forwardButton,
                savesToOnboardProfile: savesToOnboardProfile
            )
        }
    }

    public func setMxKeyboardBacklight(
        enabled: Bool,
        autoBrightness: Bool,
        batterySaving: Bool,
        level: UInt8,
        durationSeconds: UInt16,
        effect: CoreBacklightEffect
    ) async {
        await runMutation { engine in
            engine.setMxKeyboardBacklight(
                enabled: enabled,
                autoBrightness: autoBrightness,
                batterySaving: batterySaving,
                level: level,
                durationSeconds: durationSeconds,
                effect: effect
            )
        }
    }

    public func setMxKeyboardFnInversion(standardFn: Bool) async {
        await runMutation { engine in
            engine.setMxKeyboardFnInversion(standardFn: standardFn)
        }
    }

    public func setMxKeyboardKeyAction(position: UInt8, action: CoreButtonAction) async {
        await runMutation(key: "setMxKeyboardKeyAction.\(position)") { engine in
            engine.setMxKeyboardKeyAction(position: position, action: action)
        }
    }

    public func setGKeyboardLighting(brightness: UInt16, lighting: CoreRgbLighting) async {
        await runMutation { engine in
            engine.setGKeyboardLighting(brightness: brightness, lighting: lighting)
        }
    }

    public func setKeychronSettings(
        dpi: UInt16,
        reportRateHz: UInt16,
        liftOffMm: UInt8,
        motionSync: Bool,
        angleSnapping: Bool
    ) async {
        await runMutation { engine in
            engine.setKeychronSettings(
                dpi: dpi,
                reportRateHz: reportRateHz,
                liftOffMm: liftOffMm,
                motionSync: motionSync,
                angleSnapping: angleSnapping
            )
        }
    }

    public func setKeychronSideButtons(
        backButton: CoreButtonAction,
        forwardButton: CoreButtonAction
    ) async {
        await runMutation { engine in
            engine.setKeychronSideButtons(backButton: backButton, forwardButton: forwardButton)
        }
    }

    public func setRazerDockLighting(
        brightness: UInt8?,
        lighting: CoreRazerLighting?
    ) async {
        await runMutation(key: Self.razerDockLightingKey(brightness: brightness, lighting: lighting)) { engine in
            engine.setRazerDockLighting(brightness: brightness, lighting: lighting)
        }
    }

    /// The brightness slider sends brightness alone and the effect controls send the lighting group
    /// alone, both through `setRazerDockLighting`. Each kind of write waits in its own line: in one
    /// line the newer write would replace the other kind before it was sent, and that change would be lost.
    nonisolated static func razerDockLightingKey(brightness: UInt8?, lighting: CoreRazerLighting?) -> String {
        "setRazerDockLighting" + (brightness != nil ? ".brightness" : "") + (lighting != nil ? ".lighting" : "")
    }

    /// Saves a preference change still waiting its turn, then releases what the engine holds.
    public func prepareForTermination() {
        guard let engine = box?.engine else {
            if let pendingPreferences {
                aeronSavePreferences(prefs: pendingPreferences)
            }
            return
        }
        if let pendingPreferences {
            _ = engine.setPreferences(prefs: pendingPreferences)
        }
        engine.prepareForTermination()
    }

    // MARK: - Helpers

    @ObservationIgnored private let mutations = LatestWinsQueue()

    /// Runs engine writes one at a time per key, newest value wins. Sliders and colour pickers fire many
    /// changes a second; detached tasks would reach the device in any order and could leave it on a stale value.
    /// An accessory write returns the accessories after it, which are published.
    private func runMutation(
        key: String = #function,
        _ work: @escaping @Sendable (AeronEngine) -> CoreAccessoriesSnapshot?
    ) async {
        await startIfNeeded()
        guard let box else { return }
        await mutations.submit(key: key) {
            let updated = await Task.detached(priority: .userInitiated) {
                work(box.engine)
            }.value
            if let updated {
                self.publish(updated)
            }
        }
    }
}

/// Runs work one piece at a time per key. Work handed in while a key is busy waits, and only the
/// newest waiting piece for that key is kept. Different keys don't wait for each other.
///
/// Not generic on purpose: Swift 6.3's optimizer crashes on the deinit of a generic version of this
/// class (`EarlyPerfInliner`, Xcode 26.6), so the work is a type-erased closure.
@MainActor
final class LatestWinsQueue {
    typealias Work = @MainActor () async -> Void

    private var pending: [String: Work] = [:]
    private var running: Set<String> = []

    /// Hands in `work` for `key`. The call that finds the key idle runs it, then whatever arrived
    /// meanwhile, and returns when the key is idle again; a call that finds it busy returns at once.
    func submit(key: String, _ work: @escaping Work) async {
        pending[key] = work
        guard !running.contains(key) else { return }
        running.insert(key)
        defer { running.remove(key) }
        while let next = pending.removeValue(forKey: key) {
            await next()
        }
    }
}
