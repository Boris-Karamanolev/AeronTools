import SwiftUI

// MX keyboard: backlight, function keys and F-row remapping.

extension AccessoriesSettingsTabView {
    var mxKeyboardSettings: some View {
        Group {
            if let keyboard = engine.snapshot?.accessories.mxKeyboard {
                // Until the keyboard reports its backlight, the fields are placeholders.
                if keyboard.backlightAvailable {
                SettingsSection(title: "Backlight", footer: "Battery saving turns the backlight off below 10% battery. The keyboard's own backlight keys still work.") {
                    Toggle("Backlight", isOn: Binding(
                        get: { keyboard.backlightEnabled },
                        set: { enabled in setKeyboard(keyboard, enabled: enabled) }
                    ))
                    if keyboard.supportedEffects.count > 1 {
                        Picker("Effect", selection: Binding(
                            get: { keyboard.backlightEffect },
                            set: { effect in setKeyboard(keyboard, effect: effect) }
                        )) {
                            ForEach(keyboard.supportedEffects, id: \.self) { effect in
                                Text(effect.title).tag(effect)
                            }
                        }
                        .disabled(!keyboard.backlightEnabled)
                    }
                    Toggle("Automatic brightness", isOn: Binding(
                        get: { keyboard.automaticBrightness },
                        set: { auto in setKeyboard(keyboard, automatic: auto) }
                    ))
                    .disabled(!keyboard.backlightEnabled)
                    if !keyboard.automaticBrightness {
                        LevelSlider(title: "Brightness", value: Int(keyboard.backlightLevel), range: 1...7, commitsWhileDragging: true) { level in
                            setKeyboard(keyboard, level: UInt8(level))
                        }
                        .disabled(!keyboard.backlightEnabled)
                    }
                    Picker("Turn off after", selection: Binding(
                        get: { keyboard.durationSeconds },
                        set: { seconds in setKeyboard(keyboard, durationSeconds: seconds) }
                    )) {
                        ForEach(backlightDurations(including: keyboard.durationSeconds), id: \.self) { seconds in
                            Text(formatDuration(seconds)).tag(seconds)
                        }
                    }
                    .disabled(!keyboard.backlightEnabled)
                    Toggle("Battery saving", isOn: Binding(
                        get: { keyboard.batterySaving },
                        set: { saving in setKeyboard(keyboard, batterySaving: saving) }
                    ))
                    .disabled(!keyboard.backlightEnabled)
                }
                }
                SettingsSection(title: "Keys", footer: "When on, press Fn for the media functions printed on the keys.") {
                    Toggle("Use F1–F12 as standard function keys", isOn: Binding(
                        get: { keyboard.fnInversion ?? false },
                        set: { standard in Task { await engine.setMxKeyboardFnInversion(standardFn: standard) } }
                    ))
                }
                if keyboard.keys.contains(where: \.divertable) {
                    SettingsSection(title: "Key Remapping", footer: "Click a key to choose its action. Only this keyboard's keys change; the Easy-Switch keys can't be remapped. Quit Logi Options+ so it doesn't handle the same keys.") {
                        KeyRowPicker(
                            keys: keyboard.keys.map { key in
                                KeyCapInfo(id: Int(key.position), label: "F\(key.position)",
                                           systemImage: Self.keySymbol(taskId: key.taskId), isEnabled: key.divertable)
                            },
                            action: { (keyboard.keyActions[UInt8($0)] ?? .systemDefault).swiftAction },
                            onSelect: { position, action in
                                Task { await engine.setMxKeyboardKeyAction(position: UInt8(position), action: CoreButtonAction(swift: action)) }
                            }
                        )
                    }
                } else if keyboard.keys.isEmpty {
                    // The keys haven't been read yet: offer the plain list.
                    SettingsSection(title: "Key Remapping", footer: "Only this keyboard's keys change.") {
                        ForEach(1...12, id: \.self) { position in
                            let current = keyboard.keyActions[UInt8(position)] ?? .systemDefault
                            ActionPicker(title: "F\(position)", selection: Binding(
                                get: { current.swiftAction },
                                set: { action in
                                    Task { await engine.setMxKeyboardKeyAction(position: UInt8(position), action: CoreButtonAction(swift: action)) }
                                }
                            ))
                        }
                    }
                }
            }
        }
    }

    /// The symbol printed on a key, from its own function. Logitech task numbers, read from an
    /// MX Mechanical Mini for Mac and an MX Keys Mini.
    static func keySymbol(taskId: UInt16) -> String? {
        switch taskId {
        case 0x00AE: return "1.circle"           // Easy-Switch 1
        case 0x00AF: return "2.circle"
        case 0x00B0: return "3.circle"
        case 0x00C1: return "light.min"          // Backlight down
        case 0x00C2: return "light.max"          // Backlight up
        case 0x00D8: return "waveform.and.mic"   // Dictation
        case 0x00DD: return "face.smiling"       // Emoji
        case 0x00DF: return "camera.viewfinder"  // Screenshot
        case 0x00F1: return "mic.slash"          // Mute microphone
        case 0x00B1: return "magnifyingglass"    // Search
        case 0x00FD: return "playpause"          // Play / pause
        case 0x0004: return "playpause"          // Play / pause (MX Keys Mini)
        case 0x0003: return "speaker.slash"      // Mute
        case 0x0002: return "speaker.wave.1"     // Volume down
        case 0x0001: return "speaker.wave.3"     // Volume up
        default: return nil
        }
    }

    func setKeyboard(
        _ keyboard: CoreMxKeyboardState,
        enabled: Bool? = nil,
        automatic: Bool? = nil,
        batterySaving: Bool? = nil,
        level: UInt8? = nil,
        durationSeconds: UInt16? = nil,
        effect: CoreBacklightEffect? = nil
    ) {
        Task {
            await engine.setMxKeyboardBacklight(
                enabled: enabled ?? keyboard.backlightEnabled,
                autoBrightness: automatic ?? keyboard.automaticBrightness,
                batterySaving: batterySaving ?? keyboard.batterySaving,
                level: level ?? keyboard.backlightLevel,
                durationSeconds: durationSeconds ?? keyboard.durationSeconds,
                effect: effect ?? keyboard.backlightEffect
            )
        }
    }
}
