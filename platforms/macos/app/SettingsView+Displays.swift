import SwiftUI
import AppKit
import ServiceManagement

// Settings ▸ Displays: brightness schedules, monitor controls, media keys and each monitor.

extension SettingsView {
    var displaysTab: some View {
        Form {
            if model.isBuiltinPresent {
                SettingsSection(title: "MacBook Screen") {
                    // Turn-off controls only matter when another screen can take over (or to turn it back on)
                    if model.canTurnOffBuiltin || model.isBuiltinTurnedOff {
                        LabeledContent {
                            Button(model.isBuiltinTurnedOff ? "Turn Screen On" : "Turn Screen Off") {
                                model.toggleBuiltinDisplay()
                            }
                            .disabled(!model.canTurnOffBuiltin && !model.isBuiltinTurnedOff)
                        } label: {
                            HStack(spacing: 8) {
                                StatusDot(isActive: !model.isBuiltinTurnedOff)
                                Text(model.isBuiltinTurnedOff ? "Turned Off" : "Active")
                            }
                        }
                        Toggle("Turn off automatically when an external screen is connected", isOn: $model.autoTurnOffBuiltin)
                            .disabled(!model.hasExternalDisplays)
                        Toggle("Also turn off keyboard backlight", isOn: $model.turnOffKeyboardWithScreen)
                    }

                    if let builtinID = model.activeBuiltinDisplayID {
                        DisplayModePicker(displayID: builtinID, model: model)
                    }
                }
            }

            SettingsSection(title: "Brightness Automation", footer: brightnessAutomationFooter) {
                Picker("External displays", selection: $model.brightnessAutomation) {
                    ForEach(BrightnessAutomation.allCases) { automation in
                        Text(automation.title).tag(automation)
                    }
                }
                if model.brightnessAutomation == .schedule {
                    DatePicker("Night starts", selection: timeBinding(\.scheduleNightStart), displayedComponents: .hourAndMinute)
                    ValueSlider.percent("Night brightness", value: $model.scheduleNightBrightness)
                    DatePicker("Day starts", selection: timeBinding(\.scheduleDayStart), displayedComponents: .hourAndMinute)
                    ValueSlider.percent("Day brightness", value: $model.scheduleDayBrightness)
                }
            }

            SettingsSection(title: "Monitor Controls", footer: "Each monitor's brightness and volume are remembered and reapplied when it reconnects.") {
                Toggle("Show input switching in the menu bar popover", isOn: $model.showInputSwitching)
                Toggle("Show resolution menu in the menu bar popover", isOn: $model.showResolutionMenu)
            }

            SettingsSection(title: "Media Keys", footer: "Brightness keys adjust the monitor under the pointer. Volume keys adjust the monitor sound is playing through.") {
                Toggle("Control external monitors with brightness & volume keys", isOn: $model.mediaKeysControlPointerDisplay)
                if model.mediaKeysControlPointerDisplay && !accessibilityPermission.isGranted {
                    PermissionNotice(
                        message: "Accessibility is needed to intercept media keys.",
                        buttonTitle: "Open Settings…",
                        action: accessibilityPermission.openSystemSettings
                    )
                }
            }

            SettingsSection(title: "Sound", footer: "Only switches when sound is playing through the MacBook speakers, never from headphones or external speakers.") {
                Toggle("Play sound through monitor when connected", isOn: $model.switchAudioToMonitor)
            }

            if !model.externalDisplays.isEmpty {
                SettingsSection(title: "Connected External Displays") {
                    ForEach(model.externalDisplays) { display in
                        VStack(alignment: .leading, spacing: 8) {
                            Text(display.name)
                                .font(.body.weight(.medium))

                            // Brightness
                            HStack(spacing: 8) {
                                Image(systemName: "sun.min.fill")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Slider(
                                    value: Binding(
                                        get: { display.brightness },
                                        set: { model.updateBrightness(for: display.id, level: $0) }
                                    ),
                                    in: 0...1
                                )
                                .controlSize(.small)
                                Image(systemName: "sun.max.fill")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                Text("\(Int(display.brightness * 100))%")
                                    .font(.system(.caption, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 38, alignment: .trailing)
                            }

                            // Volume
                            HStack(spacing: 8) {
                                Button {
                                    model.toggleMonitorMuted(for: display.id)
                                } label: {
                                    Image(systemName: display.isMuted ? "speaker.slash.fill" : "speaker.fill")
                                        .font(.caption)
                                        .foregroundStyle(display.isMuted ? .red : .secondary)
                                }
                                .buttonStyle(.plain)

                                Slider(
                                    value: Binding(
                                        get: { display.volume },
                                        set: { model.updateVolume(for: display.id, level: $0) }
                                    ),
                                    in: 0...1
                                )
                                .controlSize(.small)
                                .disabled(display.isMuted)

                                Image(systemName: "speaker.wave.3.fill")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)

                                Text(display.isMuted ? "Muted" : "\(Int(display.volume * 100))%")
                                    .font(.system(.caption, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 38, alignment: .trailing)
                            }

                            if display.hasHardwareControl {
                                Picker("Input", selection: Binding(
                                    get: { display.currentInput ?? 0 },
                                    set: { model.selectInput($0, for: display.id) }
                                )) {
                                    if display.currentInput == nil {
                                        Text("Unknown").tag(UInt8(0))
                                    }
                                    ForEach(model.inputChoices(for: display), id: \.self) { code in
                                        Text(ddcInputSourceName(code: code)).tag(code)
                                    }
                                }
                            } else {
                                Text("No DDC/CI: brightness is dimmed in software and input switching is unavailable.")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }

                            DisplayModePicker(displayID: display.id, model: model)
                        }
                        .padding(.vertical, 4)
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    // MARK: - Wireless Tab

    func timeBinding(_ keyPath: ReferenceWritableKeyPath<DisplayStateModel, Int>) -> Binding<Date> {
        Binding(
            get: {
                let minutes = model[keyPath: keyPath]
                return Calendar.current.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
            },
            set: { model[keyPath: keyPath] = BrightnessSchedule.minuteOfDay($0) }
        )
    }

    var brightnessAutomationFooter: String? {
        switch model.brightnessAutomation {
        case .off:
            return nil
        case .matchMacBook:
            return "External displays follow the MacBook screen's brightness, including auto-brightness. Paused while the MacBook screen is off."
        case .schedule:
            return "Applied when night or day begins and when a monitor connects. You can still adjust brightness in between."
        }
    }
}

// MARK: - DisplayModePicker

/// Resolution and refresh-rate picker used in the Displays settings tab.
struct DisplayModePicker: View {
    let displayID: CGDirectDisplayID
    let model: DisplayStateModel
    @State private var modes: [DisplayModeOption] = []
    @State private var currentModeID: Int32?

    var body: some View {
        Group {
            if !modes.isEmpty {
                Picker("Resolution", selection: Binding(
                    get: { currentModeID ?? 0 },
                    set: { id in
                        model.setDisplayMode(id, for: displayID)
                        reloadModes()
                    }
                )) {
                    ForEach(modes) { mode in
                        Text(mode.title).tag(mode.id)
                    }
                }
            }
        }
        .onAppear(perform: reloadModes)
        .onChange(of: displayID) { reloadModes() }
    }

    private func reloadModes() {
        let result = model.displayModes(for: displayID)
        modes = result.options
        currentModeID = result.currentID
    }
}
