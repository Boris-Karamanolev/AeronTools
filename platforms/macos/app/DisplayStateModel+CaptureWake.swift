import CoreGraphics

// While an app records from the Mac's own microphone or camera with the lid open, macOS lights the turned-off MacBook
// panel to show its privacy dot, and drives it half-configured, which makes the monitor tear. For that time the panel is turned properly on,
// still held black, at its lowest brightness (macOS draws the dot at the panel's brightness) and still reading as
// off, and the monitor stays the main display. Turning it off keeps the brightness saved before, which only a
// level above the lowest replaces.

extension DisplayStateModel {
    var isPanelAwakeForCapture: Bool { captureWakeMainDisplay != nil }

    func startWatchingCaptureActivity() {
        captureActivity = CaptureActivityObserver { _ in DisplayStateModel.shared.updateCaptureWake() }
        DisplayHardwareManager.shared.onLidChange = { DisplayStateModel.shared.updateCaptureWake() }
        updateCaptureWake()
    }

    /// macOS keeps its dot up a moment after the last recording stops, and for at least about 3.5 s after it
    /// appeared. Turned off under the dot, the panel leaves its area open to the pointer, so the dot is waited out.
    /// This also rides out an app letting go of the microphone for a moment.
    static let captureWakeEndDelay: Duration = .seconds(4)

    /// Wakes the panel while something records and the screen is meant to be off, and turns it off again after.
    func updateCaptureWake() {
        let recording = captureActivity?.isActive == true
        // A closed lid shows no dot, and turning the closed panel on would add a screen nobody can see.
        let lidOpen = !DisplayHardwareManager.shared.isLidClosed
        if recording && lidOpen && isBuiltinTurnedOff && canTurnOffBuiltin {
            captureWakeEndTask?.cancel()
            captureWakeEndTask = nil
            if !isPanelAwakeForCapture {
                wakePanelForCapture()
            }
        } else if isPanelAwakeForCapture && (!canTurnOffBuiltin || !lidOpen) {
            // The monitor is gone (the panel is the only screen left, so it comes back now), or the lid closed.
            endCaptureWake()
        } else if isPanelAwakeForCapture && captureWakeEndTask == nil {
            captureWakeEndTask = Task { @MainActor in
                try? await Task.sleep(for: Self.captureWakeEndDelay)
                guard !Task.isCancelled else { return }
                self.captureWakeEndTask = nil
                if self.captureActivity?.isActive != true {
                    self.endCaptureWake()
                }
            }
        }
        // macOS makes the panel the main display when it comes on; the monitor keeps the menu bar and Dock.
        if let main = captureWakeMainDisplay, CGMainDisplayID() != main {
            DisplayHardwareManager.shared.makeMainDisplay(main)
        }
    }

    private func wakePanelForCapture() {
        guard !isTransitioning, !screensAsleep else { return }
        captureWakeMainDisplay = CGMainDisplayID()
        guard SharedCoreEngine.shared.switchBuiltinDisplay(true) else {
            captureWakeMainDisplay = nil
            return
        }
        dlog("Built-in screen: on and black while the microphone or camera is in use")
        // Turning a display on resets the gamma tables, and the panel must not flash the desktop.
        DisplayHardwareManager.shared.reapplyGamma()
        if let panel = builtinDisplayID {
            DisplayHardwareManager.shared.setNativeBrightness(0, for: panel)
        }
    }

    private func endCaptureWake() {
        captureWakeEndTask?.cancel()
        captureWakeEndTask = nil
        captureWakeMainDisplay = nil
        if SharedCoreEngine.shared.switchBuiltinDisplay(false) {
            dlog("Built-in screen: off again, the microphone and camera are free")
        } else if let panel = builtinDisplayID {
            // Left on (the monitor is gone): it reads as on again, which lets go of the black.
            isBuiltinTurnedOff = !isDisplayActive(panel)
        }
    }
}
