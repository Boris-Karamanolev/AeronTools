import Foundation
import Observation
import SwiftUI

/// The app's settings. The shared engine stores them, in the same `preferences.json` that Windows
/// and Linux use. This keeps the copy the UI reads and sends every change to the engine.
@Observable
@MainActor
final class AppPreferencesStore {
    static let shared = AppPreferencesStore()

    /// Set once the settings older builds kept in `UserDefaults` have been copied over.
    nonisolated static let migratedKey = "preferencesMovedToEngine"

    private(set) var values: CoreAppPreferences

    private init() {
        // Unit tests must not read or write the user's settings.
        guard !AppDelegate.isRunningTests else {
            values = aeronDefaultPreferences()
            return
        }
        var prefs = aeronLoadPreferences()
        let defaults = UserDefaults.standard
        if !defaults.bool(forKey: Self.migratedKey) {
            LegacyPreferences.migrate(from: defaults, into: &prefs)
            aeronSavePreferences(prefs: prefs)
            defaults.set(true, forKey: Self.migratedKey)
        }
        values = prefs
    }

    func update(_ change: (inout CoreAppPreferences) -> Void) {
        var next = values
        change(&next)
        guard next != values else { return }
        values = next
        guard !AppDelegate.isRunningTests else { return }
        SharedCoreEngine.shared.setPreferences(next)
    }

    /// A binding to one setting, for views whose control only stores it. Settings that must also do
    /// something when they change are set through their owner instead (see `DisplayStateModel`).
    func binding<Value>(_ keyPath: WritableKeyPath<CoreAppPreferences, Value>) -> Binding<Value> {
        Binding(
            get: { self.values[keyPath: keyPath] },
            set: { newValue in self.update { $0[keyPath: keyPath] = newValue } }
        )
    }
}

