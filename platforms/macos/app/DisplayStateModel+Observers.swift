import SwiftUI
import CoreGraphics
import AppKit
import Observation

// Display, power, wake and space notifications, and the checks that follow them.

extension DisplayStateModel {
    // MARK: - System Event Observers

    func setupReconfigurationCallback() {
        CGDisplayRegisterReconfigurationCallback({ (display, flags, userInfo) in
            guard let userInfo = userInfo else { return }
            let model = Unmanaged<DisplayStateModel>.fromOpaque(userInfo).takeUnretainedValue()
            Task { @MainActor in
                model.handleReconfiguration(display: display, flags: flags)
            }
        }, Unmanaged.passUnretained(self).toOpaque())
    }

    func setupNotificationObservers() {
        NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { @MainActor in
                let model = DisplayStateModel.shared
                model.refreshDisplays()
                model.scheduleSettleChecks()
            }
        }

        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { @MainActor in
                let model = DisplayStateModel.shared
                // Woken with no screen to wake (lid opened after the monitor was unplugged in clamshell mode),
                // macOS may not post screensDidWake; the built-in screen must not wait for it.
                model.screensAsleep = false
                model.refreshDisplays()
                model.scheduleSettleChecks()
                DisplayHardwareManager.shared.reapplyGamma()
                model.resetBrightnessAutomation()
            }
        }

        // Asleep, monitors read as inactive (as if unplugged) and displays can't be reconfigured, so the built-in
        // screen policy waits; on wake the displays are read again.
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.screensDidSleepNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { @MainActor in
                DisplayStateModel.shared.screensAsleep = true
            }
        }
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.screensDidWakeNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { @MainActor in
                let model = DisplayStateModel.shared
                model.screensAsleep = false
                model.refreshDisplays()
                model.scheduleSettleChecks()
            }
        }

        // The schedule sleeps until the next transition, which moves when the clock or time zone does.
        for name in [Notification.Name.NSSystemClockDidChange, .NSSystemTimeZoneDidChange] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
                Task { @MainActor in
                    let model = DisplayStateModel.shared
                    model.runBrightnessAutomation()
                    model.scheduleNextBrightnessTransition()
                }
            }
        }
    }


    /// macOS can report an unplug late, or not at all, so re-check for a few seconds after any display event.
    func scheduleSettleChecks() {
        settleTask?.cancel()
        settleTask = Task {
            for delay in [1, 2, 4] {
                try? await Task.sleep(for: .seconds(delay))
                guard !Task.isCancelled else { return }
                refreshDisplays()
            }
        }
    }

    /// A missed unplug while the MacBook screen is off would leave the user with no screen at all,
    /// so that one case keeps a slow check running.
    func updateScreenOffFallback() {
        guard isBuiltinTurnedOff else {
            screenOffFallbackTask?.cancel()
            screenOffFallbackTask = nil
            return
        }
        guard screenOffFallbackTask == nil else { return }
        screenOffFallbackTask = Task {
            while !Task.isCancelled {
                // Display events normally handle this; the slow check only backs up a missed unplug.
                try? await Task.sleep(for: .seconds(30))
                guard !Task.isCancelled else { return }
                refreshDisplays()
            }
        }
    }

    func handleReconfiguration(display: CGDirectDisplayID, flags: CGDisplayChangeSummaryFlags) {
        guard !flags.contains(.beginConfigurationFlag) else { return }

        if flags.contains(.addFlag)
            && display != builtinDisplayID
            && CGDisplayIsBuiltin(display) == 0
            && !VirtualDisplayManager.isVirtualDisplay(display) {
            pendingAddedExternals.insert(display)
        }

        // macOS delivers one callback per display; wait for the whole batch before acting.
        reconfigTask?.cancel()
        reconfigTask = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            self.processReconfigurationBatch()
        }
    }

    func processReconfigurationBatch() {
        let added = pendingAddedExternals
        pendingAddedExternals.removeAll()
        defer {
            DisplayHardwareManager.shared.reapplyGamma()
            switchAudioToNewMonitors(added)
            scheduleSettleChecks()
        }

        refreshDisplays(externalAdded: !added.isEmpty)
    }

    /// Routes sound to a newly connected monitor when it's currently playing through the MacBook speakers.
    /// The monitor's audio device can show up a few seconds after the display, so keep retrying briefly.
    func switchAudioToNewMonitors(_ added: Set<CGDirectDisplayID>) {
        guard prefs.values.switchAudioToMonitor, !added.isEmpty else { return }
        audioSwitchTask?.cancel()
        audioSwitchTask = Task { @MainActor in
            for _ in 0..<20 {
                let names = externalDisplays.filter { added.contains($0.id) }.map(\.name)
                for name in names {
                    switch DisplayHardwareManager.shared.switchOutputToMonitorIfOnSpeakers(displayName: name) {
                    case .switched, .notOnSpeakers: return
                    case .monitorAudioNotFound: continue
                    }
                }
                try? await Task.sleep(for: .milliseconds(500))
                guard !Task.isCancelled else { return }
            }
        }
    }
}
