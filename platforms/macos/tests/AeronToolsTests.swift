import AppKit
import Carbon.HIToolbox
import Foundation
import Testing
@testable import AeronTools

// MARK: - Display Modes

@Suite("Display mode deduplication and sorting")
struct DisplayModeTests {
    @Test("HiDPI and non-HiDPI modes deduplicate per group and sort largest first")
    func deduplicateAndSort() {
        let candidates = [
            DisplayModeOption(id: 1, width: 1920, height: 1080, pixelWidth: 1920, pixelHeight: 1080, refreshRate: 60),
            DisplayModeOption(id: 2, width: 1920, height: 1080, pixelWidth: 3840, pixelHeight: 2160, refreshRate: 60),
            DisplayModeOption(id: 3, width: 2560, height: 1440, pixelWidth: 5120, pixelHeight: 2880, refreshRate: 60),
            DisplayModeOption(id: 4, width: 2560, height: 1440, pixelWidth: 5120, pixelHeight: 2880, refreshRate: 120)
        ]

        let options = DisplayModeOption.menuOptions(from: candidates, keeping: 1)
        #expect(options.map(\.id) == [4, 3, 2, 1])
        #expect(options.first?.title == "2560 × 1440 (HiDPI) · 120 Hz")
    }
}

// MARK: - Audio Matching

@Suite("Monitor audio device name matching")
struct AudioDeviceMatchingTests {
    @Test("Prefers exact match and DisplayPort/HDMI transport over non-display devices")
    func nameMatching() {
        let candidates = [
            DisplayHardwareManager.AudioDeviceCandidate(id: 10, name: "DELL U2723QE", isDisplayTransport: false),
            DisplayHardwareManager.AudioDeviceCandidate(id: 11, name: "DELL U2723QE", isDisplayTransport: true),
            DisplayHardwareManager.AudioDeviceCandidate(id: 12, name: "MacBook Pro Speakers", isDisplayTransport: false)
        ]
        #expect(DisplayHardwareManager.bestAudioMatch(for: "DELL U2723QE", among: candidates) == 11)
        #expect(DisplayHardwareManager.bestAudioMatch(for: "LG UltraFine", among: candidates) == nil)
    }
}

// MARK: - Keyboard Shortcuts

@Suite("Global shortcut formatting and validation")
struct KeyboardShortcutTests {
    @Test("Modifier symbols format in standard macOS order ⌃⌥⇧⌘")
    func modifierOrder() {
        let all = UInt32(cmdKey | shiftKey | optionKey | controlKey)
        let shortcut = KeyboardShortcut(keyCode: UInt32(kVK_ANSI_D), carbonModifiers: all, keyLabel: "D")
        #expect(shortcut.displayString == "⌃⌥⇧⌘D")
        let shiftCommandD = KeyboardShortcut(
            keyCode: UInt32(kVK_ANSI_D), carbonModifiers: UInt32(cmdKey | shiftKey), keyLabel: "D"
        )
        #expect(shiftCommandD.displayString == "⇧⌘D")
    }

    @Test("Shift alone is not a valid global shortcut modifier")
    func modifierValidation() {
        #expect(!KeyboardShortcut.isValidGlobal(modifiers: 0))
        #expect(!KeyboardShortcut.isValidGlobal(modifiers: UInt32(shiftKey)))
        #expect(KeyboardShortcut.isValidGlobal(modifiers: UInt32(cmdKey)))
        #expect(KeyboardShortcut.isValidGlobal(modifiers: UInt32(optionKey | shiftKey)))
    }
}

// MARK: - Telemetry & Persistence

@Suite("Menu bar stats and per-monitor settings")
struct TelemetryAndStoreTests {
    @Test("Menu bar stat text formats available readings and omits missing ones")
    func menuBarStatText() {
        #expect(MenuBarStat.text(watts: 14.6, cpuCelsius: 52.3, showWatts: true, showTemperature: true) == "14.6 W · 52°")
        #expect(MenuBarStat.text(watts: 14.6, cpuCelsius: nil, showWatts: true, showTemperature: true) == "14.6 W")
        #expect(MenuBarStat.text(watts: nil, cpuCelsius: 52.3, showWatts: false, showTemperature: true) == "52°")
        #expect(MenuBarStat.text(watts: 14.6, cpuCelsius: 52.3, showWatts: false, showTemperature: false).isEmpty)
    }

