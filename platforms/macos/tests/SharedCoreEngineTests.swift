import Carbon.HIToolbox
import Foundation
import Testing
@testable import AeronTools

@Suite("Shared Rust Core Engine (UniFFI)")
struct SharedCoreEngineTests {
    @Test("UniFFI bridge returns the Rust engine version, matching the app's version")
    func engineVersionMatchesCargoPackage() {
        let version = SharedCoreEngine.version
        #expect(!version.isEmpty)
        // The host app's MARKETING_VERSION and the Cargo workspace version are bumped together for a release.
        let appVersion = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        #expect(version == appVersion)
    }

    @Test("UniFFI bridge returns default cross-platform preferences")
    func defaultPreferencesRoundTrip() {
        let prefs = SharedCoreEngine.defaultPreferences
        #expect(prefs.daemonPort == 47620)
        #expect(prefs.showAccessoriesCard)
        #expect(prefs.showWattageMeter)
        #expect(prefs.showThermals)
        #expect(!prefs.hotkeys.isEmpty)
    }
}

@Suite("Settings moved from UserDefaults into the engine preferences")
struct PreferencesMigrationTests {
    private func makeDefaults() -> (UserDefaults, String) {
        let name = "AeronToolsTests.migration.\(UUID().uuidString)"
        return (UserDefaults(suiteName: name)!, name)
    }

    /// Empties the scratch domain and deletes its file. `removePersistentDomain` alone leaves an empty plist in
    /// ~/Library/Preferences, one per test run.
    private func discard(_ defaults: UserDefaults, _ name: String) {
        defaults.removePersistentDomain(forName: name)
        let file = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Preferences/\(name).plist")
        try? FileManager.default.removeItem(at: file)
    }

    @Test("Settings a user changed carry over")
    func changedSettingsCarryOver() throws {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        defaults.set(true, forKey: "autoTurnOffBuiltin")
        defaults.set(false, forKey: "showMXMasterCard")
        defaults.set("wattsAndTemperature", forKey: "menuBarStat")
        defaults.set("schedule", forKey: "brightnessAutomation")
        defaults.set(22 * 60 + 15, forKey: "scheduleNightStart")
        defaults.set(Float(0.55), forKey: "scheduleDayBrightness")
        defaults.set(true, forKey: "caffeinateWhileOnPower")
        defaults.set(false, forKey: "caffeinateWhileStreaming")
        defaults.set(25, forKey: "accessoryLowBatteryThreshold")
        // As older builds wrote it: input codes as a list of numbers, unset levels left out.
        let monitors = #"{"1552-41001-0":{"brightness":0.4,"volume":0.6,"isMuted":true,"inputSources":[15]},"1552-41002-0":{"isMuted":false}}"#
        defaults.set(Data(monitors.utf8), forKey: "monitorSettingsV1")

        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)

