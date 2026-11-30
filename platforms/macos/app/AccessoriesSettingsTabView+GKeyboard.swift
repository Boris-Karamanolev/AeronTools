import SwiftUI

// Logitech G515 TKL: brightness and lighting.

extension AccessoriesSettingsTabView {
    var gKeyboardSettings: some View {
        Group {
            if let keyboard = engine.accessories?.logitechGKeyboard,
               let settings = pending(AccessorySettings.gKeyboardLighting) {
                // No effects: the keyboard's onboard profile keeps the lighting, and only brightness
                // is the app's to set.
                let offersEffects = !keyboard.supportedEffects.isEmpty
                SettingsSection(
                    title: "Lighting",
                    footer: offersEffects
                        ? "Quit G HUB so it doesn't overwrite onboard effects."
                        : "Lighting effects on this keyboard are controlled by its onboard profile."
                ) {
                    if offersEffects {
                        Picker("Effect", selection: engineBinding(
                            AccessorySettings.gKeyboardLighting, keyPath: \.lighting.effect, default: settings.lighting.effect
                        )) {
                            ForEach(keyboard.supportedEffects, id: \.self) { effect in
                                Text(effect.title).tag(effect)
                            }
                        }
                        if settings.lighting.effect.usesColor {
                            ColorPicker("Color", selection: engineBinding(
                                AccessorySettings.gKeyboardLighting,
                                get: { Color(rgb: $0.lighting.color) },
                                default: Color(rgb: settings.lighting.color)
                            ) { $0.lighting.color = $1.rgbColor }, supportsOpacity: false)
                        }
                        if settings.lighting.effect.usesSpeed {
                            LevelSlider(title: "Speed", value: Int(settings.lighting.speed), range: 1...10) { speed in
                                edit(AccessorySettings.gKeyboardLighting) { $0.lighting.speed = UInt8(speed) }
                            }
                        }
                    }
                    LevelSlider(
                        title: "Brightness",
                        value: Int(settings.brightness),
                        range: 0...Int(max(1, keyboard.maxBrightness)),
                        lowestLabel: "Off",
                        commitsWhileDragging: true
                    ) { value in
                        edit(AccessorySettings.gKeyboardLighting) { $0.brightness = UInt16(value) }
                    }
                }
                SettingsSection(title: "Game Mode", footer: "Switch game mode with the game mode key on the keyboard.") {
                    LabeledContent("Keyboard Game Mode") {
                        HStack(spacing: 6) {
                            StatusDot(isActive: keyboard.gameModeOn)
                            Text(keyboard.gameModeOn ? "On" : "Off")
                        }
                    }
                }
            }
        }
    }
}
