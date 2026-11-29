import AppKit
import SwiftUI
import IOKit.hid
import UserNotifications

// MARK: - Input Monitoring

/// HID access for the engine's input loop. macOS posts no change notification, so the settings
/// screen re-checks when the app becomes active.
enum InputMonitoringPermission {
    static var isGranted: Bool {
        IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeGranted
    }

    static func request() {
        Task.detached(priority: .utility) {
            _ = IOHIDRequestAccess(kIOHIDRequestTypeListenEvent)
        }
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
            NSWorkspace.shared.open(url)
        }
    }
}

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
            let wasEnabled = isEnabled
            prefs.update { $0.lowBatteryAlertEnabled = newValue }
            if newValue && !wasEnabled {
                UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
            }
        }
    }

    var threshold: Int {
        get { Int(prefs.values.lowBatteryThreshold) }
        set {
            prefs.update { $0.lowBatteryThreshold = UInt8(clamping: newValue) }
            alerted.removeAll()
        }
    }

    @ObservationIgnored private var alerted: Set<String> = []

    private init() {}

    func report(id: String, name: String, percent: Int?, isCharging: Bool) {
        guard let percent else { return }
        if isCharging || percent > threshold {
            alerted.remove(id)
            return
        }
        guard isEnabled, !alerted.contains(id) else { return }
        alerted.insert(id)

        let content = UNMutableNotificationContent()
        content.title = "\(name) Battery Low"
        content.body = "Battery is at \(percent)%. Connect it to charge."
        content.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "lowBattery.\(id)", content: content, trigger: nil))
    }
}
