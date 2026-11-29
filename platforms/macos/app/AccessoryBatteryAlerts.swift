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

    /// A new threshold makes the engine report a battery already below it again.
    var threshold: Int {
        get { Int(prefs.values.lowBatteryThreshold) }
        set { prefs.update { $0.lowBatteryThreshold = UInt8(clamping: newValue) } }
    }

    private init() {}

    /// Shows a notification the engine decided is due. The engine tracks which accessories were
    /// already reported this discharge, the same way on every platform.
    func show(_ alert: CoreLowBatteryAlert) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "lowBattery.\(alert.id)", content: content, trigger: nil))
    }
}
