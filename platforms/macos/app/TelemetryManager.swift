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

extension WattageSnapshot {
    init(_ wattage: CoreWattageSnapshot) {
        self.init(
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

// MARK: - ThermalSnapshot

public struct FanReading: Sendable, Identifiable {
    public let id: Int
    /// Current fan speed in RPM.
    public let rpm: Double
    /// Maximum rated speed of this fan.
    public let maxRPM: Double
    /// Whether the SMC reports the fan in forced (manual) mode rather than automatic.
    public let isManual: Bool

    /// Speed as a fraction of the fan's rated maximum (0...1).
    public var fraction: Double {
        guard maxRPM > 0 else { return 0 }
        return min(1, max(0, rpm / maxRPM))
    }
}

public struct ThermalSnapshot: Sendable {
    /// Average CPU die temperature in °C.
    public let cpuCelsius: Double?
    /// Average GPU die temperature in °C.
    public let gpuCelsius: Double?
    /// Battery temperature in °C (laptops only).
    public let batteryCelsius: Double?
    /// One entry per physical fan. Empty on fanless Macs (e.g. MacBook Air).
    public let fans: [FanReading]
    /// System-wide thermal pressure as reported by macOS.
    public let thermalState: ProcessInfo.ThermalState
}

extension ThermalSnapshot {
    init(_ thermals: CoreThermalSnapshot) {
        self.init(
            cpuCelsius: thermals.cpuCelsius,
            gpuCelsius: thermals.gpuCelsius,
            batteryCelsius: thermals.batteryCelsius,
            fans: thermals.fans.map {
                FanReading(id: Int($0.index), rpm: Double($0.rpm), maxRPM: Double($0.maxRpm ?? 0), isManual: $0.isManual)
            },
            thermalState: ProcessInfo.ThermalState(thermals.pressure)
        )
    }
}

private extension ProcessInfo.ThermalState {
    init(_ pressure: CoreThermalPressure) {
        switch pressure {
        case .nominal: self = .nominal
        case .fair: self = .fair
        case .serious: self = .serious
        case .critical: self = .critical
        }
    }
}

// MARK: - TelemetryManager

/// Power draw, battery details, temperatures and fans, read by the engine in one call. Polled only while
/// something shows them: the open popover or a menu bar stat.
@Observable
@MainActor
public final class TelemetryManager {
    public static let shared = TelemetryManager()

    public private(set) var wattage: WattageSnapshot?
    public private(set) var thermals: ThermalSnapshot?
    public private(set) var isWattageSupported: Bool = true
    public private(set) var isThermalsSupported: Bool = true

    @ObservationIgnored private var poller: SensorPoller?

    private init() {}

    /// Starts polling, or stops it immediately so nothing runs while no readings are shown.
    public func setMonitoring(_ isWanted: Bool) {
        guard isWanted != (poller != nil) else { return }
        poller = isWanted ? SensorPoller { [weak self] in self?.apply($0) } : nil
    }

    private func apply(_ telemetry: CoreTelemetry) {
        isWattageSupported = telemetry.wattage.supported
        wattage = WattageSnapshot(telemetry.wattage)
        isThermalsSupported = telemetry.thermals.supported
        thermals = ThermalSnapshot(telemetry.thermals)
    }
}

// MARK: - SensorPoller

/// Reads the engine's power and temperature telemetry on a slow timer while it exists.
@MainActor
private final class SensorPoller {
    /// The SMC refreshes about once a second; 5 s keeps the readings useful while waking the app far less often.
    static let interval: TimeInterval = 5.0
    /// How late a poll may run so macOS can group it with other wakeups.
    static let tolerance: TimeInterval = 1.0

    private var timer: Timer?
    private let onReading: @MainActor (CoreTelemetry) -> Void

    init(onReading: @escaping @MainActor (CoreTelemetry) -> Void) {
        self.onReading = onReading
        sample()
        // Scheduled on the main run loop, so each tick runs on the main actor directly.
        let timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.sample() }
        }
        timer.tolerance = Self.tolerance
        self.timer = timer
    }

    deinit {
        timer?.invalidate()
    }

    private func sample() {
        Task { [weak self] in
            guard let telemetry = await SharedCoreEngine.shared.telemetry() else { return }
            self?.onReading(telemetry)
        }
    }
}