    @Test("Fan speed fraction clamps neatly between 0 and 1 across normal and edge bounds")
    func fanFraction() {
        let half = FanReading(id: 0, rpm: 2000, maxRPM: 4000, isManual: false)
        #expect(half.fraction == 0.5)

        let stopped = FanReading(id: 0, rpm: 0, maxRPM: 4000, isManual: false)
        #expect(stopped.fraction == 0)

        let degenerate = FanReading(id: 0, rpm: 2000, maxRPM: 0, isManual: false)
        #expect(degenerate.fraction == 0)
    }

    @Test("MonitorSettings encodes and decodes cleanly")
    @MainActor
    func monitorSettingsCodableRoundTrip() throws {
        let original = MonitorSettings(
            brightness: 0.42,
            volume: 0.8,
            isMuted: true,
            inputSources: [0x0F, 0x11]
        )
        let data = try JSONEncoder().encode(original)
        let decoded = try JSONDecoder().decode(MonitorSettings.self, from: data)
        #expect(decoded == original)
    }
}

// MARK: - Wireless Display & Networking

@Suite("Wireless display models, RFC1918 classification, and HTTP parsing")
struct WirelessDisplayTests {
    @Test("RFC1918 private IPv4 ranges are distinguished from non-RFC1918 Tesla benchmark IP")
    func rfc1918Classification() {
        #expect(NetworkEnvironmentService.isRFC1918PrivateIP("192.168.1.42"))
        #expect(NetworkEnvironmentService.isRFC1918PrivateIP("10.0.0.1"))
        #expect(NetworkEnvironmentService.isRFC1918PrivateIP("172.16.0.5"))
        #expect(NetworkEnvironmentService.isRFC1918PrivateIP("172.31.255.1"))
        #expect(!NetworkEnvironmentService.isRFC1918PrivateIP("172.32.0.1"))
        #expect(!NetworkEnvironmentService.isRFC1918PrivateIP("198.18.0.1"))
    }

    @Test("WirelessDisplayConfig calculates logical and HiDPI backing pixel dimensions and round-trips JSON")
    func wirelessConfigDimensionsAndCodable() throws {
        var config = WirelessDisplayConfig(
            sourceType: .virtualExtended,
            preset: .teslaModel3Y,
            scale: .retina,
            fps: 30,
            jpegQuality: 0.72,
            allowTouch: true
        )
        #expect(config.logicalWidth == 1920)
        #expect(config.logicalHeight == 1200)
        #expect(config.backingPixelWidth == 3840)
        #expect(config.backingPixelHeight == 2400)

        // HiDPI is always registered at 2×, whatever the scale's own multiplier.
        config.scale = .crisp
        #expect(config.logicalWidth == 1920)
        #expect(config.backingPixelWidth == 3840)
        #expect(config.backingPixelHeight == 2400)

        config.scale = .compact
        #expect(config.logicalWidth == 2560)
        #expect(config.logicalHeight == 1600)
        #expect(config.backingPixelWidth == 2560)
        #expect(config.backingPixelHeight == 1600)

        let data = try JSONEncoder().encode(config)
        let decoded = try JSONDecoder().decode(WirelessDisplayConfig.self, from: data)
        #expect(decoded == config)
    }

    @Test("HTTPRequestParser waits for full Content-Length body across fragmented TCP chunks")
    func httpRequestFragmentedBodyParsing() throws {
        let jsonBody = #"{"type":"click","x":0.5,"y":0.25,"deltaX":0,"deltaY":0}"#
        let headerPart = "POST /api/touch HTTP/1.1\r\nHost: 198.18.0.1:8080\r\nContent-Length: \(jsonBody.utf8.count)\r\n\r\n"
        var buffer = Data(headerPart.utf8)

        // Incomplete body should return nil without discarding buffered header
        buffer.append(Data(jsonBody.prefix(10).utf8))
        #expect(HTTPRequestParser.parse(from: buffer) == nil)
        #expect(!buffer.isEmpty)

        // Appending remaining bytes completes the request
        buffer.append(Data(jsonBody.dropFirst(10).utf8))
        let parsed = HTTPRequestParser.parse(from: buffer)
        #expect(parsed != nil)
        #expect(parsed?.totalConsumedBytes == buffer.count)
        #expect(parsed?.method == "POST")
        #expect(parsed?.path == "/api/touch")

        let payload = try JSONDecoder().decode(TouchEventPayload.self, from: parsed!.body)
        #expect(payload.type == "click")
        #expect(payload.x == 0.5)
        #expect(payload.y == 0.25)
    }

