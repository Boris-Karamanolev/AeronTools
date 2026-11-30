import Foundation
import CoreGraphics

// What the Mac app adds to the engine's Wireless Display settings: the text the pickers show and the
// sizes the virtual display and the stream are built from. The generated enums can't list their own
// cases, so each `allCases` is written out in picker order.

// MARK: - Connection Mode

nonisolated extension CoreWirelessConnectionMode: CaseIterable, Identifiable {
    public static let allCases: [CoreWirelessConnectionMode] = [.sameNetwork, .hotspotSharedInternet, .hotspotScreenOnly]

    public var id: Self { self }

    var title: String {
        switch self {
        case .sameNetwork: return "Same Network (Wi-Fi / LAN)"
        case .hotspotSharedInternet: return "Hotspot · Share Internet"
        case .hotspotScreenOnly: return "Hotspot · Screen Only (Captive)"
        }
    }

    var subtitle: String {
        switch self {
        case .sameNetwork:
            return "Mac and client device are on the same Wi-Fi router or phone hotspot."
        case .hotspotSharedInternet:
            return "Mac shares internet via Wi-Fi hotspot while streaming the virtual display."
        case .hotspotScreenOnly:
            return "Local Wi-Fi hotspot for screen streaming only (intercepts captive portal checks)."
        }
    }
}

// MARK: - Display Resolution Presets

nonisolated extension CoreWirelessDisplayPreset: CaseIterable, Identifiable {
    public static let allCases: [CoreWirelessDisplayPreset] = [
        .teslaModel3Y, .teslaFullBrowser, .ipadPro13, .ipadAir11, .fhd16x9, .qhd16x9, .wuxga16x10, .hd720p, .ultrawide,
    ]

    public var id: Self { self }

    var title: String {
        switch self {
        case .teslaModel3Y: return "Tesla 15.4\" (1920×1200)"
        case .teslaFullBrowser: return "Tesla Browser Canvas (1920×1080)"
        case .ipadPro13: return "iPad Pro 13\" (2064×1548)"
        case .ipadAir11: return "iPad 11\" (1920×1340)"
        case .fhd16x9: return "Full HD 16:9 (1920×1080)"
        case .qhd16x9: return "QHD 16:9 (2560×1440)"
        case .wuxga16x10: return "WUXGA 16:10 (1920×1200)"
        case .hd720p: return "Low Latency 720p (1280×720)"
        case .ultrawide: return "Ultrawide 21:9 (2560×1080)"
        }
    }

    var shortName: String {
        switch self {
        case .teslaModel3Y: return "Tesla 15.4\""
        case .teslaFullBrowser: return "Tesla Canvas"
        case .ipadPro13: return "iPad Pro 13\""
        case .ipadAir11: return "iPad 11\""
        case .fhd16x9: return "1080p Full HD"
        case .qhd16x9: return "1440p QHD"
        case .wuxga16x10: return "1200p WUXGA"
        case .hd720p: return "720p HD"
        case .ultrawide: return "Ultrawide 21:9"
        }
    }

    var width: Int {
        switch self {
        case .teslaModel3Y: return 1920
        case .teslaFullBrowser: return 1920
        case .ipadPro13: return 2064
        case .ipadAir11: return 1920
        case .fhd16x9: return 1920
        case .qhd16x9: return 2560
        case .wuxga16x10: return 1920
        case .hd720p: return 1280
        case .ultrawide: return 2560
        }
    }

    var height: Int {
        switch self {
        case .teslaModel3Y: return 1200
        case .teslaFullBrowser: return 1080
        case .ipadPro13: return 1548
        case .ipadAir11: return 1340
        case .fhd16x9: return 1080
        case .qhd16x9: return 1440
        case .wuxga16x10: return 1200
        case .hd720p: return 720
        case .ultrawide: return 1080
        }
    }

    var aspectRatioLabel: String {
        switch self {
        case .teslaModel3Y, .wuxga16x10: return "16:10"
        case .teslaFullBrowser, .fhd16x9, .qhd16x9, .hd720p: return "16:9"
        case .ipadPro13: return "4:3"
        case .ipadAir11: return "10:7"
        case .ultrawide: return "21:9"
        }
    }
}

// MARK: - Display Scale

nonisolated extension CoreWirelessDisplayScale: CaseIterable, Identifiable {
    public static let allCases: [CoreWirelessDisplayScale] = [.compact, .standard, .crisp, .retina]

    public var id: Self { self }

    var title: String {
        switch self {
        case .compact: return "0.75× (More Space)"
        case .standard: return "1.0× (Native)"
        case .crisp: return "1.5× (HiDPI Scaled)"
        case .retina: return "2.0× (Retina HiDPI)"
        }
    }

    var multiplier: Double {
        switch self {
        case .compact: return 0.75
        case .standard: return 1.0
        case .crisp: return 1.5
        case .retina: return 2.0
        }
    }

    var usesHiDPI: Bool {
        switch self {
        case .compact, .standard: return false
        case .crisp, .retina: return true
        }
    }
}

