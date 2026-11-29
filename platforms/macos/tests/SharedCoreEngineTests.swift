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

    @Test("Settings a user changed carry over")
    func changedSettingsCarryOver() throws {
        let (defaults, name) = makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
        defaults.set(true, forKey: "autoTurnOffBuiltin")
        defaults.set(false, forKey: "showMXMasterCard")
        defaults.set("wattsAndTemperature", forKey: "menuBarStat")
        defaults.set("schedule", forKey: "brightnessAutomation")
        defaults.set(22 * 60 + 15, forKey: "scheduleNightStart")
        defaults.set(Float(0.55), forKey: "scheduleDayBrightness")
        defaults.set(true, forKey: "caffeinateWhileOnPower")
        defaults.set(false, forKey: "caffeinateWhileStreaming")
        defaults.set(25, forKey: "accessoryLowBatteryThreshold")
        let monitors = ["1552-41001-0": MonitorSettings(brightness: 0.4, volume: 0.6, isMuted: true, inputSources: [0x0F])]
        defaults.set(try JSONEncoder().encode(monitors), forKey: "monitorSettingsV1")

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
        #expect(prefs.monitorSettings["1552-41001-0"].map(MonitorSettings.init) == monitors["1552-41001-0"])
    }

    @Test("Settings never changed keep the Mac app's old defaults")
    func untouchedSettingsKeepMacDefaults() {
        let (defaults, name) = makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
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
        defer { defaults.removePersistentDomain(forName: name) }
        let options = ["lowBatteryAlertEnabled": false]
        defaults.set(try JSONEncoder().encode(options), forKey: "mxMasterCardOptions")
        var prefs = SharedCoreEngine.defaultPreferences
        LegacyPreferences.migrate(from: defaults, into: &prefs)
        #expect(!prefs.lowBatteryAlertEnabled)
    }

    @Test("Menu bar stat, brightness automation and monitor settings convert both ways")
    func conversionsRoundTrip() {
        for stat in MenuBarStat.allCases {
            #expect(MenuBarStat(stat.core) == stat)
        }
        for automation in BrightnessAutomation.allCases {
            #expect(BrightnessAutomation(automation.core) == automation)
        }
        let monitor = MonitorSettings(brightness: 0.3, volume: nil, isMuted: false, inputSources: [0x11, 0x0F])
        #expect(MonitorSettings(monitor.core) == monitor)
    }
}
