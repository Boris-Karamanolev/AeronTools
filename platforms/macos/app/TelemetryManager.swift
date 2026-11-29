import Foundation
import Observation

// MARK: - Readings

nonisolated extension CoreWattageSnapshot {
    /// Battery charge, 0–100. A Mac without a battery reads 0.
    var batteryPercent: Int { Int(batteryLevel ?? 0) }
}

nonisolated extension CoreFanReading: Identifiable {
    public var id: UInt32 { index }

    /// Speed as a fraction of the fan's rated maximum (0...1). 0 when the maximum is unknown.
    var fraction: Double {
        guard let maxRpm, maxRpm > 0 else { return 0 }
        return min(1, Double(rpm) / Double(maxRpm))
    }
}

// MARK: - TelemetryManager

/// Power draw, battery details, temperatures and fans, read by the engine in one call. Polled only while
/// something shows them: the open popover or a menu bar stat.
@Observable
@MainActor
public final class TelemetryManager {
    public static let shared = TelemetryManager()

    /// Nil until the first reading arrives.
    public private(set) var wattage: CoreWattageSnapshot?
    public private(set) var thermals: CoreThermalSnapshot?

    public var isWattageSupported: Bool { wattage?.supported ?? true }
    public var isThermalsSupported: Bool { thermals?.supported ?? true }

    @ObservationIgnored private var poller: SensorPoller?

    private init() {}

    /// Starts polling, or stops it immediately so nothing runs while no readings are shown.
    public func setMonitoring(_ isWanted: Bool) {
        guard isWanted != (poller != nil) else { return }
        poller = isWanted ? SensorPoller { [weak self] in self?.apply($0) } : nil
    }

    private func apply(_ telemetry: CoreTelemetry) {
        wattage = telemetry.wattage
        thermals = telemetry.thermals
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
