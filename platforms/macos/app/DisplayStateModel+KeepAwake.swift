import SwiftUI
import CoreGraphics
import AppKit
import Observation

// Keep-awake, which the engine decides; this side feeds it and shows its state.

extension DisplayStateModel {
    // MARK: - Caffeine

    public func toggleCaffeine() {
        SharedCoreEngine.shared.toggleKeepAwake()
    }

    /// Pass nil to stay awake until turned off.
    public func startCaffeine(for duration: TimeInterval?) {
        SharedCoreEngine.shared.setKeepAwake(true, for: duration)
    }

    /// Reports what the keep-awake rules depend on. Called whenever one may have changed: displays,
    /// the power source, or wireless streaming.
    func updateCaffeine() {
        SharedCoreEngine.shared.setKeepAwakeConditions(
            externalDisplayConnected: hasExternalDisplays,
            onPowerAdapter: PowerSource.isOnACPower,
            wirelessDisplayStreaming: WirelessDisplayManager.shared.isStreaming
        )
    }
}
