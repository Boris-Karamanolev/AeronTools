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
        #expect(CoreMenuBarStat.text(watts: 14.6, cpuCelsius: 52.3, showWatts: true, showTemperature: true) == "14.6 W · 52°")
        #expect(CoreMenuBarStat.text(watts: 14.6, cpuCelsius: nil, showWatts: true, showTemperature: true) == "14.6 W")
        #expect(CoreMenuBarStat.text(watts: nil, cpuCelsius: 52.3, showWatts: false, showTemperature: true) == "52°")
        #expect(CoreMenuBarStat.text(watts: 14.6, cpuCelsius: 52.3, showWatts: false, showTemperature: false).isEmpty)
    }

    @Test("Fan speed fraction clamps neatly between 0 and 1 across normal and edge bounds")
    func fanFraction() {
        func fan(rpm: UInt32, maxRpm: UInt32?) -> CoreFanReading {
            CoreFanReading(index: 0, name: "Fan", rpm: rpm, maxRpm: maxRpm, isManual: false)
        }
        #expect(fan(rpm: 2000, maxRpm: 4000).fraction == 0.5)
        #expect(fan(rpm: 0, maxRpm: 4000).fraction == 0)
        #expect(fan(rpm: 5000, maxRpm: 4000).fraction == 1)
        #expect(fan(rpm: 2000, maxRpm: 0).fraction == 0)
        #expect(fan(rpm: 2000, maxRpm: nil).fraction == 0)
    }

    @Test("A Mac without a battery reads as 0%")
    func batteryPercent() {
        var wattage = CoreWattageSnapshot(
            supported: true, isPluggedIn: true, isCharging: false, batteryLevel: 83, systemLoadWatts: nil,
            inputWatts: nil, adapterWatts: nil, batteryWatts: nil, voltage: nil, amperage: nil,
            batteryHealthPercent: nil, cycleCount: nil, designCycleCount: nil
        )
        #expect(wattage.batteryPercent == 83)
        wattage.batteryLevel = nil
        #expect(wattage.batteryPercent == 0)
    }

    @Test("A monitor's input codes are stored as bytes and read back as a list")
    func monitorInputCodes() {
        var settings = CoreMonitorSettings.empty
        #expect(settings.inputCodes == nil)
        settings.inputCodes = [0x0F, 0x11]
        #expect(settings.inputSources == Data([0x0F, 0x11]))
        #expect(settings.inputCodes == [0x0F, 0x11])
        // A monitor that lists no inputs is remembered as such, so it isn't asked again.
        settings.inputCodes = []
        #expect(settings.inputCodes == [])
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

    @Test("Wireless Display settings give the logical and HiDPI backing pixel dimensions")
    func wirelessDisplayDimensions() {
        var config = SharedCoreEngine.defaultPreferences.wirelessDisplay
        config.preset = .teslaModel3Y
        config.scale = .retina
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
    }

    @Test("Every Wireless Display choice is listed once, with its own picker title")
    func wirelessChoicesAreListedOnce() {
        func isDistinct<Choice: Hashable>(_ choices: [Choice], _ titles: [String]) -> Bool {
            Set(choices).count == choices.count && Set(titles).count == choices.count
        }
        #expect(isDistinct(CoreWirelessConnectionMode.allCases, CoreWirelessConnectionMode.allCases.map(\.title)))
        #expect(isDistinct(CoreWirelessDisplaySource.allCases, CoreWirelessDisplaySource.allCases.map(\.title)))
        #expect(isDistinct(CoreWirelessDisplayPreset.allCases, CoreWirelessDisplayPreset.allCases.map(\.title)))
        #expect(isDistinct(CoreWirelessDisplayScale.allCases, CoreWirelessDisplayScale.allCases.map(\.title)))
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

    @Test("Standard, dialog, system-dialog, sheet and modal windows keep an app open while floating windows do not")
    func windowQualification() {
        #expect(LastWindowQuitController.isPrimaryWindow(role: "AXWindow", subrole: "AXStandardWindow"))
        #expect(!LastWindowQuitController.isPrimaryWindow(role: "AXWindow", subrole: "AXDialog"))
        #expect(!LastWindowQuitController.isPrimaryWindow(role: "AXWindow", subrole: "AXSystemDialog"))

        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXStandardWindow"))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXDialog"))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXSystemDialog"))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXSheet"))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXSheet", subrole: nil))
        #expect(LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXUnknown", isModal: true))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: "AXFloatingWindow"))
        #expect(!LastWindowQuitController.isQualifyingWindow(role: "AXWindow", subrole: nil))
    }

    @Test("A window on screen, modal panel, or window in an unshown Space keeps the app open; closed, small or floating windows don't")
    func windowInAnySpace() {
        func window(_ id: Int, pid: Int = 42, layer: Int = 0, width: Double = 1440, height: Double = 900,
                    alpha: Double = 1, onScreen: Bool = false) -> [String: Any] {
            [kCGWindowNumber as String: id, kCGWindowOwnerPID as String: pid, kCGWindowLayer as String: layer,
             kCGWindowAlpha as String: alpha, kCGWindowIsOnscreen as String: onScreen,
             kCGWindowBounds as String: ["Width": width, "Height": height]]
        }
        let shown: Set<Int> = [1]
        // As listed on a Mac with Safari full screen while the user is on the desktop (Space 1): the full-screen
        // window and its toolbar strip are in Space 513; closed windows Safari keeps are in none.
        let spaces: (Int) -> [Int] = { [6160: [513], 6161: [513], 227: [1], 7: [1], 8: [1], 9: [1]][$0] ?? [] }
        let fullScreen = [window(6168, width: 500, height: 500), window(6156, height: 30), window(6160),
                          window(6161, height: 52)]
        #expect(LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: fullScreen, currentSpaces: shown, spaces: spaces))

        // Only the closed windows and the toolbar strip left: the app may quit.
        let closed = [window(6168, width: 500, height: 500), window(6156, height: 30), window(6161, height: 52)]
        #expect(!LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: closed, currentSpaces: shown, spaces: spaces))

        // As measured: an app keeps its closed window, which stays in the shown Space but goes off screen.
        #expect(!LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: [window(227, width: 500, height: 400)], currentSpaces: shown, spaces: spaces))
        #expect(LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: [window(227, width: 500, height: 400, onScreen: true)], currentSpaces: shown,
            spaces: spaces))

        // An on-screen modal panel (kCGModalPanelWindowLevel = 8) keeps the app open; an off-screen one does not.
        #expect(LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: [window(300, layer: 8, width: 600, height: 400, onScreen: true)],
            currentSpaces: shown, spaces: spaces))
        #expect(!LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: [window(300, layer: 8, width: 600, height: 400, onScreen: false)],
            currentSpaces: shown, spaces: spaces))

        // Another app's window, a floating panel, or an invisible one doesn't keep this app open.
        let others = [window(7, pid: 99, onScreen: true), window(8, layer: 3, onScreen: true),
                      window(9, alpha: 0, onScreen: true)]
        #expect(!LastWindowQuitController.hasWindowInAnySpace(
            pid: 42, windows: others, currentSpaces: shown, spaces: spaces))
    }

    @Test("Out-of-process Open/Save panels and open menus protect apps like Xcode and Zed")
    func windowServerOpenSaveAndMenuDetection() {
        func window(
            _ id: Int,
            pid: Int,
            ownerName: String = "",
            layer: Int = 0,
            width: Double = 800,
            height: Double = 500,
            onScreen: Bool = true
        ) -> [String: Any] {
            [
                kCGWindowNumber as String: id,
                kCGWindowOwnerPID as String: pid,
                kCGWindowOwnerName as String: ownerName,
                kCGWindowLayer as String: layer,
                kCGWindowAlpha as String: 1.0,
                kCGWindowIsOnscreen as String: onScreen,
                kCGWindowBounds as String: ["Width": width, "Height": height]
            ]
        }

        let xcodePanel = [window(10, pid: 500, ownerName: "Open and Save Panel Service (Xcode)", layer: 8)]
        #expect(LastWindowQuitController.windowServerPresence(
            pid: 42,
            appName: "Xcode",
            isActive: false,
            windows: xcodePanel,
            currentSpaces: [1],
            spaces: { _ in [1] },
            isOpenSavePanelPID: { _ in false }
        ) == .openSavePanel)

        // A panel explicitly belonging to another app must not block Safari (even when Safari is active).
        #expect(LastWindowQuitController.windowServerPresence(
            pid: 77,
            appName: "Safari",
            isActive: true,
            windows: xcodePanel,
            currentSpaces: [1],
            spaces: { _ in [1] },
            isOpenSavePanelPID: { _ in false }
        ) == .none)

        // Fallback via PID path match protects localized systems where ownerName doesn't match English text.
        let localizedPanel = [window(11, pid: 501, ownerName: "Dienst für Öffnen/Sichern", layer: 0)]
        #expect(LastWindowQuitController.windowServerPresence(
            pid: 42,
            appName: "Zed",
            isActive: true,
            windows: localizedPanel,
            currentSpaces: [1],
            spaces: { _ in [1] },
            isOpenSavePanelPID: { $0 == 501 }
        ) == .openSavePanel)

        // Active app with an open menu bar menu must not quit; inactive app is unaffected.
        let menuWindow = [window(12, pid: 42, ownerName: "Zed", layer: Int(CGWindowLevelForKey(.popUpMenuWindow)), width: 220, height: 300)]
        #expect(LastWindowQuitController.windowServerPresence(
            pid: 42,
            appName: "Zed",
            isActive: true,
            windows: menuWindow,
            currentSpaces: [1],
            spaces: { _ in [1] },
            isOpenSavePanelPID: { _ in false }
        ) == .openMenu)
        #expect(LastWindowQuitController.windowServerPresence(
            pid: 42,
            appName: "Zed",
            isActive: false,
            windows: menuWindow,
            currentSpaces: [1],
            spaces: { _ in [1] },
            isOpenSavePanelPID: { _ in false }
        ) == .none)
    }

    @Test("Termination check waits out transitions, aborts on Open/Save panels and Space windows, and still quits reliably")
    func terminationCheckStateMachine() {
        // 1. Xcode Welcome -> Open Existing Project: Open Panel appears at 600ms -> aborts before active quiet window.
        var openPanelState = LastWindowQuitController.TerminationCheckState()
        #expect(openPanelState.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(openPanelState.evaluate(axWindowCount: 0, windowServer: .openSavePanel, isActive: true) == .abort)

        // 2. Active app closing Welcome and opening a project window at 900ms -> aborts cleanly.
        var transitionState = LastWindowQuitController.TerminationCheckState()
        #expect(transitionState.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(transitionState.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(transitionState.evaluate(axWindowCount: 1, windowServer: .none, isActive: true) == .abort)

        // 3. Normal close of active app with a fade-out animation -> waits for fade + full quiet period, then quits.
        var activeClose = LastWindowQuitController.TerminationCheckState()
        #expect(activeClose.evaluate(axWindowCount: 0, windowServer: .windowOnCurrentScreen, isActive: true) == .continueWaiting)
        #expect(activeClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(activeClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(activeClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .continueWaiting)
        #expect(activeClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: true) == .terminate)

        // 4. Background app closed -> terminates after the shorter inactive quiet period (600ms).
        var inactiveClose = LastWindowQuitController.TerminationCheckState()
        #expect(inactiveClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: false) == .continueWaiting)
        #expect(inactiveClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: false) == .terminate)

        // 5. Slow-closing app busy with AX timeouts for 1.8s, then cleanly closed -> still terminates!
        var slowClose = LastWindowQuitController.TerminationCheckState()
        for _ in 0..<6 {
            #expect(slowClose.evaluate(axWindowCount: nil, windowServer: .none, isActive: false) == .continueWaiting)
        }
        #expect(slowClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: false) == .continueWaiting)
        #expect(slowClose.evaluate(axWindowCount: 0, windowServer: .none, isActive: false) == .terminate)

        // 6. Window in another Space aborts immediately without retrying.
        var otherSpace = LastWindowQuitController.TerminationCheckState()
        #expect(otherSpace.evaluate(axWindowCount: 0, windowServer: .windowInOtherSpace, isActive: true) == .abort)

        // 7. Persistent non-AX window staying on screen aborts once maxFadeWaitMs elapses.
        var persistentNonAX = LastWindowQuitController.TerminationCheckState()
        for _ in 0..<4 {
            #expect(persistentNonAX.evaluate(axWindowCount: 0, windowServer: .windowOnCurrentScreen, isActive: false) == .continueWaiting)
        }
        #expect(persistentNonAX.evaluate(axWindowCount: 0, windowServer: .windowOnCurrentScreen, isActive: false) == .abort)
    }
}

// MARK: - macOS Game Mode

@Suite("Game Mode status text")
struct GameModeStatusTests {
    @Test("Describes the state and policy; parsing is tested in the engine")
    func displayText() {
        func state(isActive: Bool, _ policy: CoreGameModePolicy) -> CoreGameModeState {
            CoreGameModeState(supported: true, isActive: isActive, policy: policy, backendName: "test")
        }
        #expect(state(isActive: false, .automatic).displayText == "Off · Automatic")
        #expect(state(isActive: true, .forcedOn).displayText == "On · Forced On")
        #expect(state(isActive: false, .forcedOff).displayText == "Off · Forced Off")
        #expect(state(isActive: true, .forcedOn).isForcedOn)
        #expect(!state(isActive: false, .forcedOff).isForcedOn)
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
