import SwiftUI

// Keychron M3 Mini 4K: DPI stages, report rate, sensor and side buttons.

extension AccessoriesSettingsTabView {
    var keychronSettings: some View {
        Group {
            if let mouse = engine.accessories?.keychronM3Mini,
               let settings = pending(AccessorySettings.keychron),
               let buttons = pending(AccessorySettings.keychronSideButtons) {
                let overBluetooth = mouse.connection == .bluetoothLe
                if overBluetooth {
                    SettingsSection(title: "Connection", footer: "The 2.4 GHz receiver is required to change settings. Battery still updates over Bluetooth.") {
                        LabeledContent("Controls", value: "Unavailable")
                    }
                }
                SettingsSection(title: "Performance", footer: "DPI applies to the active stage. Changes are saved to onboard memory.") {
                    if !mouse.stageDpis.isEmpty {
                        Picker("Active DPI Stage", selection: engineBinding(
                            AccessorySettings.keychron,
                            get: \.activeStage,
                            default: settings.activeStage
                        ) { settings, stage in
                            settings.activeStage = stage
                            settings.dpi = AccessorySettings.keychronStageDpi(mouse.stageDpis, stage: stage)
                        }) {
                            ForEach(Array(mouse.stageDpis.enumerated()), id: \.offset) { index, dpi in
                                Text("S\(index + 1) · \(dpi)").tag(UInt8(index))
                            }
                        }
                    }
                    DPIControl(dpi: Int(settings.dpi), presets: [800, 1600, 3200, 6400], range: 100...26000) { dpi in
                        edit(AccessorySettings.keychron) { $0.dpi = UInt16(dpi) }
                    }
                    Picker("Report Rate", selection: engineBinding(
                        AccessorySettings.keychron, keyPath: \.reportRateHz, default: settings.reportRateHz
                    )) {
                        ForEach(keychronRates(maxHz: mouse.maxReportRateHz, including: settings.reportRateHz), id: \.self) { hz in
                            Text(formatRate(hz)).tag(hz)
                        }
                    }
                }
                .disabled(overBluetooth)
                SettingsSection(title: "Sensor") {
                    Picker("Lift-off distance", selection: engineBinding(
                        AccessorySettings.keychron, keyPath: \.liftOffMm, default: settings.liftOffMm
                    )) {
                        Text("1 mm").tag(UInt8(1))
                        Text("2 mm").tag(UInt8(2))
                    }
                    Toggle("Motion Sync", isOn: engineBinding(
                        AccessorySettings.keychron, keyPath: \.motionSync, default: settings.motionSync
                    ))
                    Toggle("Angle snapping", isOn: engineBinding(
                        AccessorySettings.keychron, keyPath: \.angleSnapping, default: settings.angleSnapping
                    ))
                }
                .disabled(overBluetooth)
                SettingsSection(title: "Side Buttons", footer: "Saved to the mouse so the buttons keep working without Aeron Tools.") {
                    ActionPicker(title: "Back", selection: engineBinding(
                        AccessorySettings.keychronSideButtons, keyPath: \.backButton, default: buttons.backButton
                    ), actions: CoreButtonAction.keychron)
                    ActionPicker(title: "Forward", selection: engineBinding(
                        AccessorySettings.keychronSideButtons, keyPath: \.forwardButton, default: buttons.forwardButton
                    ), actions: CoreButtonAction.keychron)
                }
                .disabled(overBluetooth)
            }
        }
    }
}
