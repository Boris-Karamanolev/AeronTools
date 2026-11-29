import Foundation
import Observation
import UserNotifications

// MARK: - Low Battery Alerts

@Observable
@MainActor
final class AccessoryBatteryAlerts {
    static let shared = AccessoryBatteryAlerts()

    @ObservationIgnored private let prefs = AppPreferencesStore.shared

    /// Stored in the shared engine preferences.
    var isEnabled: Bool {
        get { prefs.values.lowBatteryAlertEnabled }
        set {
            prefs.update { $0.lowBatteryAlertEnabled = newValue }
            if newValue {
                Task { await Self.requestAuthorizationIfUndetermined() }
            }
        }
    }

    /// A new threshold makes the engine report a battery already below it again.
    var threshold: Int {
        get { Int(prefs.values.lowBatteryThreshold) }
        set { prefs.update { $0.lowBatteryThreshold = UInt8(clamping: newValue) } }
    }

    private init() {}

    /// Asks for notification permission at launch when alerts are on. They are on by default, so
    /// waiting for the setting to be switched on would never ask on a fresh install.
    func prepareAtLaunch() {
        guard isEnabled else { return }
        Task { await Self.requestAuthorizationIfUndetermined() }
    }

    /// Asks once: macOS only shows its prompt while the user hasn't decided yet.
    private static func requestAuthorizationIfUndetermined() async {
        let center = UNUserNotificationCenter.current()
        guard await center.notificationSettings().authorizationStatus == .notDetermined else { return }
        do {
            _ = try await center.requestAuthorization(options: [.alert, .sound])
        } catch {
            dlog("Notification permission request failed: \(error.localizedDescription)")
        }
    }

    /// Shows a notification the engine decided is due. The engine tracks which accessories were
    /// already reported this discharge, the same way on every platform.
    func show(_ alert: CoreLowBatteryAlert) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        let request = UNNotificationRequest(identifier: "lowBattery.\(alert.id)", content: content, trigger: nil)
        Task {
            // Covers an alert that is due before the launch request was answered or made.
            await Self.requestAuthorizationIfUndetermined()
            do {
                try await UNUserNotificationCenter.current().add(request)
            } catch {
                dlog("Low battery notification \(request.identifier) was not shown: \(error.localizedDescription)")
            }
        }
    }
}
