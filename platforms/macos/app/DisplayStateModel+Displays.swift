import SwiftUI
import CoreGraphics
import AppKit
import Observation

// The list of external displays, connecting new ones, and turning the built-in screen off and on.

extension DisplayStateModel {
    // MARK: - Refresh Display Hierarchy

    /// Runs after every display event, so it only publishes when something actually changed. Then asks the engine
    /// whether the built-in screen should go off or back on. `externalAdded` is set when the event added a monitor.
    public func refreshDisplays(externalAdded: Bool = false) {
        guard !isTransitioning else { return }

        let screenMap = getScreenNames()

        if let builtin = DisplayHardwareManager.shared.findBuiltinDisplayID() {
            if builtinDisplayID != builtin {
                builtinDisplayID = builtin
                UserDefaults.standard.set(Int(builtin), forKey: "cachedBuiltinDisplayID")
            }
            if !isBuiltinPresent {
                isBuiltinPresent = true
            }
        }

        // Exclude Aeron Tools' Wireless Virtual Display so it is managed solely by the Wireless Display card.
        let ids = DisplayHardwareManager.shared.getExternalDisplayIDs(builtinID: builtinDisplayID)
            .filter { !VirtualDisplayManager.isVirtualDisplay($0) }
        var detected: [ExternalDisplayInfo] = []
        var connected: [CGDirectDisplayID] = []
        for id in ids {
            let name = screenMap[id] ?? "External Display"
            if var existing = externalDisplays.first(where: { $0.id == id }) {
                existing.name = name
                detected.append(existing)
            } else {
                detected.append(makeDisplayInfo(id: id, name: name, siblings: ids))
                connected.append(id)
            }
        }

        let removed = externalDisplays.map(\.id).filter { !ids.contains($0) }
        for id in removed {
            connectTasks.removeValue(forKey: id)?.cancel()
            DisplayHardwareManager.shared.forgetGamma(for: id)
        }
        if detected != externalDisplays {
            externalDisplays = detected
        }
        for id in connected {
            monitorConnected(id)
        }

        if let bID = builtinDisplayID {
            // On only for the privacy dot, it is still off as far as everything else goes.
            let turnedOff = !isDisplayActive(bID) || isPanelAwakeForCapture
            if turnedOff != isBuiltinTurnedOff {
                isBuiltinTurnedOff = turnedOff
            }
        }
        // The monitors the built-in screen is off for: recorded while it is on, so the placeholder display macOS
        // adds once the panel is off and the last monitor is unplugged is never one of them. Also seeded when empty:
        // the panel may already be off at launch (e.g. left off by a killed previous run).
        if !isBuiltinTurnedOff || knownMonitors.isEmpty {
            knownMonitors = Set(detected.map { MonitorIdentity(displayID: $0.id) })
        }

        // Also covers launch with a monitor already attached, where no "display added" event arrives.
        let previousCount = previousExternalCount
        previousExternalCount = detected.count
        applyBuiltinPolicy(externalAdded: externalAdded, previousExternalCount: previousCount)

        updateBrightnessObservers()
        updateCaffeine()
        updateCaptureWake()
    }

    func getScreenNames() -> [CGDirectDisplayID: String] {
        var dict: [CGDirectDisplayID: String] = [:]
        for screen in NSScreen.screens {
            if let num = screen.displayID {
                dict[num] = screen.localizedName
            }
        }
        return dict
    }

    /// Identical monitors without serial numbers share an identity, so later twins get a numbered key.
    func settingsKey(for id: CGDirectDisplayID, siblings: [CGDirectDisplayID]) -> String {
        let identity = MonitorIdentity(displayID: id)
        let twins = siblings.filter { MonitorIdentity(displayID: $0) == identity }.sorted()
        let index = twins.firstIndex(of: id) ?? 0
        return index == 0 ? identity.key : "\(identity.key)#\(index + 1)"
    }

    func makeDisplayInfo(id: CGDirectDisplayID, name: String, siblings: [CGDirectDisplayID]) -> ExternalDisplayInfo {
        let key = settingsKey(for: id, siblings: siblings)
        let saved = MonitorSettingsStore.shared.settings(for: key)

        return ExternalDisplayInfo(
            id: id,
            settingsKey: key,
            name: name,
            brightness: DisplayHardwareManager.shared.nativeBrightness(for: id) ?? saved?.brightness ?? 0.75,
            // A monitor with nothing saved shows these until its own values are read over DDC.
            volume: saved?.volume ?? 0.5,
            isMuted: saved?.isMuted ?? false,
            inputSources: saved?.inputCodes ?? [],
            currentInput: nil,
            hasHardwareControl: true
        )
    }

