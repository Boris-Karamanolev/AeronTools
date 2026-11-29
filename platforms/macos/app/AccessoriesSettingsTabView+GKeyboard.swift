import SwiftUI

// Logitech G515 TKL: brightness and lighting.

extension AccessoriesSettingsTabView {
    var gKeyboardSettings: some View {
        Group {
            if let keyboard = engine.snapshot?.accessories.logitechGKeyboard {
                SettingsSection(title: "Lighting", footer: "Quit G HUB so it doesn't overwrite onboard effects.") {
                    if !keyboard.supportedEffects.isEmpty {
                        Picker("Effect", selection: Binding(
                            get: { keyboard.lighting.effect },
                            set: { effect in
                                var lighting = keyboard.lighting
                                lighting.effect = effect
                                Task { await engine.setGKeyboardLighting(brightness: keyboard.brightness, lighting: lighting) }
                            }
                        )) {
                            ForEach(keyboard.supportedEffects, id: \.self) { effect in
                                Text(effect.title).tag(effect)
                            }
                        }
                    }
                    if keyboard.lighting.effect.usesColor {
                        ColorPicker("Color", selection: Binding(
                            get: { Color(rgb: keyboard.lighting.color) },
                            set: { color in
                                var lighting = keyboard.lighting
                                lighting.color = color.rgbColor
                                Task { await engine.setGKeyboardLighting(brightness: keyboard.brightness, lighting: lighting) }
                            }
                        ), supportsOpacity: false)
                    }
                    if keyboard.lighting.effect.usesSpeed {
                        LevelSlider(title: "Speed", value: Int(keyboard.lighting.speed), range: 1...10) { speed in
                            var lighting = keyboard.lighting
                            lighting.speed = UInt8(speed)
                            Task { await engine.setGKeyboardLighting(brightness: keyboard.brightness, lighting: lighting) }
                        }
                    }
                    LevelSlider(
                        title: "Brightness",
                        value: Int(keyboard.brightness),
                        range: 0...Int(max(1, keyboard.maxBrightness)),
                        lowestLabel: "Off",
                        commitsWhileDragging: true
                    ) { value in
                        Task { await engine.setGKeyboardLighting(brightness: UInt16(value), lighting: keyboard.lighting) }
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
