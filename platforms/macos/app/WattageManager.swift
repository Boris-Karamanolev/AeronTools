import Foundation
import Observation

// MARK: - WattageSnapshot

public struct WattageSnapshot: Sendable {
    /// Real-time total system power load in Watts (e.g. 10.5 W).
    public let systemLoadWatts: Double?
    /// Real-time power delivered to the system from external power (e.g. 20.0 W from USB-C PD or MagSafe).
    public let inputWatts: Double?
    /// Rated wattage of the attached power adapter (e.g. 20W, 65W, 96W, 140W).
    public let adapterWatts: Int?
    /// Battery charge rate (positive, e.g. +8.2 W) or discharge rate (negative, e.g. -5.5 W).
    public let batteryWatts: Double?
    /// Current battery charge percentage (0-100).
    public let batteryLevel: Int
    /// Whether the battery is actively charging.
    public let isCharging: Bool
    /// Whether connected to AC power / external charger.
    public let isPluggedIn: Bool
    /// Current battery voltage in Volts.
    public let voltage: Double?
    /// Current battery amperage in Amperes.
    public let amperage: Double?
    /// Charge cycles used so far, and the number the battery is rated for.
    public let cycleCount: Int?
    public let designCycleCount: Int?
    /// Full-charge capacity relative to design capacity, as System Settings reports "Maximum Capacity".
    public let maximumCapacityPercent: Int?
}

// MARK: - WattageManager

/// Power draw and battery details, read by the engine. Polled only while something shows them: the open
/// popover or a menu bar stat.
@Observable
@MainActor
public final class WattageManager {
    public static let shared = WattageManager()

    public private(set) var currentSnapshot: WattageSnapshot?
    public private(set) var isMonitoring: Bool = false
    public private(set) var isSupported: Bool = true

    @ObservationIgnored private var poller: SensorPoller?

    private init() {}

    public func startMonitoring() {
        guard !isMonitoring else { return }
        isMonitoring = true
        poller = SensorPoller { [weak self] telemetry in
            self?.apply(telemetry.wattage)
        }
    }

    /// Stops polling immediately, so nothing runs while no readings are shown.
    public func stopMonitoring() {
        guard isMonitoring else { return }
        isMonitoring = false
        poller = nil
    }

    private func apply(_ wattage: CoreWattageSnapshot) {
        isSupported = wattage.supported
        currentSnapshot = WattageSnapshot(
            systemLoadWatts: wattage.systemLoadWatts,
            inputWatts: wattage.inputWatts,
            adapterWatts: wattage.adapterWatts.map(Int.init),
            batteryWatts: wattage.batteryWatts,
            batteryLevel: Int(wattage.batteryLevel ?? 0),
            isCharging: wattage.isCharging,
            isPluggedIn: wattage.isPluggedIn,
            voltage: wattage.voltage,
            amperage: wattage.amperage,
            cycleCount: wattage.cycleCount.map(Int.init),
            designCycleCount: wattage.designCycleCount.map(Int.init),
            maximumCapacityPercent: wattage.batteryHealthPercent.map(Int.init)
        )
    }
}
