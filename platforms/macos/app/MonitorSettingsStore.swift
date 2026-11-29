import Foundation

// What the app remembers about one external monitor, keyed by its EDID identity so it survives reconnects.
nonisolated extension CoreMonitorSettings {
    /// A monitor nothing has been remembered about yet.
    static let empty = CoreMonitorSettings(brightness: nil, volume: nil, isMuted: false, inputSources: nil)

    /// Input codes from the monitor's capabilities string (slow to read, so cached). Empty means it
    /// reported none; nil means it hasn't been asked.
    var inputCodes: [UInt8]? {
        get { inputSources.map { [UInt8]($0) } }
        set { inputSources = newValue.map { Data($0) } }
    }
}

/// Per-monitor levels, kept in the shared preferences (`monitorSettings`).
@MainActor
final class MonitorSettingsStore {
    static let shared = MonitorSettingsStore()

    private var prefs: AppPreferencesStore { .shared }

    private init() {}

    func settings(for key: String) -> CoreMonitorSettings? {
        prefs.values.monitorSettings[key]
    }

    func update(_ key: String, _ change: (inout CoreMonitorSettings) -> Void) {
        prefs.update {
            var value = $0.monitorSettings[key] ?? .empty
            change(&value)
            $0.monitorSettings[key] = value
        }
    }
}
