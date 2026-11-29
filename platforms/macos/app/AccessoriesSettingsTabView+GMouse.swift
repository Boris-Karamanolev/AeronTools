import SwiftUI

// Logitech G mouse: DPI, report rate, triggers and side buttons.

extension AccessoriesSettingsTabView {
    var gMouseSettings: some View {
        Group {
            if let mouse = engine.accessories?.logitechGMouse,
               let options = pending(AccessorySettings.gMouseOptions) {
                SettingsSection(title: "Performance") {
                    DPIControl(dpi: Int(mouse.dpi), presets: [400, 800, 1600, 3200, 6400], range: Int(mouse.minDpi)...Int(mouse.maxDpi)) { dpi in
                        Task { await engine.setLogitechGDpi(UInt16(dpi)) }
                    }
                    if !mouse.supportedReportRates.isEmpty {
                        // One value, sent on its own: there are no sibling fields to keep in step.
                        Picker("Report Rate", selection: Binding(
                            get: { mouse.reportRateHz },
                            set: { hz in Task { await engine.setLogitechGReportRate(hz) } }
                        )) {
                            ForEach(mouse.supportedReportRates, id: \.self) { hz in
                                Text("\(hz) Hz").tag(hz)
                            }
                        }
                    }
                    if let triggers = pending(AccessorySettings.gMouseTriggers) {
                        LevelSlider(title: "Actuation", value: Int(triggers.actuation), range: 1...10) { value in
                            edit(AccessorySettings.gMouseTriggers) { $0.actuation = UInt8(value) }
                        }
                        LevelSlider(title: "Rapid Trigger", value: Int(triggers.rapidTrigger), range: 0...5, lowestLabel: "Off") { value in
                            edit(AccessorySettings.gMouseTriggers) { $0.rapidTrigger = UInt8(value) }
                        }
                        LevelSlider(title: "Haptic Feedback", value: Int(triggers.haptics), range: 0...5, lowestLabel: "Off") { value in
                            edit(AccessorySettings.gMouseTriggers) { $0.haptics = UInt8(value) }
                        }
                    }
                }
                SettingsSection(title: "Side Buttons") {
                    ActionPicker(title: "Back", selection: engineBinding(
                        AccessorySettings.gMouseOptions, keyPath: \.backButton, default: options.backButton
                    ))
                    ActionPicker(title: "Forward", selection: engineBinding(
                        AccessorySettings.gMouseOptions, keyPath: \.forwardButton, default: options.forwardButton
                    ))
                }
                SettingsSection(
                    title: "Onboard Memory",
                    footer: "Saves DPI, report rate, triggers, and side buttons to the mouse's onboard profile so they persist without Aeron Tools."
                ) {
                    Toggle("Save settings to the mouse", isOn: engineBinding(
                        AccessorySettings.gMouseOptions, keyPath: \.savesToOnboardProfile, default: options.savesToOnboardProfile
                    ))
                }
            }
        }
    }
}