    /// Brings a newly seen monitor in sync: re-applies the levels saved for it, or reads its real values over DDC
    /// the first time it's seen. A level set by hand stays across disconnects.
    func monitorConnected(_ id: CGDirectDisplayID) {
        connectTasks[id]?.cancel()
        connectTasks[id] = Task { @MainActor in
            // A replacement task may already own the slot if this one was cancelled.
            defer {
                if !Task.isCancelled {
                    connectTasks[id] = nil
                }
            }
            guard let display = externalDisplays.first(where: { $0.id == id }) else { return }
            let saved = MonitorSettingsStore.shared.settings(for: display.settingsKey)
            let isNative = DisplayHardwareManager.shared.supportsNativeBrightness(id)
            let engine = SharedCoreEngine.shared
            let engineID = Self.engineDisplayID(id)
            let hasDDC = await engine.displayHasDDC(engineID)
            guard !Task.isCancelled else { return }

            mutateDisplay(id) { $0.hasHardwareControl = isNative || hasDDC }
            applyGamma(for: id)

            // The engine picks each level's source: automation, then the saved level, then the monitor's own.
            switch displayInitialBrightness(automation: automationBrightness(), saved: saved?.brightness,
                                            native: isNative, hasDdc: hasDDC) {
            case .set(let level):
                updateBrightness(for: id, level: level)
            case .readFromMonitor:
                if let reading = await engine.readDisplayValue(DDCVCP.brightness, from: engineID), reading.max > 0 {
                    guard !Task.isCancelled else { return }
                    mutateDisplay(id) { $0.brightness = Float(reading.current) / Float(reading.max) }
                }
            case .keep:
                break
            }

            guard hasDDC, !Task.isCancelled else { return }

            switch displayInitialVolume(saved: saved?.volume, hasDdc: hasDDC) {
            case .set(let level):
                updateVolume(for: id, level: level)
                if saved?.isMuted == true {
                    setMonitorMuted(true, for: id)
                }
            case .readFromMonitor:
                if let reading = await engine.readDisplayValue(DDCVCP.volume, from: engineID), reading.max > 0 {
                    guard !Task.isCancelled else { return }
                    mutateDisplay(id) { $0.volume = Float(reading.current) / Float(reading.max) }
                }
            case .keep:
                break
            }

            await refreshInputSource(for: id)
            if saved?.inputSources == nil {
                await loadInputSources(for: id)
            }
        }
    }

    func mutateDisplay(_ id: CGDirectDisplayID, _ change: (inout ExternalDisplayInfo) -> Void) {
        guard let index = externalDisplays.firstIndex(where: { $0.id == id }) else { return }
        var display = externalDisplays[index]
        change(&display)
        if display != externalDisplays[index] {
            externalDisplays[index] = display
        }
    }

    // MARK: - Built-in Screen Control
    // The engine switches the built-in screen and remembers which panel it turned off, across launches.

    /// Asks the engine whether to turn the built-in screen off or back on, and does it.
    func applyBuiltinPolicy(externalAdded: Bool, previousExternalCount: Int) {
        // Switching the screen refreshes the displays, which asks again; never decide inside a decision. While the
        // panel is on for the privacy dot, the microphone and camera decide.
        guard !isApplyingBuiltinPolicy, !isPanelAwakeForCapture else { return }
        // Asleep, a monitor looks unplugged and macOS can't switch screens: decide again once they wake. Only the
        // monitors the screen was turned off for count: macOS's placeholder display, or no monitor at all, never
        // keeps the built-in screen dark.
        let knownMonitorAsleep = DisplayHardwareManager.shared.asleepDisplayIDs().contains {
            knownMonitors.contains(MonitorIdentity(displayID: $0))
        }
        if screensAsleep || knownMonitorAsleep {
            noteBuiltinDecision("Built-in screen: waiting, displays asleep")
            return
        }
        // Not started yet, the engine can't switch anything: that is no failed switch to wait out. The displays are
        // read again as soon as it has started (AppDelegate).
        guard SharedCoreEngine.shared.isStarted else {
            noteBuiltinDecision("Built-in screen: waiting for the engine to start")
            return
        }
        if let retryAfter = builtinSwitchRetryAfter, Date() < retryAfter {
            noteBuiltinDecision("Built-in screen: waiting after a failed switch")
            return
        }
        isApplyingBuiltinPolicy = true
        defer { isApplyingBuiltinPolicy = false }
        // Until the engine has started, fall back to what this side found.
        let state = SharedCoreEngine.shared.builtinDisplayState()
        let observation = CoreScreenObservation(
            builtinPresent: state?.present ?? (builtinDisplayID != nil),
            builtinOff: state?.isTurnedOff ?? builtinDisplayID.map { !isDisplayActive($0) } ?? false,
            externalCount: UInt32(externalDisplays.count),
            previousExternalCount: UInt32(previousExternalCount),
            externalAdded: externalAdded,
            knownExternalsRecorded: !knownMonitors.isEmpty,
            anyKnownExternalActive: externalDisplays.contains {
                isDisplayActive($0.id) && knownMonitors.contains(MonitorIdentity(displayID: $0.id))
            },
            virtualDisplayActive: WirelessDisplayManager.shared.hasActiveVirtualDisplay,
            transitioning: isTransitioning
        )
        let action = displayBuiltinAction(observation: observation, autoTurnOff: autoTurnOffBuiltin)
        // One line per decision that differs from the last, so a plug or unplug can be read back afterwards.
        let summary = "Built-in screen: \(action) (off \(observation.builtinOff), externals \(observation.externalCount) "
            + "was \(observation.previousExternalCount), added \(observation.externalAdded), "
            + "known \(observation.knownExternalsRecorded) active \(observation.anyKnownExternalActive), "
            + "transitioning \(observation.transitioning), auto \(autoTurnOffBuiltin))"
        noteBuiltinDecision(summary)
        switch action {
        case .turnOn:
            turnOnBuiltin()
        case .turnOff:
            turnOffBuiltinDisplay()
        case .keep:
            break
        }
    }

