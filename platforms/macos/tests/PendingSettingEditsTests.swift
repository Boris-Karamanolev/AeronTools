import Foundation
import Testing
@testable import AeronTools

// MARK: - Pending accessory edits

@MainActor
@Suite("Accessory setting edits waiting for the engine")
struct PendingSettingEditsTests {
    private struct Group: Equatable {
        var first = 1
        var second = false
        var third = "a"
    }

    private let key = "test.group"

    @Test("A second edit made before the engine answers keeps the first")
    func secondEditKeepsFirst() {
        let edits = PendingSettingEdits()
        let engine = Group()

        let firstPayload = edits.begin(key, engine: engine) { $0.first = 2 }
        #expect(firstPayload == Group(first: 2, second: false, third: "a"))

        // The engine still reports the old state; the next payload must not send `first` back to 1.
        let secondPayload = edits.begin(key, engine: engine) { $0.second = true }
        #expect(secondPayload == Group(first: 2, second: true, third: "a"))
        #expect(edits.value(key, engine: engine) == Group(first: 2, second: true, third: "a"))
    }

    @Test("The draft outlives the first answer and any unrelated publish, and goes with the last answer")
    func draftClearsWithLastAnswer() {
        let edits = PendingSettingEdits()
        _ = edits.begin(key, engine: Group()) { $0.first = 2 }
        _ = edits.begin(key, engine: Group()) { $0.second = true }

        // The engine publishes the first write's result while the second is still on its way.
        let afterFirst = Group(first: 2, second: false, third: "a")
        edits.finish(key)
        #expect(edits.value(key, engine: afterFirst) == Group(first: 2, second: true, third: "a"))

        // A third edit in that window still builds on both.
        let third = edits.begin(key, engine: afterFirst) { $0.third = "b" }
        #expect(third == Group(first: 2, second: true, third: "b"))

        edits.finish(key)
        edits.finish(key)
        // Nothing pending: the engine's word is shown again, even where the device refused a change.
        let published = Group(first: 2, second: true, third: "a")
        #expect(edits.value(key, engine: published) == published)
    }

    @Test("Groups don't share drafts, and an absent accessory has nothing to edit")
    func groupsAreSeparate() {
        let edits = PendingSettingEdits()
        _ = edits.begin(key, engine: Group()) { $0.first = 9 }
        #expect(edits.value("other.group", engine: Group()) == Group())

        let missing: Group? = nil
        #expect(edits.begin("absent", engine: missing) { $0.first = 5 } == nil)
        #expect(edits.value("absent", engine: missing) == nil)
        // A stray answer for a group with nothing pending changes nothing.
        edits.finish("absent")
        #expect(edits.value(key, engine: Group())?.first == 9)
    }

    @Test("A Keychron stage the mouse does not list falls back to 1600 DPI")
    func keychronStageDpi() {
        #expect(AccessorySettings.keychronStageDpi([800, 1600, 3200], stage: 2) == 3200)
        #expect(AccessorySettings.keychronStageDpi([800], stage: 4) == 1600)
        #expect(AccessorySettings.keychronStageDpi([], stage: 0) == 1600)
    }
}
