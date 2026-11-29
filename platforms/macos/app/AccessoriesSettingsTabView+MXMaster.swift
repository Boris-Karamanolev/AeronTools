import SwiftUI

// MX Master: DPI, SmartShift, scrolling, buttons and gestures.

extension AccessoriesSettingsTabView {
    var mx: CoreMxMasterState? { engine.accessories?.mxMaster }

    var mxMasterSettings: some View {
        Group {
            if let mx {
                SettingsSection(title: "Performance", footer: "SmartShift switches the wheel to free-spin when you flick it.") {
                    DPIControl(
                        dpi: Int(mx.dpi),
                        presets: [800, 1200, 1600, 2400, 4000, 8000],
                        range: Int(mx.minDpi)...max(Int(mx.minDpi), Int(mx.maxDpi))
                    ) { dpi in
                        let snapped = snapDpi(dpi, min: Int(mx.minDpi), max: Int(mx.maxDpi), step: Int(mx.dpiStep))
                        Task { await engine.setMxMasterDpi(UInt16(snapped)) }
                    }
                    Picker("Wheel Mode", selection: Binding(
                        get: { mx.wheelMode },
                        set: { mode in Task { await engine.setMxMasterSmartShift(wheelMode: mode, smartShiftEnabled: mx.smartShiftEnabled, threshold: mx.smartShiftThreshold) } }
                    )) {
                        Text("Ratchet").tag(CoreWheelMode.ratchet)
                        Text("Free-spin").tag(CoreWheelMode.freeSpin)
                    }
                    Toggle("SmartShift", isOn: Binding(
                        get: { mx.smartShiftEnabled },
                        set: { enabled in Task { await engine.setMxMasterSmartShift(wheelMode: mx.wheelMode, smartShiftEnabled: enabled, threshold: mx.smartShiftThreshold) } }
                    ))
                    if mx.smartShiftEnabled && mx.wheelMode == .ratchet {
                        LevelSlider(title: "SmartShift Sensitivity", value: Int(mx.smartShiftThreshold), range: 1...50) { value in
                            Task { await engine.setMxMasterSmartShift(wheelMode: mx.wheelMode, smartShiftEnabled: true, threshold: UInt8(value)) }
                        }
                    }
                }
                SettingsSection(title: "Scrolling", footer: "Only this mouse is affected.") {
                    Toggle("Standard scroll direction", isOn: mxBinding(\.standardVerticalScroll))
                    Toggle("Smooth scrolling", isOn: mxBinding(\.smoothScrolling))
                    ValueSlider(title: "Scroll Speed", value: mxSpeed, range: 0.5...3.0, step: 0.25, format: { String(format: "%.2f×", $0) })
                }
                SettingsSection(title: "Thumbwheel") {
                    Picker("Action", selection: Binding(
                        get: { mx.options.thumbwheelAction },
                        set: { action in updateMx { $0.thumbwheelAction = action } }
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
                    buttonPicker("Middle", mx.options.middleButtonAction) { action in updateMx { $0.middleButtonAction = action } }
                    buttonPicker("Back", mx.options.backButtonAction) { action in updateMx { $0.backButtonAction = action } }
                    buttonPicker("Forward", mx.options.forwardButtonAction) { action in updateMx { $0.forwardButtonAction = action } }
                    buttonPicker("Gesture", mx.options.gestureButtonAction) { action in updateMx { $0.gestureButtonAction = action } }
                    buttonPicker("Mode Shift", mx.options.modeShiftButtonAction) { action in updateMx { $0.modeShiftButtonAction = action } }
                    buttonPicker("Haptic Panel", mx.options.hapticPanelButtonAction) { action in updateMx { $0.hapticPanelButtonAction = action } }
                }
                SettingsSection(title: "Gestures") {
                    Toggle("Hold-and-drag gestures", isOn: mxBinding(\.gesturesEnabled))
                    if mx.options.gesturesEnabled {
                        buttonPicker("Up", mx.options.gestureUpAction) { action in updateMx { $0.gestureUpAction = action } }
                        buttonPicker("Down", mx.options.gestureDownAction) { action in updateMx { $0.gestureDownAction = action } }
                        buttonPicker("Left", mx.options.gestureLeftAction) { action in updateMx { $0.gestureLeftAction = action } }
                        buttonPicker("Right", mx.options.gestureRightAction) { action in updateMx { $0.gestureRightAction = action } }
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
        Binding(
            get: { mx?.options.scrollSpeedMultiplier ?? 1 },
            set: { value in updateMx { $0.scrollSpeedMultiplier = value } }
        )
    }

    func mxBinding(_ keyPath: WritableKeyPath<CoreMxMasterOptions, Bool>) -> Binding<Bool> {
        Binding(
            get: { mx?.options[keyPath: keyPath] ?? false },
            set: { value in updateMx { $0[keyPath: keyPath] = value } }
        )
    }

    func updateMx(_ change: @escaping (inout CoreMxMasterOptions) -> Void) {
        guard var options = mx?.options else { return }
        change(&options)
        Task { await engine.setMxMasterOptions(options) }
    }
}
