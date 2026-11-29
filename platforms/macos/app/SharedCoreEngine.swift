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

    public private(set) var snapshot: CoreAppSnapshot?
    public private(set) var lastError: String?
    public private(set) var isInitialized: Bool = false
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

    /// Lazily initializes the underlying Rust `AeronCore` instance off the main thread
    /// and publishes the initial snapshot.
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
            let created = await Task.detached(priority: .userInitiated) { () -> (EngineBox, CoreAppSnapshot) in
                let engine = AeronEngine()
                _ = engine.setPreferences(prefs: prefs)
                let initial = engine.snapshot()
                return (EngineBox(engine), initial)
            }.value
            self.box = created.0
            self.snapshot = created.1
            self.isInitialized = true
            self.reportBatteryAlerts(created.1)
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

    /// Only accessories are read here: the Mac UI gets displays, sensors and Game Mode from its own
    /// managers, and a full engine snapshot spawns helper processes and reads the SMC.
    private func pullSnapshot() async {
        guard let box, snapshot != nil else { return }
        let accessories = await Task.detached(priority: .utility) {
            box.engine.accessoriesSnapshot()
        }.value
        // Re-read after the await: a mutation may have published a newer snapshot meanwhile.
        guard var updated = snapshot, accessories != updated.accessories else { return }
        updated.accessories = accessories
        self.snapshot = updated
        reportBatteryAlerts(updated)
    }

    private func reportBatteryAlerts(_ snapshot: CoreAppSnapshot) {
        let accessories = snapshot.accessories
        let reports: [(String, String, UInt8?, Bool)] = [
            ("mx-master", accessories.mxMaster.name, accessories.mxMaster.batteryPercent, accessories.mxMaster.isCharging),
            ("mx-keyboard", accessories.mxKeyboard.name, accessories.mxKeyboard.batteryPercent, accessories.mxKeyboard.isCharging),
            ("logitech-g-mouse", accessories.logitechGMouse.name, accessories.logitechGMouse.batteryPercent, accessories.logitechGMouse.isCharging),
            ("logitech-g-keyboard", accessories.logitechGKeyboard.name, accessories.logitechGKeyboard.batteryPercent, accessories.logitechGKeyboard.isCharging),
            ("keychron", accessories.keychronM3Mini.name, accessories.keychronM3Mini.batteryPercent, accessories.keychronM3Mini.isCharging),
        ]
        for (id, name, percent, charging) in reports {
            AccessoryBatteryAlerts.shared.report(id: id, name: name, percent: percent.map(Int.init), isCharging: charging)
        }
    }

    public func refreshAll() async {
        await runMutation { engine in
            engine.refreshAll()
        }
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
        await startIfNeeded()
        guard let box else { return }
        let updated = await Task.detached(priority: .utility) { () -> CoreAppSnapshot in
            box.engine.refreshAccessoriesAndDocks()
            return box.engine.snapshot()
        }.value
        self.snapshot = updated
    }

    /// Wake re-probes HID on the watcher thread, including devices that reconnected while the Mac slept.
    public func systemDidWake() async {
        await startIfNeeded()
        guard let box else { return }
        let updated = await Task.detached(priority: .utility) { () -> CoreAppSnapshot in
            box.engine.systemDidWake()
            return box.engine.snapshot()
        }.value
        self.snapshot = updated
    }

    public func setDisplayBrightness(displayId: String, level: Float) async {
        await runThrowingMutation(key: "setDisplayBrightness.\(displayId)") { engine in
            try engine.setDisplayBrightness(displayId: displayId, level: level)
        }
    }

    public func stepAllBrightness(delta: Float) async {
        await runThrowingMutation(key: nil) { engine in
            try engine.stepAllBrightness(delta: delta)
        }
    }

    public func setDisplayVolume(displayId: String, level: Float) async {
        await runThrowingMutation(key: "setDisplayVolume.\(displayId)") { engine in
            try engine.setDisplayVolume(displayId: displayId, level: level)
        }
    }

    public func setDisplayMuted(displayId: String, muted: Bool) async {
        await runThrowingMutation(key: "setDisplayMuted.\(displayId)") { engine in
            try engine.setDisplayMuted(displayId: displayId, muted: muted)
        }
    }

    public func setDisplayInput(displayId: String, inputCode: UInt8) async {
        await runThrowingMutation(key: "setDisplayInput.\(displayId)") { engine in
            try engine.setDisplayInput(displayId: displayId, inputCode: inputCode)
        }
    }

    public func setBuiltinDisplayEnabled(_ enabled: Bool) async {
        await runThrowingMutation { engine in
            try engine.setBuiltinDisplayEnabled(enabled: enabled)
        }
    }

    public func toggleBuiltinDisplay() async {
        await runThrowingMutation(key: nil) { engine in
            try engine.toggleBuiltinDisplay()
        }
    }

    public func setGameModePolicy(_ policy: CoreGameModePolicy) async {
        await runThrowingMutation { engine in
            try engine.setGameModePolicy(policy: policy)
        }
    }

    public func toggleGameModeForced() async {
        await runThrowingMutation(key: nil) { engine in
            try engine.toggleGameModeForced()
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
        activeStage: UInt8,
        dpi: UInt16,
        reportRateHz: UInt16,
        liftOffMm: UInt8,
        motionSync: Bool,
        angleSnapping: Bool
    ) async {
        await runMutation { engine in
            engine.setKeychronSettings(
                activeStage: activeStage,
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
        await runMutation { engine in
            engine.setRazerDockLighting(brightness: brightness, lighting: lighting)
        }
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

    @ObservationIgnored private var pendingMutations: [String: @Sendable (AeronEngine) -> CoreAppSnapshot] = [:]
    @ObservationIgnored private var runningMutations: Set<String> = []

    /// Runs accessory writes one at a time per setter, newest value wins. Sliders and colour pickers fire many
    /// changes a second; detached tasks would reach the device in any order and could leave it on a stale value.
    private func runMutation(
        key: String = #function,
        _ work: @escaping @Sendable (AeronEngine) -> CoreAppSnapshot
    ) async {
        await startIfNeeded()
        guard let box else { return }
        pendingMutations[key] = work
        guard !runningMutations.contains(key) else { return }
        runningMutations.insert(key)
        defer { runningMutations.remove(key) }
        while let next = pendingMutations.removeValue(forKey: key) {
            let updated = await Task.detached(priority: .userInitiated) {
                next(box.engine)
            }.value
            self.snapshot = updated
            self.lastError = nil
        }
    }

    @ObservationIgnored private var pendingThrowing: [String: @Sendable (AeronEngine) throws -> CoreAppSnapshot] = [:]
    @ObservationIgnored private var runningThrowing: Set<String> = []

    /// Like `runMutation`, for engine calls that can fail. Pass `key: nil` for calls that must all run
    /// (relative steps); otherwise only the newest pending value per key is sent.
    private func runThrowingMutation(
        key: String? = #function,
        _ work: @escaping @Sendable (AeronEngine) throws -> CoreAppSnapshot
    ) async {
        await startIfNeeded()
        guard let box else { return }
        guard let key else {
            apply(await Self.run(work, on: box))
            return
        }
        pendingThrowing[key] = work
        guard !runningThrowing.contains(key) else { return }
        runningThrowing.insert(key)
        defer { runningThrowing.remove(key) }
        while let next = pendingThrowing.removeValue(forKey: key) {
            apply(await Self.run(next, on: box))
        }
    }

    private static func run(
        _ work: @escaping @Sendable (AeronEngine) throws -> CoreAppSnapshot,
        on box: EngineBox
    ) async -> Result<CoreAppSnapshot, Error> {
        await Task.detached(priority: .userInitiated) { () -> Result<CoreAppSnapshot, Error> in
            do {
                return .success(try work(box.engine))
            } catch {
                return .failure(error)
            }
        }.value
    }

    private func apply(_ result: Result<CoreAppSnapshot, Error>) {
        switch result {
        case .success(let updated):
            self.snapshot = updated
            self.lastError = nil
        case .failure(let error):
            self.lastError = error.localizedDescription
        }
    }
}
