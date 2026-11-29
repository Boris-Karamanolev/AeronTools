import SwiftUI

/// Settings ▸ Accessories: pick an accessory, see its status, change its settings. Each accessory's
/// settings live in an `AccessoriesSettingsTabView+<Accessory>.swift` extension.
struct AccessoriesSettingsTabView: View {
    @AppStorage("selectedAccessorySettingsID") private var selectedID = "mx-master"
    @Bindable private var batteryAlerts = AccessoryBatteryAlerts.shared
    var engine: SharedCoreEngine { .shared }

    var pages: [AccessoryPage] { accessoryPages(from: engine.snapshot?.accessories) }
    var selected: AccessoryPage {
        pages.first { $0.id == selectedID } ?? pages[0]
    }

    var body: some View {
        VStack(spacing: 0) {
            AccessorySelector(pages: pages, selectedID: selected.id) { selectedID = $0 }
                .padding(.bottom, 4)
            Form {
                deviceSection(selected)
                settings(for: selected)
                    .disabled(!selected.connected)
                    .id(selected.id)
                if selected.hasBattery {
                    SettingsSection(title: "Battery", footer: "Applies to every accessory. You're notified once per charge.") {
                        Toggle("Low battery notification", isOn: $batteryAlerts.isEnabled)
                        Stepper(value: $batteryAlerts.threshold, in: 5...50, step: 5) {
                            LabeledContent("Notify at or below", value: "\(batteryAlerts.threshold)%")
                        }
                        .disabled(!batteryAlerts.isEnabled)
                    }
                }
            }
            .formStyle(.grouped)
        }
        .onAppear {
            Task { await engine.refreshAccessoriesAndDocks() }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await engine.refreshAccessoriesAndDocks() }
        }
    }

    func deviceSection(_ page: AccessoryPage) -> some View {
        SettingsSection(title: "Device", footer: page.connected ? nil : "Connect the \(page.title) to change its settings.") {
            HStack(spacing: 8) {
                StatusDot(isActive: page.connected)
                Text(page.name).font(.headline)
            }
            LabeledContent("Connection", value: page.status)
            if let percent = page.batteryPercent {
                LabeledContent("Battery", value: page.isCharging ? "\(percent)% · Charging" : "\(percent)%")
            }
            if !InputMonitoringPermission.isGranted {
                PermissionNotice(
                    message: "Input Monitoring is needed to talk to the device.",
                    buttonTitle: "Open Settings…",
                    action: { InputMonitoringPermission.request() }
                )
            }
            Button("Rescan") {
                Task { await engine.refreshAccessoriesAndDocks() }
            }
        }
    }

    @ViewBuilder
    func settings(for page: AccessoryPage) -> some View {
        switch page.id {
        case "mx-master": mxMasterSettings
        case "mx-keyboard": mxKeyboardSettings
        case "logitech-g-mouse": gMouseSettings
        case "logitech-g-keyboard": gKeyboardSettings
        case "keychron": keychronSettings
        case "razer-dock": razerSettings
        case "satechi": satechiSettings
        default: EmptyView()
        }
    }

    func buttonPicker(_ title: String, _ selection: CoreButtonAction, _ set: @escaping (AccessoryButtonAction) -> Void) -> some View {
        ActionPicker(title: title, selection: Binding(
            get: { selection.swiftAction },
            set: set
        ), actions: AccessoryButtonAction.allCases)
    }
}