    @Test("HTTPRequestParser extracts query parameters for frame polling and fast-path touch events")
    func httpRequestQueryParsing() {
        let raw = "GET /frame.jpg?last=148&wait=1 HTTP/1.1\r\nHost: localhost\r\n\r\n"
        let buffer = Data(raw.utf8)
        let parsed = HTTPRequestParser.parse(from: buffer)
        #expect(parsed?.method == "GET")
        #expect(parsed?.path == "/frame.jpg")
        #expect(parsed?.queryItems["last"] == "148")
        #expect(parsed?.queryItems["wait"] == "1")

        let touchRaw = "POST /api/touch?t=move&x=0.3750&y=0.8125 HTTP/1.1\r\nHost: localhost\r\n\r\n"
        let touchParsed = HTTPRequestParser.parse(from: Data(touchRaw.utf8))
        #expect(touchParsed?.method == "POST")
        #expect(touchParsed?.path == "/api/touch")
        #expect(touchParsed?.queryItems["t"] == "move")
        #expect(touchParsed?.queryItems["x"] == "0.3750")
        #expect(touchParsed?.queryItems["y"] == "0.8125")
    }
}

// MARK: - Last Window Quit

@Suite("Quit app when last window closes eligibility and window filtering")
struct LastWindowQuitTests {
    @Test("Only active regular apps outside Finder and Aeron Tools are tracked")
    func applicationEligibility() {
        #expect(LastWindowQuitController.shouldTrackApplication(
            bundleIdentifier: "com.apple.Safari",
            activationPolicy: .regular,
            isTerminated: false,
            isCurrentProcess: false
        ))
        #expect(!LastWindowQuitController.shouldTrackApplication(
            bundleIdentifier: "com.apple.finder",
            activationPolicy: .regular,
            isTerminated: false,
            isCurrentProcess: false
        ))
        #expect(!LastWindowQuitController.shouldTrackApplication(
            bundleIdentifier: "com.example.menubar",
            activationPolicy: .accessory,
            isTerminated: false,
            isCurrentProcess: false
        ))
        #expect(!LastWindowQuitController.shouldTrackApplication(
            bundleIdentifier: "com.apple.Safari",
            activationPolicy: .regular,
            isTerminated: true,
            isCurrentProcess: false
        ))
        #expect(!LastWindowQuitController.shouldTrackApplication(
            bundleIdentifier: "com.aeron.AeronTools",
            activationPolicy: .regular,
            isTerminated: false,
            isCurrentProcess: true
        ))
    }

    @Test("Standard and dialog windows qualify while sheets, popovers and non-windows do not")
    func windowQualification() {
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXStandardWindow"))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXDialog"))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXSystemDialog"))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXFloatingWindow"))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXSheet", subrole: "AXStandardWindow"))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: nil))
    }
}

// MARK: - macOS Game Mode

@Suite("Game Mode status text")
struct GameModeStatusTests {
    @Test("Describes the state and policy; parsing is tested in the engine")
    func displayText() {
        #expect(GameModeStatus(isActive: false, policy: .automatic).displayText == "Off · Automatic")
        #expect(GameModeStatus(isActive: true, policy: .forcedOn).displayText == "On · Forced On")
        #expect(GameModeStatus(isActive: true, policy: .forcedOn).isForcedOn)
        #expect(!GameModeStatus(isActive: false, policy: .forcedOff).isForcedOn)
    }
}

// MARK: - Accessory button actions

@Suite("Accessory button actions")
struct AccessoryButtonActionTests {
    @Test("Each action is listed once and comes back from the token the engine sends for it")
    func hostTokens() {
        let actions = CoreButtonAction.allCases
        #expect(Set(actions).count == actions.count)
        #expect(Set(actions.map(\.hostToken)).count == actions.count)
        #expect(Set(actions.map(\.title)).count == actions.count)
        for action in actions {
            #expect(CoreButtonAction(hostToken: action.hostToken) == action)
        }
    }

    @Test("Tokens are the names the engine has always sent")
    func hostTokenNames() {
        #expect(CoreButtonAction(hostToken: "missionControl") == .missionControl)
        #expect(CoreButtonAction(hostToken: "toggleMacBookScreen") == .toggleBuiltinScreen)
        #expect(CoreButtonAction(hostToken: "toggleBuiltinScreen") == nil)
        #expect(CoreButtonAction(hostToken: "brightnessUp") == nil)
    }

    @Test("Only an MX Master offers the wheel-mode toggle")
    func generalActions() {
        #expect(!CoreButtonAction.general.contains(.toggleWheelMode))
        #expect(CoreButtonAction.general.count == CoreButtonAction.allCases.count - 1)
    }
}


