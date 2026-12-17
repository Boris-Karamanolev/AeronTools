import Foundation
import Testing
@testable import AeronTools

@Suite("Smooth scrolling glide")
struct SmoothScrollTests {
    /// Runs a glide frame by frame at a refresh rate; returns the pixels posted and the frames it took.
    private func glide(_ pixels: Double, hertz: Double) -> (posted: Int32, frames: Int) {
        let share = 1 - exp(-(1 / hertz) / WheelGlide.easing)
        var remaining = pixels
        var carry = 0.0
        var posted: Int32 = 0
        var frames = 0
        while remaining != 0 && frames < 1000 {
            posted += WheelGlide.advance(&remaining, carry: &carry, by: share)
            frames += 1
        }
        return (posted, frames)
    }

    @Test("A wheel step glides exactly its distance and settles within half a second", arguments: [60.0, 120.0, 165.0])
    func stepSettles(hertz: Double) {
        for lines in [1.0, -1.0, 3.0] {
            let result = glide(lines * WheelGlide.pixelsPerLine, hertz: hertz)
            #expect(result.posted == Int32(lines * WheelGlide.pixelsPerLine))
            #expect(Double(result.frames) / hertz < 0.5)
        }
    }

    @Test("Another step the same way adds to the glide; turning the wheel back replaces it")
    func reversal() {
        #expect(WheelGlide.add(40, to: 25) == 65)
        #expect(WheelGlide.add(-40, to: 25) == -40)
        #expect(WheelGlide.add(0, to: 25) == 25)
    }
}