    /// Logs a built-in screen decision when it differs from the last one.
    func noteBuiltinDecision(_ summary: String) {
        guard summary != lastBuiltinDecision else { return }
        lastBuiltinDecision = summary
        dlog(summary)
    }

    /// How long a failed switch waits before the next try, by failures in a row: a switch right after the lid opens
    /// often fails while macOS is still reconfiguring, so it is tried again soon, then only every 30 s.
    static let builtinSwitchRetryDelays: [TimeInterval] = [2, 5, 30]

    /// Records how a switch of the built-in screen went. A failure schedules the next decision itself, so a dark
    /// screen doesn't wait for some later display event.
    func noteBuiltinSwitch(succeeded: Bool) {
        builtinSwitchRetryTask?.cancel()
        guard !succeeded else {
            builtinSwitchFailures = 0
            builtinSwitchRetryAfter = nil
            return
        }
        let delays = Self.builtinSwitchRetryDelays
        let delay = delays[min(builtinSwitchFailures, delays.count - 1)]
        builtinSwitchFailures += 1
        builtinSwitchRetryAfter = Date().addingTimeInterval(delay)
        builtinSwitchRetryTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            self.refreshDisplays()
        }
    }

    public func toggleBuiltinDisplay() {
        if isBuiltinTurnedOff {
            turnOnBuiltin()
        } else if canTurnOffBuiltin {
            turnOffBuiltinDisplay()
        }
    }

    /// The engine refuses unless an external monitor is active, so this can't leave the Mac without a screen.
    func turnOffBuiltinDisplay() {
        guard canTurnOffBuiltin, !isTransitioning else {
            dlog("Built-in screen: not turned off (can \(canTurnOffBuiltin), transitioning \(isTransitioning))")
            return
        }
        isTransitioning = true

        let switched = SharedCoreEngine.shared.switchBuiltinDisplay(false)
        noteBuiltinSwitch(succeeded: switched)
        if switched {
            isBuiltinTurnedOff = true
            keyboardRestoreTask?.cancel()
            if prefs.values.turnOffKeyboardWithScreen {
                DisplayHardwareManager.shared.turnOffKeyboardBacklight()
            }
        }

        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(500))
            self.isTransitioning = false
            // Turned off in the middle of a call: wake it for the privacy dot straight away.
            self.updateCaptureWake()
        }
    }

    /// The engine re-enables the panel by the ID it saved at turn-off (built-in detection is unreliable while
    /// the panel is off) and restores its brightness.
    public func turnOnBuiltin() {
        isTransitioning = true
        // Turned on for real, so no longer only for the privacy dot.
        captureWakeMainDisplay = nil
        captureWakeEndTask?.cancel()
        captureWakeEndTask = nil
        // Before the panel lights, so it never comes back black.
        if let id = builtinDisplayID {
            DisplayHardwareManager.shared.setBlackedOut(false, for: id)
        }
        noteBuiltinSwitch(succeeded: SharedCoreEngine.shared.switchBuiltinDisplay(true))
        // Restore regardless of the current setting so the backlight is never left off.
        restoreKeyboardBacklight()
        // The panel comes back asynchronously. Until macOS has reconfigured the displays it still reads as off,
        // so a refresh now would ask to turn it on again. Refresh once it has settled.
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(500))
            self.isTransitioning = false
            self.refreshDisplays()
        }
    }

    /// macOS still lights the panel while it's off, to show the camera and microphone dot, and fills it with a
    /// cropped piece of the desktop. Holding its picture black leaves just the dot.
    func updatePanelBlackout() {
        guard let id = builtinDisplayID else { return }
        DisplayHardwareManager.shared.setBlackedOut(isBuiltinTurnedOff, for: id)
    }

    /// After an unplug, macOS re-applies its own (dark) keyboard backlight state once the display
    /// reconfiguration settles, overriding an immediate restore. The first attempt is synchronous so quitting
    /// still restores it; the saved state is only cleared after the last retry (or at next launch).
    func restoreKeyboardBacklight() {
        keyboardRestoreTask?.cancel()
        DisplayHardwareManager.shared.restoreKeyboardBacklight(clearSaved: false)
        keyboardRestoreTask = Task { @MainActor in
            let delays: [Int] = [500, 1500, 3000]
            for (index, delay) in delays.enumerated() {
                try? await Task.sleep(for: .milliseconds(delay))
                guard !Task.isCancelled else { return }
                DisplayHardwareManager.shared.restoreKeyboardBacklight(clearSaved: index == delays.count - 1)
            }
        }
    }
}
