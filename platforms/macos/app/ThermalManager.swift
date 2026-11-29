import Foundation
import Observation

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

// MARK: - ThermalManager

/// Temperatures and fans, read by the engine. Polled only while something shows them: the open popover or a
/// menu bar stat.
@Observable
@MainActor
public final class ThermalManager {
    public static let shared = ThermalManager()

    public private(set) var currentSnapshot: ThermalSnapshot?
    public private(set) var isMonitoring: Bool = false
    public private(set) var isSupported: Bool = true

    @ObservationIgnored private var poller: SensorPoller?

    private init() {}

    public func startMonitoring() {
        guard !isMonitoring else { return }
        isMonitoring = true
        poller = SensorPoller { [weak self] telemetry in
            self?.apply(telemetry.thermals)
        }
    }

    /// Stops polling immediately, so nothing runs while no readings are shown.
    public func stopMonitoring() {
        guard isMonitoring else { return }
        isMonitoring = false
        poller = nil
    }

    private func apply(_ thermals: CoreThermalSnapshot) {
        isSupported = thermals.supported
        currentSnapshot = ThermalSnapshot(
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

// MARK: - SensorPoller

/// Reads the engine's power and temperature telemetry on a slow timer while it exists. The engine caches a
/// reading briefly, so the wattage and thermal cards polling together cost one hardware read.
@MainActor
final class SensorPoller {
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
