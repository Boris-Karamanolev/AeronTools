import SwiftUI

// Keychron M3 Mini 4K: DPI stages, report rate, sensor and side buttons.

extension AccessoriesSettingsTabView {
    var keychronSettings: some View {
        Group {
            if let mouse = engine.snapshot?.accessories.keychronM3Mini {
                let overBluetooth = mouse.connection == .bluetoothLe
                if overBluetooth {
                    SettingsSection(title: "Connection", footer: "The 2.4 GHz receiver is required to change settings. Battery still updates over Bluetooth.") {
                        LabeledContent("Controls", value: "Unavailable")
                    }
                }
                SettingsSection(title: "Performance", footer: "DPI applies to the active stage. Changes are saved to onboard memory.") {
                    if !mouse.stageDpis.isEmpty {
                        Picker("Active DPI Stage", selection: Binding(
                            get: { mouse.activeStage },
                            set: { stage in setKeychron(mouse, activeStage: stage, dpi: keychronStageDpi(mouse, stage: stage)) }
                        )) {
                            ForEach(Array(mouse.stageDpis.enumerated()), id: \.offset) { index, dpi in
                                Text("S\(index + 1) · \(dpi)").tag(UInt8(index))
                            }
                        }
                    }
                    DPIControl(dpi: Int(keychronStageDpi(mouse)), presets: [800, 1600, 3200, 6400], range: 100...26000) { dpi in
                        setKeychron(mouse, dpi: UInt16(dpi))
                    }
                    Picker("Report Rate", selection: Binding(
                        get: { mouse.reportRateHz },
                        set: { hz in setKeychron(mouse, reportRateHz: hz) }
                    )) {
                        ForEach(keychronRates(maxHz: mouse.maxReportRateHz, including: mouse.reportRateHz), id: \.self) { hz in
                            Text(formatRate(hz)).tag(hz)
                        }
                    }
                }
                .disabled(overBluetooth)
                SettingsSection(title: "Sensor") {
                    Picker("Lift-off distance", selection: Binding(
                        get: { mouse.liftOffMm },
                        set: { mm in setKeychron(mouse, liftOffMm: mm) }
                    )) {
                        Text("1 mm").tag(UInt8(1))
                        Text("2 mm").tag(UInt8(2))
                    }
                    Toggle("Motion Sync", isOn: Binding(
                        get: { mouse.motionSync },
                        set: { on in setKeychron(mouse, motionSync: on) }
                    ))
                    Toggle("Angle snapping", isOn: Binding(
                        get: { mouse.angleSnapping },
                        set: { on in setKeychron(mouse, angleSnapping: on) }
                    ))
                }
                .disabled(overBluetooth)
                SettingsSection(title: "Side Buttons", footer: "Saved to the mouse so the buttons keep working without Aeron Tools.") {
                    ActionPicker(title: "Back", selection: Binding(
                        get: { mouse.backButtonAction.swiftAction },
                        set: { action in
                            Task { await engine.setKeychronSideButtons(backButton: CoreButtonAction(swift: action), forwardButton: mouse.forwardButtonAction) }
                        }
                    ), actions: AccessoryButtonAction.keychron)
                    ActionPicker(title: "Forward", selection: Binding(
                        get: { mouse.forwardButtonAction.swiftAction },
                        set: { action in
                            Task { await engine.setKeychronSideButtons(backButton: mouse.backButtonAction, forwardButton: CoreButtonAction(swift: action)) }
                        }
                    ), actions: AccessoryButtonAction.keychron)
                }
                .disabled(overBluetooth)
            }
        }
    }

    func keychronStageDpi(_ mouse: CoreKeychronM3MiniState, stage: UInt8? = nil) -> UInt16 {
        let index = Int(stage ?? mouse.activeStage)
        guard mouse.stageDpis.indices.contains(index) else { return 1600 }
        return mouse.stageDpis[index]
    }

    func setKeychron(
        _ mouse: CoreKeychronM3MiniState,
        activeStage: UInt8? = nil,
        dpi: UInt16? = nil,
        reportRateHz: UInt16? = nil,
        liftOffMm: UInt8? = nil,
        motionSync: Bool? = nil,
        angleSnapping: Bool? = nil
    ) {
        let stage = activeStage ?? mouse.activeStage
        Task {
            await engine.setKeychronSettings(
                activeStage: stage,
                dpi: dpi ?? keychronStageDpi(mouse, stage: stage),
                reportRateHz: reportRateHz ?? mouse.reportRateHz,
                liftOffMm: liftOffMm ?? mouse.liftOffMm,
                motionSync: motionSync ?? mouse.motionSync,
                angleSnapping: angleSnapping ?? mouse.angleSnapping
            )
        }
    }
}
