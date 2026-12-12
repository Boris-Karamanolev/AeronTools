import Carbon.HIToolbox
import Foundation
import Testing
@testable import AeronTools

// MARK: - Contrast Comfort Overlay Tests

@Suite("Contrast Comfort overlay math, scope, schedule, and persistence")
struct ContrastOverlayTests {
    @Test("Effective alpha clamps intensity and stays well below full opacity")
    func effectiveAlphaBounds() {
        for tone in ContrastOverlayTone.allCases {
            #expect(tone.effectiveAlpha(for: -0.5) == 0)
            #expect(tone.effectiveAlpha(for: 0) == 0)
            #expect(abs(tone.effectiveAlpha(for: 1.0) - tone.maxAlpha) < 0.0001)
            #expect(abs(tone.effectiveAlpha(for: 2.0) - tone.maxAlpha) < 0.0001)
            #expect(tone.effectiveAlpha(for: 0.25) < tone.effectiveAlpha(for: 0.75))
            #expect(tone.maxAlpha < 0.8)
        }
    }

    @Test("Neutral matte compresses contrast symmetrically around middle gray")
    func neutralMatteSymmetry() {
        let bounds = ContrastOverlayTone.neutralMatte.outputBounds(for: 0.5)
        let alpha = ContrastOverlayTone.neutralMatte.effectiveAlpha(for: 0.5)
        #expect(abs(bounds.blackFloor - (0.5 * alpha)) < 0.0001)
        #expect(abs(bounds.whiteCeiling - (1.0 - 0.5 * alpha)) < 0.0001)
        #expect(bounds.blackFloor > 0)
        #expect(bounds.whiteCeiling < 1)
        #expect(abs((bounds.blackFloor + bounds.whiteCeiling) - 1.0) < 0.0001)
    }

    @Test("Enhanced Comfort lifts pure blacks and lowers white ceiling")
    func enhancedComfortCompression() {
        let bounds = ContrastOverlayTone.enhancedComfort.outputBounds(for: 0.35)
        #expect(bounds.blackFloor > 0.05)
        #expect(bounds.whiteCeiling < 0.95)
        #expect(bounds.blackFloor < bounds.whiteCeiling)
    }

    @Test("Extra Dim lowers peak white much more than it lifts black")
    func extraDimBehavior() {
        let bounds = ContrastOverlayTone.extraDim.outputBounds(for: 0.5)
        #expect(bounds.blackFloor < 0.05)
        #expect(bounds.whiteCeiling < 0.70)
    }

    @Test("Display scope filters built-in and external displays accurately")
    func displayScopeFiltering() {
        #expect(ContrastOverlayScope.allDisplays.includesDisplay(isBuiltin: true))
        #expect(ContrastOverlayScope.allDisplays.includesDisplay(isBuiltin: false))

        #expect(ContrastOverlayScope.builtinOnly.includesDisplay(isBuiltin: true))
        #expect(!ContrastOverlayScope.builtinOnly.includesDisplay(isBuiltin: false))

        #expect(!ContrastOverlayScope.externalOnly.includesDisplay(isBuiltin: true))
        #expect(ContrastOverlayScope.externalOnly.includesDisplay(isBuiltin: false))
    }

    @Test("Schedule window handles overnight and daytime spans and boundaries")
    func scheduleWindowEvaluation() {
        // Overnight: 21:00 (1260) -> 07:00 (420)
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 21 * 60, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 23 * 60 + 30, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 0, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 6 * 60 + 59, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 7 * 60, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 14 * 60, startMinute: 21 * 60, endMinute: 7 * 60))
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 20 * 60 + 59, startMinute: 21 * 60, endMinute: 7 * 60))

        // Same-day: 09:00 -> 17:00
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 9 * 60, startMinute: 9 * 60, endMinute: 17 * 60))
        #expect(ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 12 * 60, startMinute: 9 * 60, endMinute: 17 * 60))
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 17 * 60, startMinute: 9 * 60, endMinute: 17 * 60))
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 8 * 60 + 59, startMinute: 9 * 60, endMinute: 17 * 60))

        // Equal start and end is an empty window
        #expect(!ContrastOverlaySchedule.isWithinWindow(minuteOfDay: 12 * 60, startMinute: 12 * 60, endMinute: 12 * 60))
    }

    @Test("Settings clamp intensity and round-trip through JSON")
    func settingsPersistenceRoundTrip() throws {
        let original = ContrastOverlaySettings(
            isEnabled: true,
            tone: .warmPaper,
            intensity: 0.62,
            scope: .externalOnly,
            showCardInPopover: false,
            automation: .nightShift,
            scheduleStartMinutes: 22 * 60 + 15,
            scheduleEndMinutes: 6 * 60 + 30
        )
        let data = try JSONEncoder().encode(original)
        let decoded = try JSONDecoder().decode(ContrastOverlaySettings.self, from: data)
        #expect(decoded == original)

        let clampedLow = ContrastOverlaySettings(
            isEnabled: false, tone: .enhancedComfort, intensity: 0.0,
            scope: .allDisplays, showCardInPopover: true,
            automation: .off, scheduleStartMinutes: 0, scheduleEndMinutes: 0
        )
        #expect(clampedLow.intensity == ContrastOverlaySettings.minimumIntensity)
    }

    @Test("Settings saved by builds that only had a schedule switch keep their schedule")
    func legacyScheduleSettingsDecode() throws {
        func decode(scheduleEnabled: Bool) throws -> ContrastOverlaySettings {
            let json = """
            {"isEnabled":true,"tone":"enhancedComfort","intensity":0.3,"scope":"allDisplays","showCardInPopover":true,
             "scheduleEnabled":\(scheduleEnabled),"scheduleStartMinutes":1260,"scheduleEndMinutes":420}
            """
            return try JSONDecoder().decode(ContrastOverlaySettings.self, from: Data(json.utf8))
        }
        #expect(try decode(scheduleEnabled: true).automation == .schedule)
        #expect(try decode(scheduleEnabled: false).automation == .off)
        #expect(try decode(scheduleEnabled: true).scheduleStartMinutes == 21 * 60)
    }

    @Test("Contrast Comfort hotkey round-trips through engine hotkey storage")
    func contrastHotkeyRoundTrip() {
        let shortcut = KeyboardShortcut(
            keyCode: UInt32(kVK_ANSI_C),
            carbonModifiers: UInt32(cmdKey | optionKey),
            keyLabel: "C"
        )
        let encoded = HotKeyManager.hotkeys(from: [.toggleContrastOverlay: shortcut])
        let decoded = HotKeyManager.shortcuts(from: encoded)
        #expect(decoded[.toggleContrastOverlay] == shortcut)
        #expect(HotKeyAction.toggleContrastOverlay.carbonID > 0)
    }
}