// MARK: - Display Source

nonisolated extension CoreWirelessDisplaySource: CaseIterable, Identifiable {
    public static let allCases: [CoreWirelessDisplaySource] = [.virtualExtended, .mainDisplayMirror]

    public var id: Self { self }

    var title: String {
        switch self {
        case .virtualExtended: return "Extended Virtual Display"
        case .mainDisplayMirror: return "Mirror MacBook Screen"
        }
    }
}

// MARK: - Virtual display size

nonisolated extension CoreWirelessDisplaySettings {
    /// Logical point width exposed to macOS WindowServer. Never below 640.
    var logicalWidth: Int {
        max(640, logicalSize(of: preset.width))
    }

    /// Logical point height exposed to macOS WindowServer. Never below 480.
    var logicalHeight: Int {
        max(480, logicalSize(of: preset.height))
    }

    /// Backing framebuffer width the virtual display is registered with: twice the logical width for the
    /// HiDPI scales, which macOS always renders at 2×.
    var backingPixelWidth: Int {
        scale.usesHiDPI ? logicalWidth * 2 : logicalWidth
    }

    /// Backing framebuffer height the virtual display is registered with.
    var backingPixelHeight: Int {
        scale.usesHiDPI ? logicalHeight * 2 : logicalHeight
    }

    /// Only the compact scale changes the desktop size, by fitting more points into the preset's pixels.
    private func logicalSize(of pixels: Int) -> Int {
        scale == .compact ? Int((Double(pixels) / scale.multiplier).rounded()) : pixels
    }
}

// MARK: - Touch / Input Event Payload

nonisolated struct TouchEventPayload: Codable, Sendable, Equatable {
    let type: String // "down", "move", "up", "click", "rightClick", "doubleClick", "scroll"
    let x: Double    // Normalized 0.0 ... 1.0
    let y: Double    // Normalized 0.0 ... 1.0
    let deltaX: Double?
    let deltaY: Double?

    /// The largest scroll step, in pixels, one request can ask for.
    static let maxScrollDelta: Double = 10_000

    /// The payload as it may be injected, or nil when any number in it is not finite. The position is
    /// held to the canvas and the scroll deltas to `maxScrollDelta`. Everything a viewer sends goes
    /// through here: the numbers come straight off the network.
    func sanitized() -> TouchEventPayload? {
        guard x.isFinite, y.isFinite, deltaX?.isFinite ?? true, deltaY?.isFinite ?? true else { return nil }
        return TouchEventPayload(
            type: type,
            x: min(1, max(0, x)),
            y: min(1, max(0, y)),
            deltaX: deltaX.map(Self.clampedDelta),
            deltaY: deltaY.map(Self.clampedDelta)
        )
    }

    /// A scroll delta as the whole number of pixels a scroll event takes. Never traps: a value that
    /// is not finite scrolls nothing, and anything else is held to `maxScrollDelta` first.
    static func scrollPixels(_ delta: Double?) -> Int32 {
        guard let delta, delta.isFinite else { return 0 }
        return Int32(exactly: clampedDelta(delta).rounded()) ?? 0
    }

    private static func clampedDelta(_ delta: Double) -> Double {
        min(maxScrollDelta, max(-maxScrollDelta, delta))
    }

    /// Reads a touch request: the query form the viewer page sends (`t`, `x`, `y`, `dx`, `dy`), or
    /// else a JSON body. Nil when it is incomplete or carries a number that is not finite.
    static func parse(_ request: ParsedHTTPRequest) -> TouchEventPayload? {
        if let type = request.queryItems["t"],
           let x = Double(request.queryItems["x"] ?? ""),
           let y = Double(request.queryItems["y"] ?? "") {
            var deltas: [Double?] = []
            for key in ["dx", "dy"] {
                guard let raw = request.queryItems[key] else {
                    deltas.append(nil)
                    continue
                }
                // A delta that is there but isn't a number is a bad request, not a missing delta.
                guard let value = Double(raw) else { return nil }
                deltas.append(value)
            }
            return TouchEventPayload(type: type, x: x, y: y, deltaX: deltas[0], deltaY: deltas[1]).sanitized()
        }
        guard !request.body.isEmpty,
              let payload = try? JSONDecoder().decode(TouchEventPayload.self, from: request.body) else {
            return nil
        }
        return payload.sanitized()
    }
}

// MARK: - Diagnostic Log Entry

nonisolated struct DiagnosticEntry: Identifiable, Sendable {
    let id = UUID()
    let timestamp: Date
    let level: Level
    let message: String

    enum Level: String, Sendable {
        case info = "INFO"
        case success = "OK"
        case warning = "WARN"
        case error = "ERR"
    }
}
