import SwiftUI

// MX Master: DPI, SmartShift, scrolling, buttons and gestures.

extension AccessoriesSettingsTabView {
    var mx: CoreMxMasterState? { engine.accessories?.mxMaster }

    var mxMasterSettings: some View {
        Group {
            if let mx,
               let options = pending(AccessorySettings.mxMasterOptions),
               let smartShift = pending(AccessorySettings.mxSmartShift) {
                SettingsSection(title: "Performance", footer: "SmartShift switches the wheel to free-spin when you flick it.") {
                    DPIControl(
                        dpi: Int(mx.dpi),
                        presets: [800, 1200, 1600, 2400, 4000, 8000],
                        range: Int(mx.minDpi)...max(Int(mx.minDpi), Int(mx.maxDpi))
                    ) { dpi in
                        let snapped = snapDpi(dpi, min: Int(mx.minDpi), max: Int(mx.maxDpi), step: Int(mx.dpiStep))
                        Task { await engine.setMxMasterDpi(UInt16(snapped)) }
                    }
                    Picker("Wheel Mode", selection: engineBinding(
                        AccessorySettings.mxSmartShift, keyPath: \.wheelMode, default: smartShift.wheelMode
                    )) {
                        Text("Ratchet").tag(CoreWheelMode.ratchet)
                        Text("Free-spin").tag(CoreWheelMode.freeSpin)
                    }
                    Toggle("SmartShift", isOn: engineBinding(
                        AccessorySettings.mxSmartShift, keyPath: \.enabled, default: smartShift.enabled
                    ))
                    if smartShift.enabled && smartShift.wheelMode == .ratchet {
                        LevelSlider(title: "SmartShift Sensitivity", value: Int(smartShift.threshold), range: 1...50) { value in
                            edit(AccessorySettings.mxSmartShift) {
                                $0.enabled = true
                                $0.threshold = UInt8(value)
                            }
                        }
                    }
                }
                SettingsSection(title: "Scrolling", footer: "Only this mouse is affected.") {
                    Toggle("Standard scroll direction", isOn: mxBinding(\.standardVerticalScroll))
                    Toggle("Smooth scrolling", isOn: mxBinding(\.smoothScrolling))
                    ValueSlider(title: "Scroll Speed", value: mxSpeed, range: 0.5...3.0, step: 0.25, format: { String(format: "%.2f×", $0) })
                }
                SettingsSection(title: "Thumbwheel") {
                    Picker("Action", selection: engineBinding(
                        AccessorySettings.mxMasterOptions, keyPath: \.thumbwheelAction, default: options.thumbwheelAction
                    )) {
                        Text("Horizontal Scroll").tag(CoreThumbwheelAction.horizontalScroll)
                        Text("Display Brightness").tag(CoreThumbwheelAction.displayBrightness)
                        Text("Display Volume").tag(CoreThumbwheelAction.displayVolume)
                        Text("Switch Spaces").tag(CoreThumbwheelAction.switchWorkspaces)
                        Text("Switch Tabs").tag(CoreThumbwheelAction.switchTabs)
                        Text("Zoom").tag(CoreThumbwheelAction.zoom)
                    }
                    Toggle("Invert direction", isOn: mxBinding(\.invertThumbwheel))
                }
                SettingsSection(title: "Buttons", footer: "System Default keeps the button's normal behavior.") {
                    mxButtonPicker("Middle", \.middleButtonAction)
                    mxButtonPicker("Back", \.backButtonAction)
                    mxButtonPicker("Forward", \.forwardButtonAction)
                    mxButtonPicker("Gesture", \.gestureButtonAction)
                    mxButtonPicker("Mode Shift", \.modeShiftButtonAction)
                    mxButtonPicker("Haptic Panel", \.hapticPanelButtonAction)
                }
                SettingsSection(title: "Gestures") {
                    Toggle("Hold-and-drag gestures", isOn: mxBinding(\.gesturesEnabled))
                    if options.gesturesEnabled {
                        mxButtonPicker("Up", \.gestureUpAction)
                        mxButtonPicker("Down", \.gestureDownAction)
                        mxButtonPicker("Left", \.gestureLeftAction)
                        mxButtonPicker("Right", \.gestureRightAction)
                    }
                }
                SettingsSection(
                    title: "Onboard Memory",
                    footer: "Saves buttons set to Back, Forward, or Ratchet / Free-Spin to the mouse so they keep working without Aeron Tools."
                ) {
                    Toggle("Save settings to the mouse", isOn: mxBinding(\.savesToMouse))
                }
            }
        }
    }

    var mxSpeed: Binding<Double> {
        engineBinding(AccessorySettings.mxMasterOptions, keyPath: \.scrollSpeedMultiplier, default: 1)
    }

    func mxBinding(_ keyPath: WritableKeyPath<CoreMxMasterOptions, Bool>) -> Binding<Bool> {
        engineBinding(AccessorySettings.mxMasterOptions, keyPath: keyPath, default: false)
    }

    func mxButtonPicker(_ title: String, _ keyPath: WritableKeyPath<CoreMxMasterOptions, CoreButtonAction>) -> some View {
        ActionPicker(
            title: title,
            selection: engineBinding(AccessorySettings.mxMasterOptions, keyPath: keyPath, default: .systemDefault),
            actions: CoreButtonAction.allCases
        )
    }
}
