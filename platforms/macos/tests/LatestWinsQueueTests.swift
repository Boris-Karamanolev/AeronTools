import Foundation
import Testing
@testable import AeronTools

// MARK: - Engine write coalescing

@Suite("Engine writes run one at a time per key, newest waiting value wins")
@MainActor
struct LatestWinsQueueTests {
    /// Holds the first piece of work until the test lets it go.
    @MainActor
    private final class Gate {
        var performed: [String] = []
        var waiting: CheckedContinuation<Void, Never>?

        func hold() async {
            await withCheckedContinuation { waiting = $0 }
        }

        func waitUntilHeld() async {
            while waiting == nil {
                await Task.yield()
            }
        }

        func open() {
            waiting?.resume()
            waiting = nil
        }
    }

    @Test("Work for a busy key replaces what was already waiting for that key")
    func newestWaitingWins() async {
        let queue = LatestWinsQueue()
        let gate = Gate()
        let first = Task { @MainActor in
            await queue.submit(key: "slider") {
                gate.performed.append("first")
                await gate.hold()
            }
        }
        await gate.waitUntilHeld()

        // The key is busy, so these return at once and leave their work to the call that is running.
        await queue.submit(key: "slider") { gate.performed.append("second") }
        await queue.submit(key: "slider") { gate.performed.append("third") }
        #expect(gate.performed == ["first"])

        gate.open()
        await first.value
        #expect(gate.performed == ["first", "third"])

        // Idle again: the next piece of work runs straight away.
        await queue.submit(key: "slider") { gate.performed.append("fourth") }
        #expect(gate.performed == ["first", "third", "fourth"])
    }

    @Test("Razer dock brightness and lighting writes wait in separate lines, so neither replaces the other")
    func razerBrightnessAndLightingBothArrive() async {
        let lighting = CoreRazerLighting(
            mode: .staticColor,
            primary: CoreRazerRgb(red: 255, green: 0, blue: 0),
            secondary: CoreRazerRgb(red: 0, green: 0, blue: 255),
            breathing: .single,
            waveDirection: .leftToRight
        )
        let brightnessKey = SharedCoreEngine.razerDockLightingKey(brightness: 128, lighting: nil)
        let lightingKey = SharedCoreEngine.razerDockLightingKey(brightness: nil, lighting: lighting)
        let bothKey = SharedCoreEngine.razerDockLightingKey(brightness: 128, lighting: lighting)
        #expect(Set([brightnessKey, lightingKey, bothKey]).count == 3)
        // Whatever the values, one kind of write always lands in the same line.
        #expect(brightnessKey == SharedCoreEngine.razerDockLightingKey(brightness: 0, lighting: nil))

        let queue = LatestWinsQueue()
        let gate = Gate()
        // A write is at the device while the user drags the slider and then changes the effect.
        let inFlight = Task { @MainActor in
            await queue.submit(key: brightnessKey) {
                gate.performed.append("brightness 10")
                await gate.hold()
            }
        }
        await gate.waitUntilHeld()
        await queue.submit(key: brightnessKey) { gate.performed.append("brightness 20") }
        await queue.submit(key: lightingKey) { gate.performed.append("lighting wave") }
        await queue.submit(key: brightnessKey) { gate.performed.append("brightness 30") }
        // The lighting write didn't wait for the brightness line.
        #expect(gate.performed == ["brightness 10", "lighting wave"])

        gate.open()
        await inFlight.value
        // The last brightness and the lighting edit both reached the device.
        #expect(gate.performed == ["brightness 10", "lighting wave", "brightness 30"])
    }
}
