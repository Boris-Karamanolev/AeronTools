import Carbon.HIToolbox
import Foundation
import Testing
@testable import AeronTools

// MARK: - Contrast Comfort Overlay Tests

@Suite("Contrast Comfort overlay math, scope, schedule, and persistence")
struct ContrastOverlayTests {
    @Test("Tints are 0.5% and 2%, Extra Dim 20% and 40%")
    func strengthStages() {
        for tone in ContrastOverlayTone.allCases {
            let alphas = ContrastOverlayStrength.allCases.map { tone.alpha(at: $0) }
            #expect(alphas == (tone == .extraDim ? [0.20, 0.40] : [0.005, 0.02]))
            #expect(abs(Double(tone.veil(at: .high).alpha) - tone.alpha(at: .high)) < 0.0001)
        }
    }

    @Test("Enhanced Comfort lifts pure blacks and lowers white ceiling")
    func enhancedComfortCompression() {
        let bounds = ContrastOverlayTone.enhancedComfort.outputBounds(at: .high)
        #expect(bounds.blackFloor > 0.005)
        #expect(bounds.whiteCeiling < 0.995)
        #expect(bounds.blackFloor < bounds.whiteCeiling)
    }

    @Test("Extra Dim lowers peak white at High by 40%, keeps black black, and adds no tint")
    func extraDimBehavior() {
        let bounds = ContrastOverlayTone.extraDim.outputBounds(at: .high)
        #expect(bounds.blackFloor == 0)
        #expect(abs(bounds.whiteCeiling - 0.60) < 0.0001)
        let veil = ContrastOverlayTone.extraDim.veil(at: .low)
        #expect(veil.red == 0 && veil.green == 0 && veil.blue == 0)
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

    @Test("Settings round-trip through JSON")
    func settingsPersistenceRoundTrip() throws {
        let original = ContrastOverlaySettings(
            isEnabled: true,
            tone: .softSage,
            strength: .high,
            scope: .externalOnly,
            showCardInPopover: false,
            automation: .nightShift,
            scheduleStartMinutes: 22 * 60 + 15,
            scheduleEndMinutes: 6 * 60 + 30
        )
        let data = try JSONEncoder().encode(original)
        let decoded = try JSONDecoder().decode(ContrastOverlaySettings.self, from: data)
        #expect(decoded == original)
    }

    @Test("Settings saved with the old 5–100% slider, or a stage or tone since removed, keep a close match")
    func legacyIntensityDecode() throws {
        func decode(intensity: Float) throws -> ContrastOverlayStrength {
            let json = """
            {"isEnabled":true,"tone":"enhancedComfort","intensity":\(intensity),"scope":"allDisplays",
             "showCardInPopover":true,"automation":"off","scheduleStartMinutes":1260,"scheduleEndMinutes":420}
            """
            return try JSONDecoder().decode(ContrastOverlaySettings.self, from: Data(json.utf8)).strength
        }
        #expect(try decode(intensity: 0.05) == .low)
        #expect(try decode(intensity: 0.35) == .low)
        #expect(try decode(intensity: 0.5012) == .high)

        let removedStage = """
        {"isEnabled":true,"tone":"warmPaper","strength":"extreme","scope":"allDisplays",
         "showCardInPopover":true,"automation":"off","scheduleStartMinutes":1260,"scheduleEndMinutes":420}
        """
        let decoded = try JSONDecoder().decode(ContrastOverlaySettings.self, from: Data(removedStage.utf8))
        #expect(decoded.strength == .high)
        #expect(decoded.tone == .enhancedComfort)
        let neutral = try JSONDecoder().decode(
            ContrastOverlaySettings.self,
            from: Data(removedStage.replacingOccurrences(of: "warmPaper", with: "neutralMatte").utf8)
        )
        #expect(neutral.tone == .enhancedComfort)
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