        #expect(prefs.autoTurnOffBuiltin)
        #expect(!prefs.showAccessoriesCard)
        #expect(prefs.menuBarStat == .wattsAndTemperature)
        #expect(prefs.brightnessAutomation == .schedule)
        #expect(prefs.scheduleNightStart == 22 * 60 + 15)
        #expect(prefs.scheduleDayBrightness == 0.55)
        #expect(prefs.caffeineOnPowerAdapter)
        #expect(!prefs.caffeineWhileStreaming)
        #expect(prefs.lowBatteryThreshold == 25)
        #expect(prefs.monitorSettings["1552-41001-0"]
            == CoreMonitorSettings(brightness: 0.4, volume: 0.6, isMuted: true, inputSources: Data([0x0F])))
        #expect(prefs.monitorSettings["1552-41002-0"] == .empty)
    }

    @Test("Settings never changed keep the Mac app's old defaults")
    func untouchedSettingsKeepMacDefaults() {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)

        // The engine's own default turns the MacBook screen off; the Mac app's never did.
        #expect(!prefs.autoTurnOffBuiltin)
        #expect(prefs.showMenuBarIcon)
        #expect(!prefs.showDockIcon)
        #expect(prefs.switchAudioToMonitor)
        #expect(prefs.menuBarStat == .none)
        #expect(prefs.brightnessAutomation == .off)
        #expect(prefs.scheduleNightStart == 21 * 60)
        #expect(prefs.scheduleDayStart == 7 * 60)
        #expect(!prefs.caffeineWithExternalDisplay)
        #expect(!prefs.caffeineOnPowerAdapter)
        #expect(prefs.caffeineWhileStreaming)
        #expect(prefs.lowBatteryAlertEnabled)
        #expect(prefs.lowBatteryThreshold == 15)
    }

    @Test("Battery alert settings from the MX Master card's old options carry over")
    func legacyBatteryAlertOptions() throws {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        let options = ["lowBatteryAlertEnabled": false]
        defaults.set(try JSONEncoder().encode(options), forKey: "mxMasterCardOptions")
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)
        #expect(!prefs.lowBatteryAlertEnabled)
    }

    @Test("Global shortcuts carry over, including a cleared list")
    func shortcutsCarryOver() throws {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        let caffeine = KeyboardShortcut(keyCode: 8, carbonModifiers: UInt32(cmdKey | optionKey), keyLabel: "C")
        let saved = ["toggleCaffeine": caffeine, "someFutureAction": caffeine]
        defaults.set(try JSONEncoder().encode(saved), forKey: "hotKeys")
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)
        #expect(HotKeyManager.shortcuts(from: prefs.macHotkeys) == [.toggleCaffeine: caffeine])

        defaults.set(try JSONEncoder().encode([String: KeyboardShortcut]()), forKey: "hotKeys")
        var cleared = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &cleared)
        #expect(cleared.macHotkeys.isEmpty)
    }

    @Test("With no saved shortcuts, ⇧⌘D still turns the MacBook screen on")
    func defaultRestoreShortcut() {
        let shortcuts = HotKeyManager.shortcuts(from: SharedCoreEngine.defaultPreferences.macHotkeys)
        let shiftCommandD = KeyboardShortcut(
            keyCode: UInt32(kVK_ANSI_D), carbonModifiers: UInt32(cmdKey | shiftKey), keyLabel: "D"
        )
        #expect(shortcuts == [.restoreBuiltinScreen: shiftCommandD])
    }

    @Test("Wireless Display settings carry over")
    func wirelessDisplayCarriesOver() throws {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        defaults.set("Hotspot · Share Internet", forKey: "wirelessDisplay.connectionMode")
        defaults.set(9090, forKey: "wirelessDisplay.serverPort")
        defaults.set(false, forKey: "wirelessDisplay.captiveBypass")
        defaults.set(Self.wirelessConfig(source: "Mirror MacBook Screen", preset: "iPad Pro 13\" (2064×1548)",
                                         scale: "2.0× (Retina HiDPI)"), forKey: "wirelessDisplay.config")

        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)

        let wireless = prefs.wirelessDisplay
        #expect(wireless.connectionMode == .hotspotSharedInternet)
        #expect(wireless.serverPort == 9090)
        #expect(!wireless.captivePortalBypass)
        #expect(wireless.source == .mainDisplayMirror)
        #expect(wireless.preset == .ipadPro13)
        #expect(wireless.scale == .retina)
        #expect(wireless.fps == 60)
        #expect(wireless.jpegQuality == 0.5)
        #expect(!wireless.allowTouch)
    }

    @Test("Wireless Display defaults match what older builds used")
    func wirelessDisplayDefaults() {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)

        let wireless = prefs.wirelessDisplay
        #expect(wireless.connectionMode == .sameNetwork)
        #expect(wireless.serverPort == 8080)
        #expect(wireless.captivePortalBypass)
        #expect(wireless.source == .virtualExtended)
        #expect(wireless.preset == .teslaModel3Y)
        #expect(wireless.scale == .standard)
        #expect(wireless.fps == 30)
        #expect(wireless.jpegQuality == 0.72)
        #expect(wireless.allowTouch)
    }

    /// `wirelessDisplay.config` as older builds encoded it, with the choices under the names they saved.
    private static func wirelessConfig(source: String, preset: String, scale: String) -> Data {
        let config: [String: Any] = [
            "sourceType": source, "preset": preset, "scale": scale, "fps": 60, "jpegQuality": 0.5, "allowTouch": false,
        ]
        // Never fails for strings, numbers and booleans.
        return (try? JSONSerialization.data(withJSONObject: config)) ?? Data()
    }

    private func migrated(_ value: Any, forKey key: String) -> CoreAppPreferences {
        let (defaults, name) = makeDefaults()
        defer { discard(defaults, name) }
        defaults.set(value, forKey: key)
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)
        return prefs
    }

    @Test("Every name older builds saved for a choice still maps to that choice")
    func savedNamesStillMap() {
        let stats: [String: CoreMenuBarStat] = [
            "none": .none, "watts": .watts, "cpuTemperature": .cpuTemperature, "wattsAndTemperature": .wattsAndTemperature,
        ]
        #expect(stats.count == CoreMenuBarStat.allCases.count)
        for (saved, stat) in stats {
            #expect(migrated(saved, forKey: "menuBarStat").menuBarStat == stat)
        }

        let automations: [String: CoreBrightnessAutomation] = ["off": .off, "matchMacBook": .matchMacBook, "schedule": .schedule]
        #expect(automations.count == CoreBrightnessAutomation.allCases.count)
        for (saved, automation) in automations {
            #expect(migrated(saved, forKey: "brightnessAutomation").brightnessAutomation == automation)
        }

        let modes: [String: CoreWirelessConnectionMode] = [
            "Same Network (Wi-Fi / LAN)": .sameNetwork,
            "Hotspot · Share Internet": .hotspotSharedInternet,
            "Hotspot · Screen Only (Captive)": .hotspotScreenOnly,
        ]
        #expect(modes.count == CoreWirelessConnectionMode.allCases.count)
        for (saved, mode) in modes {
            #expect(migrated(saved, forKey: "wirelessDisplay.connectionMode").wirelessDisplay.connectionMode == mode)
        }

        let sources: [String: CoreWirelessDisplaySource] = [
            "Extended Virtual Display": .virtualExtended,
            "Mirror MacBook Screen": .mainDisplayMirror,
        ]
        #expect(sources.count == CoreWirelessDisplaySource.allCases.count)
        for (saved, source) in sources {
            let config = Self.wirelessConfig(source: saved, preset: "QHD 16:9 (2560×1440)", scale: "1.5× (HiDPI Scaled)")
            #expect(migrated(config, forKey: "wirelessDisplay.config").wirelessDisplay.source == source)
        }

        let presets: [String: CoreWirelessDisplayPreset] = [
            "Tesla 15.4\" (1920×1200)": .teslaModel3Y,
            "Tesla Browser Canvas (1920×1080)": .teslaFullBrowser,
            "iPad Pro 13\" (2064×1548)": .ipadPro13,
            "iPad 11\" (1920×1340)": .ipadAir11,
            "Full HD 16:9 (1920×1080)": .fhd16x9,
            "QHD 16:9 (2560×1440)": .qhd16x9,
            "WUXGA 16:10 (1920×1200)": .wuxga16x10,
            "Low Latency 720p (1280×720)": .hd720p,
            "Ultrawide 21:9 (2560×1080)": .ultrawide,
        ]
        #expect(presets.count == CoreWirelessDisplayPreset.allCases.count)
        for (saved, preset) in presets {
            let config = Self.wirelessConfig(source: "Mirror MacBook Screen", preset: saved, scale: "1.5× (HiDPI Scaled)")
            #expect(migrated(config, forKey: "wirelessDisplay.config").wirelessDisplay.preset == preset)
        }

        let scales: [String: CoreWirelessDisplayScale] = [
            "0.75× (More Space)": .compact,
            "1.0× (Native)": .standard,
            "1.5× (HiDPI Scaled)": .crisp,
            "2.0× (Retina HiDPI)": .retina,
        ]
        #expect(scales.count == CoreWirelessDisplayScale.allCases.count)
        for (saved, scale) in scales {
            let config = Self.wirelessConfig(source: "Mirror MacBook Screen", preset: "QHD 16:9 (2560×1440)", scale: saved)
            #expect(migrated(config, forKey: "wirelessDisplay.config").wirelessDisplay.scale == scale)
        }
    }

    @Test("A name no build ever saved leaves the setting at its default")
    func unknownNamesAreIgnored() {
        #expect(migrated("amps", forKey: "menuBarStat").menuBarStat == .none)
        #expect(migrated("sunrise", forKey: "brightnessAutomation").brightnessAutomation == .off)
        #expect(migrated("Carrier Pigeon", forKey: "wirelessDisplay.connectionMode").wirelessDisplay.connectionMode == .sameNetwork)

        // One unknown name discards the whole stream configuration, as decoding it always did.
        let config = Self.wirelessConfig(source: "Mirror MacBook Screen", preset: "8K", scale: "2.0× (Retina HiDPI)")
        let wireless = migrated(config, forKey: "wirelessDisplay.config").wirelessDisplay
        #expect(wireless.source == .virtualExtended)
        #expect(wireless.scale == .standard)
        #expect(wireless.fps == 30)
        #expect(wireless.allowTouch)
    }
}
