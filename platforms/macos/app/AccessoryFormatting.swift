import AppKit
import SwiftUI

// Formatting, presets and color conversion shared by the accessory settings pages.

func snapDpi(_ dpi: Int, min lower: Int, max upper: Int, step: Int) -> Int {
    let step = Swift.max(step, 1)
    let bounded = Swift.max(upper, lower)
    let snapped = ((dpi + step / 2) / step) * step
    return Swift.min(bounded, Swift.max(lower, snapped))
}

private let mxBacklightDurationChoices: [UInt16] = [5, 10, 15, 30, 45, 60, 90, 120, 180, 300]

func backlightDurations(including current: UInt16) -> [UInt16] {
    var values = mxBacklightDurationChoices
    if !values.contains(current) {
        values.append(current)
        values.sort()
    }
    return values
}

func formatDuration(_ seconds: UInt16) -> String {
    seconds < 60 ? "\(seconds) sec" : "\(seconds / 60) min"
}

func formatRate(_ hz: UInt16) -> String {
    hz >= 1000 ? "\(hz / 1000) kHz" : "\(hz) Hz"
}

func keychronRates(maxHz: UInt16, including current: UInt16) -> [UInt16] {
    var rates = [125, 250, 500, 1000, 2000, 4000].map(UInt16.init).filter { $0 <= maxHz }
    if !rates.contains(current) {
        rates.append(current)
        rates.sort()
    }
    return rates
}

func razerPercent(_ raw: UInt8) -> Int {
    Int((Double(raw) / 2.55).rounded())
}

func razerRaw(_ percent: Int) -> UInt8 {
    let raw = (Double(percent) * 2.55).rounded()
    return UInt8(Swift.min(255, Swift.max(0, raw)))
}

extension CoreBacklightEffect {
    var title: String {
        switch self {
        case .staticLight: "Static"
        case .contrast: "Contrast"
        case .breathing: "Breathing"
        case .waves: "Waves"
        case .reaction: "Reaction"
        case .random: "Random"
        }
    }
}

extension CoreRgbEffect {
    var title: String {
        switch self {
        case .off: "Off"
        case .fixed: "Fixed"
        case .breathing: "Breathing"
        case .colorCycle: "Color Cycle"
        case .colorWave: "Color Wave"
        }
    }

    var usesColor: Bool { self == .fixed || self == .breathing }
    var usesSpeed: Bool { self == .breathing || self == .colorCycle || self == .colorWave }
}

extension Color {
    init(rgb: CoreRgbColor) {
        self.init(red: Double(rgb.red) / 255, green: Double(rgb.green) / 255, blue: Double(rgb.blue) / 255)
    }

    init(razer: CoreRazerRgb) {
        self.init(red: Double(razer.red) / 255, green: Double(razer.green) / 255, blue: Double(razer.blue) / 255)
    }

    var rgbColor: CoreRgbColor {
        let bytes = rgbBytes
        return CoreRgbColor(red: bytes.0, green: bytes.1, blue: bytes.2)
    }

    var razerRgb: CoreRazerRgb {
        let bytes = rgbBytes
        return CoreRazerRgb(red: bytes.0, green: bytes.1, blue: bytes.2)
    }

    private var rgbBytes: (UInt8, UInt8, UInt8) {
        let ns = NSColor(self).usingColorSpace(.sRGB) ?? .black
        return (
            UInt8((ns.redComponent * 255).rounded()),
            UInt8((ns.greenComponent * 255).rounded()),
            UInt8((ns.blueComponent * 255).rounded())
        )
    }
}
