import SwiftUI
import AppKit

// Settings ▸ Displays: brightness schedules, contrast comfort, monitor controls, media keys and each monitor.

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
                        Toggle("Also turn off keyboard backlight", isOn: prefs.binding(\.turnOffKeyboardWithScreen))
                    }

                    if let builtinID = model.activeBuiltinDisplayID {
                        DisplayModePicker(displayID: builtinID, model: model)
                    }
                }
            }

            if logoLight.isAvailable {
                SettingsSection(
                    title: "Apple Logo",
                    footer: "The lit Apple logo on the back of the lid follows the screen's brightness and the room's light. macOS keeps this setting, so it stays after Aeron Tools quits."
                ) {
                    Toggle("Light up the Apple logo", isOn: $logoLight.isOn)
                }
            }

            SettingsSection(
                title: "Contrast Comfort",
                footer: "Places a click-through matte veil over the screen to soften pitch blacks and harsh white glare, helping prevent contrast fatigue without changing monitor calibration."
            ) {
                Toggle("Enable contrast comfort overlay", isOn: $contrastOverlay.isEnabled)

                Picker("Tone", selection: $contrastOverlay.tone) {
                    ForEach(ContrastOverlayTone.allCases) { preset in
                        Text(preset.title).tag(preset)
                    }
                }

                Text(contrastOverlay.tone.subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)

                ValueSlider(
                    title: "Strength",
                    value: Binding(
                        get: { Double(contrastOverlay.intensity) },
                        set: { contrastOverlay.intensity = Float($0) }
                    ),
                    range: Double(ContrastOverlaySettings.minimumIntensity)...Double(ContrastOverlaySettings.maximumIntensity),
                    format: { "\(Int(($0 * 100).rounded()))%" }
                )

                Picker("Apply to", selection: $contrastOverlay.scope) {
                    ForEach(ContrastOverlayScope.allCases) { scope in
                        Text(scope.title).tag(scope)
                    }
                }

                Picker("Turn on automatically", selection: $contrastOverlay.automation) {
                    ForEach(ContrastOverlayAutomation.allCases) { automation in
                        Text(automation.title).tag(automation)
                    }
                }
                if contrastOverlay.automation == .schedule {
                    DatePicker("Turn on at", selection: contrastTimeBinding(\.scheduleStartMinutes), displayedComponents: .hourAndMinute)
                    DatePicker("Turn off at", selection: contrastTimeBinding(\.scheduleEndMinutes), displayedComponents: .hourAndMinute)
                }
            }

            SettingsSection(title: "Brightness Automation", footer: brightnessAutomationFooter) {
                Picker("External displays", selection: $model.brightnessAutomation) {
                    ForEach(CoreBrightnessAutomation.allCases) { automation in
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
                Toggle("Show input switching in the menu bar popover", isOn: prefs.binding(\.showInputSwitching))
                Toggle("Show resolution menu in the menu bar popover", isOn: prefs.binding(\.showResolutionMenu))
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
                Toggle("Play sound through monitor when connected", isOn: prefs.binding(\.switchAudioToMonitor))
            }

            if !model.externalDisplays.isEmpty {
                SettingsSection(title: "Connected External Displays") {
                    ForEach(model.externalDisplays) { display in
                        VStack(alignment: .leading, spacing: 8) {
                            Text(display.name)
                                .font(.body.weight(.medium))

                            MonitorLevelControls(display: display, model: model, style: .settings)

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

    // MARK: - Brightness & Contrast Schedule Helpers

    func timeBinding(_ keyPath: ReferenceWritableKeyPath<DisplayStateModel, Int>) -> Binding<Date> {
        Binding(
            get: {
                let minutes = model[keyPath: keyPath]
                return Calendar.current.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
            },
            set: { model[keyPath: keyPath] = BrightnessSchedule.minuteOfDay($0) }
        )
    }

    func contrastTimeBinding(_ keyPath: ReferenceWritableKeyPath<ContrastOverlayManager, Int>) -> Binding<Date> {
        Binding(
            get: {
                let minutes = contrastOverlay[keyPath: keyPath]
                return Calendar.current.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
            },
            set: { contrastOverlay[keyPath: keyPath] = BrightnessSchedule.minuteOfDay($0) }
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

    var body: some View {
        DisplayModeLoader(displayID: displayID, model: model) { modes, currentModeID, selectMode in
            Group {
                if !modes.isEmpty {
                    Picker("Resolution", selection: Binding(
                        get: { currentModeID ?? 0 },
                        set: { selectMode($0) }
                    )) {
                        ForEach(modes) { mode in
                            Text(mode.title).tag(mode.id)
                        }
                    }
                }
            }
        }
    }
}