/// The `UserDefaults` keys older builds stored settings under.
nonisolated enum LegacyPreferences {
    /// Copies every setting older builds kept in `defaults` into `prefs`. A setting that was never
    /// changed gets the default those builds used, so nothing changes for the user.
    static func migrate(from defaults: UserDefaults, into prefs: inout CoreAppPreferences) {
        func bool(_ key: String, _ fallback: Bool) -> Bool {
            defaults.object(forKey: key) as? Bool ?? fallback
        }
        func int(_ key: String, _ fallback: Int) -> Int {
            defaults.object(forKey: key) as? Int ?? fallback
        }
        func float(_ key: String, _ fallback: Float) -> Float {
            (defaults.object(forKey: key) as? NSNumber)?.floatValue ?? fallback
        }

        prefs.autoTurnOffBuiltin = bool("autoTurnOffBuiltin", false)
        prefs.turnOffKeyboardWithScreen = bool("turnOffKeyboardWithScreen", false)
        prefs.mediaKeysControlPointerDisplay = bool("mediaKeysControlPointerDisplay", true)
        prefs.quitAppOnLastWindowClosed = bool("quitAppOnLastWindowClosed", false)
        prefs.switchAudioToMonitor = bool("switchAudioToMonitor", true)
        prefs.showMenuBarIcon = bool("showMenuBarIcon", true)
        prefs.showDockIcon = bool("showDockIcon", false)
        prefs.showWattageMeter = bool("showWattageMeter", true)
        prefs.showBatteryHealth = bool("showBatteryHealth", true)
        prefs.showThermals = bool("showThermals", true)
        prefs.showWirelessDisplayCard = bool("showWirelessDisplayCard", true)
        prefs.showAccessoriesCard = bool("showMXMasterCard", true)
        prefs.menuBarStat = defaults.string(forKey: "menuBarStat").flatMap { menuBarStats[$0] } ?? .none
        prefs.showInputSwitching = bool("showInputSwitching", true)
        prefs.showResolutionMenu = bool("showResolutionMenu", true)
        prefs.brightnessAutomation = defaults.string(forKey: "brightnessAutomation")
            .flatMap { brightnessAutomations[$0] } ?? .off
        prefs.scheduleNightStart = UInt16(clamping: int("scheduleNightStart", 21 * 60))
        prefs.scheduleDayStart = UInt16(clamping: int("scheduleDayStart", 7 * 60))
        prefs.scheduleDayBrightness = float("scheduleDayBrightness", 0.8)
        prefs.scheduleNightBrightness = float("scheduleNightBrightness", 0.3)
        prefs.caffeineWithExternalDisplay = bool("caffeinateWhileExternalConnected", false)
        prefs.caffeineOnPowerAdapter = bool("caffeinateWhileOnPower", false)
        prefs.caffeineWhileStreaming = bool("caffeinateWhileStreaming", true)

        // Battery alerts, which builds before that kept inside the MX Master card's options.
        struct LegacyMXOptions: Decodable {
            var lowBatteryAlertEnabled: Bool?
            var lowBatteryThreshold: Int?
        }
        let mxOptions = defaults.data(forKey: "mxMasterCardOptions")
            .flatMap { try? JSONDecoder().decode(LegacyMXOptions.self, from: $0) }
        prefs.lowBatteryAlertEnabled = defaults.object(forKey: "accessoryLowBatteryAlert") as? Bool
            ?? mxOptions?.lowBatteryAlertEnabled ?? true
        prefs.lowBatteryThreshold = UInt8(clamping: defaults.object(forKey: "accessoryLowBatteryThreshold") as? Int
            ?? mxOptions?.lowBatteryThreshold ?? 15)

        // Global shortcuts. With none saved, the engine's default (⇧⌘D turns the MacBook screen on)
        // matches what older builds used.
        if let data = defaults.data(forKey: "hotKeys"),
           let saved = try? JSONDecoder().decode([String: KeyboardShortcut].self, from: data) {
            let known = Dictionary(uniqueKeysWithValues: saved.compactMap { raw, shortcut in
                HotKeyAction(rawValue: raw).map { ($0, shortcut) }
            })
            prefs.macHotkeys = HotKeyManager.hotkeys(from: known)
        }

        // Wireless Display.
        var wireless = prefs.wirelessDisplay
        if let raw = defaults.string(forKey: "wirelessDisplay.connectionMode"), let mode = connectionModes[raw] {
            wireless.connectionMode = mode
        }
        let port = defaults.integer(forKey: "wirelessDisplay.serverPort")
        if (1024...65535).contains(port) {
            wireless.serverPort = UInt16(port)
        }
        wireless.captivePortalBypass = bool("wirelessDisplay.captiveBypass", true)
        // The stream settings were one JSON value; an unknown name in it discards all of it.
        if let data = defaults.data(forKey: "wirelessDisplay.config"),
           let config = try? JSONDecoder().decode(WirelessConfig.self, from: data),
           let source = displaySources[config.sourceType],
           let preset = displayPresets[config.preset],
           let scale = displayScales[config.scale] {
            wireless.source = source
            wireless.preset = preset
            wireless.scale = scale
            wireless.fps = UInt32(clamping: config.fps)
            wireless.jpegQuality = config.jpegQuality
            wireless.allowTouch = config.allowTouch
        }
        prefs.wirelessDisplay = wireless

        // Per-monitor levels. Volume and mute were once stored by display name; those are read
        // when the monitor next connects (see `DisplayStateModel.makeDisplayInfo`).
        if let data = defaults.data(forKey: "monitorSettingsV1"),
           let monitors = try? JSONDecoder().decode([String: Monitor].self, from: data) {
            for (key, monitor) in monitors {
                prefs.monitorSettings[key] = CoreMonitorSettings(
                    brightness: monitor.brightness, volume: monitor.volume, isMuted: monitor.isMuted,
                    inputSources: monitor.inputSources.map { Data($0) }
                )
            }
        }
    }

    // MARK: What older builds saved
    // The names and shapes below are what is on users' disks, so they must never change.

    private static let menuBarStats: [String: CoreMenuBarStat] = [
        "none": .none,
        "watts": .watts,
        "cpuTemperature": .cpuTemperature,
        "wattsAndTemperature": .wattsAndTemperature,
    ]

    private static let brightnessAutomations: [String: CoreBrightnessAutomation] = [
        "off": .off,
        "matchMacBook": .matchMacBook,
        "schedule": .schedule,
    ]

    private static let connectionModes: [String: CoreWirelessConnectionMode] = [
        "Same Network (Wi-Fi / LAN)": .sameNetwork,
        "Hotspot · Share Internet": .hotspotSharedInternet,
        "Hotspot · Screen Only (Captive)": .hotspotScreenOnly,
    ]

    private static let displaySources: [String: CoreWirelessDisplaySource] = [
        "Extended Virtual Display": .virtualExtended,
        "Mirror MacBook Screen": .mainDisplayMirror,
    ]

    private static let displayPresets: [String: CoreWirelessDisplayPreset] = [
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

    private static let displayScales: [String: CoreWirelessDisplayScale] = [
        "0.75× (More Space)": .compact,
        "1.0× (Native)": .standard,
        "1.5× (HiDPI Scaled)": .crisp,
        "2.0× (Retina HiDPI)": .retina,
    ]

    /// `wirelessDisplay.config`.
    private struct WirelessConfig: Decodable {
        var sourceType: String
        var preset: String
        var scale: String
        var fps: Int
        var jpegQuality: Double
        var allowTouch: Bool
    }

    /// One entry of `monitorSettingsV1`.
    private struct Monitor: Decodable {
        var brightness: Float?
        var volume: Float?
        var isMuted: Bool
        var inputSources: [UInt8]?
    }
}
