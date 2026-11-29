import SwiftUI

// Razer and Satechi docks: ports, and Razer Chroma lighting.

extension AccessoriesSettingsTabView {
    var razerSettings: some View {
        Group {
            if let dock = engine.snapshot?.accessories.razerDock {
                SettingsSection(title: "Ports", footer: "Thunderbolt devices take the first free Thunderbolt port, since macOS doesn't tell which one they're in.") {
                    CoreDockPortsDiagram(layout: dock.ports, showsEthernetSlot: true)
                }
                SettingsSection(title: "Lighting", footer: "Saved on the dock, so it keeps its Chroma underglow without the app.") {
                    if let lighting = dock.lighting {
                        Picker("Effect", selection: Binding(
                            get: { lighting.mode ?? .off },
                            set: { mode in
                                var next = lighting
                                next.mode = mode
                                setRazer(lighting: next)
                            }
                        )) {
                            Text("Off").tag(CoreRazerMode.off)
                            Text("Static").tag(CoreRazerMode.staticColor)
                            Text("Breathing").tag(CoreRazerMode.breathing)
                            Text("Spectrum Cycling").tag(CoreRazerMode.spectrum)
                            Text("Wave").tag(CoreRazerMode.wave)
                        }
                        if lighting.mode == .staticColor {
                            razerColorPicker("Color", lighting: lighting, primary: true)
                        }
                        if lighting.mode == .breathing {
                            Picker("Colors", selection: Binding(
                                get: { lighting.breathing },
                                set: { style in
                                    var next = lighting
                                    next.breathing = style
                                    setRazer(lighting: next)
                                }
                            )) {
                                Text("Single").tag(CoreBreathingStyle.single)
                                Text("Dual").tag(CoreBreathingStyle.dual)
                                Text("Random").tag(CoreBreathingStyle.random)
                            }
                            if lighting.breathing != .random {
                                razerColorPicker(lighting.breathing == .dual ? "First Color" : "Color", lighting: lighting, primary: true)
                            }
                            if lighting.breathing == .dual {
                                razerColorPicker("Second Color", lighting: lighting, primary: false)
                            }
                        }
                        if lighting.mode == .wave {
                            Picker("Direction", selection: Binding(
                                get: { lighting.waveDirection },
                                set: { direction in
                                    var next = lighting
                                    next.waveDirection = direction
                                    setRazer(lighting: next)
                                }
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
                                setRazer(brightness: razerRaw(percent), lighting: nil)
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

    func razerColorPicker(_ title: String, lighting: CoreRazerLighting, primary: Bool) -> some View {
        ColorPicker(title, selection: Binding(
            get: { Color(razer: primary ? lighting.primary : lighting.secondary) },
            set: { color in
                var next = lighting
                if primary {
                    next.primary = color.razerRgb
                } else {
                    next.secondary = color.razerRgb
                }
                setRazer(lighting: next)
            }
        ), supportsOpacity: false)
    }

    func setRazer(brightness: UInt8? = nil, lighting: CoreRazerLighting? = nil) {
        Task { await engine.setRazerDockLighting(brightness: brightness, lighting: lighting) }
    }

    var satechiSettings: some View {
        Group {
            if let hub = engine.snapshot?.accessories.satechiHub {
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
