import Foundation

/// What the app remembers about one external monitor, keyed by its EDID identity so it survives reconnects.
nonisolated struct MonitorSettings: Codable, Equatable {
    var brightness: Float?
    var volume: Float?
    var isMuted = false
    /// Input codes from the monitor's capabilities string (slow to read, so cached). Empty means it reported none.
    var inputSources: [UInt8]?
}

nonisolated extension MonitorSettings {
    init(_ core: CoreMonitorSettings) {
        self.init(brightness: core.brightness, volume: core.volume, isMuted: core.isMuted,
                  inputSources: core.inputSources.map { [UInt8]($0) })
    }

    var core: CoreMonitorSettings {
        CoreMonitorSettings(brightness: brightness, volume: volume, isMuted: isMuted,
                            inputSources: inputSources.map { Data($0) })
    }
}

/// Per-monitor levels, kept in the shared preferences (`monitorSettings`).
@MainActor
final class MonitorSettingsStore {
    static let shared = MonitorSettingsStore()

    private var prefs: AppPreferencesStore { .shared }

    private init() {}

    func settings(for key: String) -> MonitorSettings? {
        prefs.values.monitorSettings[key].map(MonitorSettings.init)
    }

    func update(_ key: String, _ change: (inout MonitorSettings) -> Void) {
        var value = settings(for: key) ?? MonitorSettings()
        change(&value)
        guard value != settings(for: key) else { return }
        prefs.update { $0.monitorSettings[key] = value.core }
    }
}
