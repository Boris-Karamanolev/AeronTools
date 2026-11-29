import SwiftUI

// Razer and Satechi docks: ports, and Razer Chroma lighting.

extension AccessoriesSettingsTabView {
    var razerSettings: some View {
        Group {
            if let dock = engine.accessories?.razerDock {
                SettingsSection(title: "Ports", footer: "Thunderbolt devices take the first free Thunderbolt port, since macOS doesn't tell which one they're in.") {
                    CoreDockPortsDiagram(layout: dock.ports, showsEthernetSlot: true)
                }
                SettingsSection(title: "Lighting", footer: "Saved on the dock, so it keeps its Chroma underglow without the app.") {
                    if let lighting = pending(AccessorySettings.razerLighting) {
                        Picker("Effect", selection: engineBinding(
                            AccessorySettings.razerLighting,
                            get: { $0.mode ?? .off },
                            default: lighting.mode ?? .off
                        ) { $0.mode = $1 }) {
                            Text("Off").tag(CoreRazerMode.off)
                            Text("Static").tag(CoreRazerMode.staticColor)
                            Text("Breathing").tag(CoreRazerMode.breathing)
                            Text("Spectrum Cycling").tag(CoreRazerMode.spectrum)
                            Text("Wave").tag(CoreRazerMode.wave)
                        }
                        if lighting.mode == .staticColor {
                            razerColorPicker("Color", \.primary)
                        }
                        if lighting.mode == .breathing {
                            Picker("Colors", selection: engineBinding(
                                AccessorySettings.razerLighting, keyPath: \.breathing, default: lighting.breathing
                            )) {
                                Text("Single").tag(CoreBreathingStyle.single)
                                Text("Dual").tag(CoreBreathingStyle.dual)
                                Text("Random").tag(CoreBreathingStyle.random)
                            }
                            if lighting.breathing != .random {
                                razerColorPicker(lighting.breathing == .dual ? "First Color" : "Color", \.primary)
                            }
                            if lighting.breathing == .dual {
                                razerColorPicker("Second Color", \.secondary)
                            }
                        }
                        if lighting.mode == .wave {
                            Picker("Direction", selection: engineBinding(
                                AccessorySettings.razerLighting, keyPath: \.waveDirection, default: lighting.waveDirection
                            )) {
                                Text("Left → Right").tag(CoreWaveDirection.leftToRight)
                                Text("Right → Left").tag(CoreWaveDirection.rightToLeft)
                            }
                        }
                        if let mode = lighting.mode, mode != .off, let raw = dock.brightness {
                            LevelSlider(
                                title: "Brightness",
                                value: razerPercent(raw),
                                range: 0...100,
                                lowestLabel: "Off",
                                commitsWhileDragging: true
                            ) { percent in
                                // Brightness is sent on its own, without the lighting group.
                                Task { await engine.setRazerDockLighting(brightness: razerRaw(percent), lighting: nil) }
                            }
                        }
                    } else {
                        LabeledContent("Effect", value: "Not read")
                    }
                }
                if dock.serialNumber != nil || dock.firmware != nil {
                    SettingsSection(title: "About") {
                        if let serial = dock.serialNumber {
                            LabeledContent("Serial Number", value: serial)
                        }
                        if let firmware = dock.firmware {
                            LabeledContent("Lighting Firmware", value: firmware)
                        }
                    }
                }
            }
        }
    }

    func razerColorPicker(_ title: String, _ keyPath: WritableKeyPath<CoreRazerLighting, CoreRazerRgb>) -> some View {
        ColorPicker(title, selection: engineBinding(
            AccessorySettings.razerLighting,
            get: { (lighting: CoreRazerLighting) in Color(razer: lighting[keyPath: keyPath]) },
            default: Color.white
        ) { (lighting: inout CoreRazerLighting, color: Color) in
            lighting[keyPath: keyPath] = color.razerRgb
        }, supportsOpacity: false)
    }

    var satechiSettings: some View {
        Group {
            if let hub = engine.accessories?.satechiHub {
                SettingsSection(title: "Ports", footer: "Thunderbolt devices take the first free Thunderbolt port, since macOS doesn't tell which one they're in.") {
                    CoreDockPortsDiagram(layout: hub.ports, showsEthernetSlot: false)
                }
                if let serial = hub.ports.serialNumber {
                    SettingsSection(title: "About") {
                        LabeledContent("Serial Number", value: serial)
                    }
                }
            }
        }
    }
}
