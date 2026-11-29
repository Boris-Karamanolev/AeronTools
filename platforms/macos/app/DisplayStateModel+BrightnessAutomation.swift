import SwiftUI
import CoreGraphics
import AppKit
import Observation

// Day and night brightness schedules and matching the built-in display.

extension DisplayStateModel {
    // MARK: - Brightness Automation

    func resetBrightnessAutomation() {
        lastMatchedBuiltinBrightness = nil
        lastScheduleIsNight = nil
        // Also runs on wake; re-register in case macOS dropped the notifications while asleep.
        for id in observedBrightnessIDs {
            DisplayHardwareManager.shared.stopObservingBrightness(of: id)
        }
        observedBrightnessIDs.removeAll()
        updateBrightnessObservers()
        runBrightnessAutomation()
        scheduleNextBrightnessTransition()
    }

    /// Sleeps until the next day or night start, so the schedule needs no polling.
    func scheduleNextBrightnessTransition() {
        scheduleTask?.cancel()
        scheduleTask = nil
        guard brightnessAutomation == .schedule else { return }
        let now = Date()
        let next = [scheduleNightStart, scheduleDayStart].compactMap { minutes in
            Calendar.current.nextDate(after: now, matching: DateComponents(hour: minutes / 60, minute: minutes % 60),
                                      matchingPolicy: .nextTime)
        }.min()
        guard let next else { return }
        scheduleTask = Task {
            // A second past the boundary so the minute-of-day check lands on the new side of it.
            try? await Task.sleep(for: .seconds(next.timeIntervalSince(now) + 1))
            guard !Task.isCancelled else { return }
            runBrightnessAutomation()
            scheduleNextBrightnessTransition()
        }
    }

    /// Native displays whose brightness can change outside the app: Apple external displays (to keep their
    /// sliders accurate) and the MacBook screen while external displays follow it.
    func updateBrightnessObservers() {
        let hardware = DisplayHardwareManager.shared
        var wanted = Set(externalDisplays.map(\.id).filter { hardware.supportsNativeBrightness($0) })
        if brightnessAutomation == .matchMacBook, hasExternalDisplays, let bID = builtinDisplayID, !isBuiltinTurnedOff {
            wanted.insert(bID)
        }

        for id in observedBrightnessIDs.subtracting(wanted) {
            hardware.stopObservingBrightness(of: id)
        }
        observedBrightnessIDs.formIntersection(wanted)
        for id in wanted.subtracting(observedBrightnessIDs) where hardware.startObservingBrightness(of: id) {
            observedBrightnessIDs.insert(id)
        }

        polledBrightnessIDs = wanted.subtracting(observedBrightnessIDs)
        if polledBrightnessIDs.isEmpty {
            brightnessPollTask?.cancel()
            brightnessPollTask = nil
        } else if brightnessPollTask == nil {
            brightnessPollTask = Task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(1))
                    for id in polledBrightnessIDs {
                        if let level = hardware.nativeBrightness(for: id) {
                            nativeBrightnessChanged(id, to: level)
                        }
                    }
                }
            }
        }
    }

    func nativeBrightnessChanged(_ displayID: CGDirectDisplayID, to level: Float) {
        if displayID == builtinDisplayID {
            runBrightnessAutomation()
        } else {
            mutateDisplay(displayID) { display in
                if abs(display.brightness - level) > 0.005 {
                    display.brightness = level
                }
            }
        }
    }

    /// The level automation wants right now, or nil when it's off or has nothing to follow.
    func automationBrightness() -> Float? {
        switch brightnessAutomation {
        case .off:
            return nil
        case .matchMacBook:
            guard let bID = builtinDisplayID, !isBuiltinTurnedOff else { return nil }
            return DisplayHardwareManager.shared.nativeBrightness(for: bID)
        case .schedule:
            return scheduleIsNight() ? scheduleNightBrightness : scheduleDayBrightness
        }
    }

    func scheduleIsNight() -> Bool {
        BrightnessSchedule.isNight(minuteOfDay: BrightnessSchedule.minuteOfDay(Date()),
                                   nightStart: scheduleNightStart, dayStart: scheduleDayStart)
    }

    /// Following the MacBook applies every change; the schedule only acts at day/night transitions so manual
    /// adjustments in between stick.
    func runBrightnessAutomation() {
        guard hasExternalDisplays else { return }
        switch brightnessAutomation {
        case .off:
            return
        case .matchMacBook:
            guard let level = automationBrightness() else { return }
            if let last = lastMatchedBuiltinBrightness, abs(last - level) < 0.01 { return }
            lastMatchedBuiltinBrightness = level
            applyBrightnessToAll(level)
        case .schedule:
            let isNight = scheduleIsNight()
            guard isNight != lastScheduleIsNight else { return }
            lastScheduleIsNight = isNight
            applyBrightnessToAll(isNight ? scheduleNightBrightness : scheduleDayBrightness)
        }
    }

    func applyBrightnessToAll(_ level: Float) {
        for display in externalDisplays {
            updateBrightness(for: display.id, level: level)
        }
    }
}
