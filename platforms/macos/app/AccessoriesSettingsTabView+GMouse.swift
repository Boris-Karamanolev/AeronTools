import SwiftUI

// Logitech G mouse: DPI, report rate, triggers and side buttons.

extension AccessoriesSettingsTabView {
    var gMouseSettings: some View {
        Group {
            if let mouse = engine.snapshot?.accessories.logitechGMouse {
                SettingsSection(title: "Performance") {
                    DPIControl(dpi: Int(mouse.dpi), presets: [400, 800, 1600, 3200, 6400], range: Int(mouse.minDpi)...Int(mouse.maxDpi)) { dpi in
                        Task { await engine.setLogitechGDpi(UInt16(dpi)) }
                    }
                    if !mouse.supportedReportRates.isEmpty {
                        Picker("Report Rate", selection: Binding(
                            get: { mouse.reportRateHz },
                            set: { hz in Task { await engine.setLogitechGReportRate(hz) } }
                        )) {
                            ForEach(mouse.supportedReportRates, id: \.self) { hz in
                                Text("\(hz) Hz").tag(hz)
                            }
                        }
                    }
                    if let triggers = mouse.triggers {
                        LevelSlider(title: "Actuation", value: Int(triggers.actuation), range: 1...10) { value in
                            setGTriggers(triggers, actuation: UInt8(value))
                        }
                        LevelSlider(title: "Rapid Trigger", value: Int(triggers.rapidTrigger), range: 0...5, lowestLabel: "Off") { value in
                            setGTriggers(triggers, rapidTrigger: UInt8(value))
                        }
                        LevelSlider(title: "Haptic Feedback", value: Int(triggers.haptics), range: 0...5, lowestLabel: "Off") { value in
                            setGTriggers(triggers, haptics: UInt8(value))
                        }
                    }
                }
                SettingsSection(title: "Side Buttons") {
                    ActionPicker(title: "Back", selection: Binding(
                        get: { mouse.backButtonAction.swiftAction },
                        set: { action in
                            Task { await engine.setLogitechGOptions(backButton: CoreButtonAction(swift: action), forwardButton: mouse.forwardButtonAction, savesToOnboardProfile: mouse.savesToOnboardProfile) }
                        }
                    ))
                    ActionPicker(title: "Forward", selection: Binding(
                        get: { mouse.forwardButtonAction.swiftAction },
                        set: { action in
                            Task { await engine.setLogitechGOptions(backButton: mouse.backButtonAction, forwardButton: CoreButtonAction(swift: action), savesToOnboardProfile: mouse.savesToOnboardProfile) }
                        }
                    ))
                }
                SettingsSection(
                    title: "Onboard Memory",
                    footer: "Saves DPI, report rate, triggers, and side buttons to the mouse's onboard profile so they persist without Aeron Tools."
                ) {
                    Toggle("Save settings to the mouse", isOn: Binding(
                        get: { mouse.savesToOnboardProfile },
                        set: { save in
                            Task {
                                await engine.setLogitechGOptions(
                                    backButton: mouse.backButtonAction,
                                    forwardButton: mouse.forwardButtonAction,
                                    savesToOnboardProfile: save
                                )
                            }
                        }
                    ))
                }
            }
        }
    }

    func setGTriggers(
        _ triggers: CoreTriggerSettings,
        actuation: UInt8? = nil,
        rapidTrigger: UInt8? = nil,
        haptics: UInt8? = nil
    ) {
        Task {
            await engine.setLogitechGTriggers(CoreTriggerSettings(
                actuation: actuation ?? triggers.actuation,
                rapidTrigger: rapidTrigger ?? triggers.rapidTrigger,
                haptics: haptics ?? triggers.haptics
            ))
        }
    }
}
