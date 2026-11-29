import SwiftUI
import CoreGraphics
import AppKit
import Observation

// Brightness, volume and mute, media keys, inputs and display modes.

extension DisplayStateModel {
    // MARK: - Media Keys

    /// Brightness keys act on the external display under the pointer; volume keys act on the monitor that is
    /// the current sound output. The HUD is shown on the display under the pointer.
    /// Returns false when the key should fall through to macOS (built-in display, or sound not going to a monitor).
    public func handleMediaKey(_ key: MediaKey, on pointerDisplayID: CGDirectDisplayID) -> Bool {
        let step: Float = 1.0 / 16.0

        switch key {
        case .brightnessUp, .brightnessDown:
            guard let display = externalDisplays.first(where: { $0.id == pointerDisplayID }) else { return false }
            let isUp = key == .brightnessUp
            let level = max(0, min(1, display.brightness + (isUp ? step : -step)))
            updateBrightness(for: display.id, level: level)
            OSDController.shared.show(.brightness, level: level, title: display.name, on: pointerDisplayID)
            return true

        case .volumeUp, .volumeDown, .mute:
            guard let display = externalDisplays.first(where: {
                DisplayHardwareManager.shared.isDefaultOutput(monitorName: $0.name)
            }) else {
                return false
            }
            if key == .mute {
                toggleMonitorMuted(for: display.id)
            } else {
                if display.isMuted {
                    toggleMonitorMuted(for: display.id)
                }
                let delta = key == .volumeUp ? step : -step
                updateVolume(for: display.id, level: max(0, min(1, display.volume + delta)))
            }
            if let updated = externalDisplays.first(where: { $0.id == display.id }) {
                OSDController.shared.show(updated.isMuted ? .muted : .volume, level: updated.volume,
                                          title: updated.name, on: pointerDisplayID)
            }
            return true
        }
    }

    // MARK: - External Controls

    static func engineDisplayID(_ id: CGDirectDisplayID) -> String {
        "cg-\(id)"
    }

    public func updateBrightness(for displayID: CGDirectDisplayID, level: Float) {
        guard let display = externalDisplays.first(where: { $0.id == displayID }) else { return }
        let clamped = max(0, min(1, level))
        mutateDisplay(displayID) { $0.brightness = clamped }
        MonitorSettingsStore.shared.update(display.settingsKey) { $0.brightness = clamped }
        if display.hasHardwareControl {
            let engineID = Self.engineDisplayID(displayID)
            Task { await SharedCoreEngine.shared.setDisplayBrightness(displayId: engineID, level: clamped) }
        } else {
            applyGamma(for: displayID)
        }
    }

    func applyGamma(for displayID: CGDirectDisplayID) {
        guard let display = externalDisplays.first(where: { $0.id == displayID }) else { return }
        applyGamma(for: display)
    }

    /// Monitors without hardware control are dimmed in software. Gamma stays neutral on the rest, which also
    /// undoes dimming left over from older builds.
    func applyGamma(for display: ExternalDisplayInfo) {
        // Keep a floor so 0% brightness never turns the screen fully black.
        let factor: Float = display.hasHardwareControl ? 1 : 0.15 + 0.85 * display.brightness
        DisplayHardwareManager.shared.setGammaFactor(factor, for: display.id)
    }

    public func updateVolume(for displayID: CGDirectDisplayID, level: Float) {
        guard let display = externalDisplays.first(where: { $0.id == displayID }) else { return }
        let clamped = max(0, min(1, level))
        mutateDisplay(displayID) { $0.volume = clamped }
        MonitorSettingsStore.shared.update(display.settingsKey) { $0.volume = clamped }
        let engineID = Self.engineDisplayID(displayID)
        Task { await SharedCoreEngine.shared.setDisplayVolume(displayId: engineID, level: clamped) }
    }

    public func toggleMonitorMuted(for displayID: CGDirectDisplayID) {
        guard let display = externalDisplays.first(where: { $0.id == displayID }) else { return }
        setMonitorMuted(!display.isMuted, for: displayID)
    }

    func setMonitorMuted(_ isMuted: Bool, for displayID: CGDirectDisplayID) {
        guard let display = externalDisplays.first(where: { $0.id == displayID }) else { return }
        mutateDisplay(displayID) { $0.isMuted = isMuted }
        MonitorSettingsStore.shared.update(display.settingsKey) { $0.isMuted = isMuted }
        let engineID = Self.engineDisplayID(displayID)
        Task { await SharedCoreEngine.shared.setDisplayMuted(displayId: engineID, muted: isMuted) }
    }

    // MARK: - Input Sources

    /// Inputs to offer: what the monitor reported, else the common ones.
    public func inputChoices(for display: ExternalDisplayInfo) -> [UInt8] {
        var choices = display.inputSources.isEmpty ? [UInt8](ddcCommonInputSources()) : display.inputSources
        if let current = display.currentInput, !choices.contains(current) {
            choices.insert(current, at: 0)
        }
        return choices
    }

    /// Switching away from this Mac makes the monitor disconnect, which the usual unplug handling covers.
    public func selectInput(_ code: UInt8, for displayID: CGDirectDisplayID) {
        mutateDisplay(displayID) { $0.currentInput = code }
        let engineID = Self.engineDisplayID(displayID)
        Task { await SharedCoreEngine.shared.setDisplayInput(displayId: engineID, inputCode: code) }
    }

    public func refreshInputSource(for displayID: CGDirectDisplayID) async {
        let engineID = Self.engineDisplayID(displayID)
        guard let reading = await SharedCoreEngine.shared.readDisplayValue(DDCVCP.inputSource, from: engineID) else { return }
        // Some monitors report the input in the high byte.
        let code = UInt8(truncatingIfNeeded: reading.current & 0xFF == 0 ? reading.current >> 8 : reading.current)
        mutateDisplay(displayID) { $0.currentInput = code }
    }

    /// Reads the capabilities string once per monitor and caches the input list.
    public func loadInputSources(for displayID: CGDirectDisplayID) async {
        guard let display = externalDisplays.first(where: { $0.id == displayID }),
              let sources = await SharedCoreEngine.shared.displayInputSources(Self.engineDisplayID(displayID)) else { return }
        MonitorSettingsStore.shared.update(display.settingsKey) { $0.inputSources = sources }
        mutateDisplay(displayID) { $0.inputSources = sources }
    }

    // MARK: - Display Modes

    public func displayModes(for displayID: CGDirectDisplayID) -> (options: [DisplayModeOption], currentID: Int32?) {
        DisplayHardwareManager.shared.displayModes(for: displayID)
    }

    public func setDisplayMode(_ modeID: Int32, for displayID: CGDirectDisplayID) {
        DisplayHardwareManager.shared.setDisplayMode(modeID, for: displayID)
    }

    /// The built-in panel, when it's on, for the resolution picker.
    public var activeBuiltinDisplayID: CGDirectDisplayID? {
        guard let bID = builtinDisplayID, !isBuiltinTurnedOff else { return nil }
        return bID
    }
}
