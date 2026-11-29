import SwiftUI

// MARK: - WattageCardView (macOS Native Popover Style)

struct WattageCardView: View {
    private var telemetry: TelemetryManager { .shared }
    private var prefs: AppPreferencesStore { .shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if telemetry.isWattageSupported {
                if let snapshot = telemetry.wattage {
                    let tint: Color = snapshot.isPluggedIn ? .green : .orange

                    CardHeader(
                        systemImage: snapshot.isPluggedIn ? "bolt.fill" : "battery.75",
                        title: "Power & Battery",
                        status: snapshot.isPluggedIn ? "Power Adapter" : "Battery Power",
                        tint: tint,
                        dotColor: tint
                    ) {
                        CardReadout(value: String(format: "%.1f", snapshot.systemLoadWatts ?? 0), unit: "W", caption: "System Draw")
                    }

                    // Native Power / Battery Gauge Track
                    powerGaugeView(for: snapshot)

                    Divider()
                        .opacity(0.35)

                    // Control Center Detail Rows
                    VStack(spacing: 6) {
                        // External Power Supply Row
                        if snapshot.isPluggedIn {
                            HStack(spacing: 8) {
                                Image(systemName: "powerplug.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 14)

                                Text(snapshot.adapterWatts.map { "\($0)W USB-C Charger" } ?? "Power Adapter")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)

                                Spacer()

                                if let inW = snapshot.inputWatts {
                                    Text(String(format: "%.1f W In", inW))
                                        .font(.system(size: 11, weight: .medium, design: .rounded))
                                        .foregroundStyle(.primary)
                                } else if let adW = snapshot.adapterWatts {
                                    Text("\(adW) W Rating")
                                        .font(.system(size: 11, weight: .medium, design: .rounded))
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }

                        // Battery Status Row
                        HStack(spacing: 8) {
                            Image(systemName: snapshot.isCharging ? "bolt.badge.automatic.fill" : "battery.100")
                                .font(.system(size: 11))
                                .foregroundStyle(snapshot.isCharging ? Color.green : Color.secondary)
                                .frame(width: 14)

                            Text(snapshot.isCharging ? "Battery Charging (\(snapshot.batteryPercent)%)" : "Battery Level (\(snapshot.batteryPercent)%)")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)

                            Spacer()

                            if let bw = snapshot.batteryWatts {
                                if snapshot.isCharging {
                                    Text("+\(String(format: "%.1f", abs(bw))) W")
                                        .font(.system(size: 11, weight: .semibold, design: .rounded))
                                        .foregroundStyle(.green)
                                } else {
                                    Text("-\(String(format: "%.1f", abs(bw))) W")
                                        .font(.system(size: 11, weight: .medium, design: .rounded))
                                        .foregroundStyle(.secondary)
                                }
                            } else {
                                Text("\(snapshot.batteryPercent)%")
                                    .font(.system(size: 11, weight: .medium, design: .rounded))
                                    .foregroundStyle(.secondary)
                            }
                        }

                        // Hardware Electrical Potential Row
                        if let v = snapshot.voltage {
                            HStack(spacing: 8) {
                                Image(systemName: "gauge.with.needle")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 14)

                                Text("Telemetry")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)

                                Spacer()

                                Text(telemetryString(for: snapshot, voltage: v))
                                    .font(.system(size: 10, design: .monospaced))
                                    .foregroundStyle(.tertiary)
                            }
                        }

                        // Battery Health Row
                        if prefs.values.showBatteryHealth, let health = healthString(for: snapshot) {
                            HStack(spacing: 8) {
                                Image(systemName: "heart.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 14)

                                Text("Battery Health")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)

                                Spacer()

                                Text(health)
                                    .font(.system(size: 11, weight: .medium, design: .rounded))
                                    .foregroundStyle((snapshot.batteryHealthPercent ?? 100) < 80 ? Color.orange : Color.primary)
                            }
                        }
                    }
                } else {
                    HStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.small)
                        Text("Reading power telemetry…")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 4)
                }
            } else {
                HStack(spacing: 8) {
                    Image(systemName: "bolt.slash")
                        .foregroundStyle(.secondary)
                        .font(.system(size: 13))
                    Text("Wattage metering is unavailable on this hardware.")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 4)
            }
        }
        .cardStyle()
    }

    @ViewBuilder
    private func powerGaugeView(for snapshot: CoreWattageSnapshot) -> some View {
        if snapshot.isPluggedIn, let adapter = snapshot.adapterWatts, adapter > 0 {
            let load = snapshot.systemLoadWatts ?? 0
            let ratio = min(1.0, max(0.0, load / Double(adapter)))
            VStack(spacing: 4) {
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(Color.primary.opacity(0.08))
                            .frame(height: 7)

                        Capsule()
                            .fill(ratio > 0.85 ? Color.orange : Color.green)
                            .frame(width: max(7, geo.size.width * CGFloat(ratio)), height: 7)
                    }
                }
                .frame(height: 7)

                HStack {
                    Text("\(String(format: "%.1f", load))W of \(adapter)W capacity")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Text("\(Int(ratio * 100))%")
                        .font(.system(size: 10, weight: .semibold, design: .monospaced))
                        .foregroundStyle(.secondary)
                }
            }
        } else {
            let levelRatio = min(1.0, max(0.0, Double(snapshot.batteryPercent) / 100.0))
            VStack(spacing: 4) {
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(Color.primary.opacity(0.08))
                            .frame(height: 7)

                        Capsule()
                            .fill(levelRatio < 0.2 ? Color.red : Color.green)
                            .frame(width: max(7, geo.size.width * CGFloat(levelRatio)), height: 7)
                    }
                }
                .frame(height: 7)

                HStack {
                    Text("Battery Reserve")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Text("\(snapshot.batteryPercent)%")
                        .font(.system(size: 10, weight: .semibold, design: .monospaced))
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func healthString(for snapshot: CoreWattageSnapshot) -> String? {
        var parts: [String] = []
        if let percent = snapshot.batteryHealthPercent {
            parts.append("\(percent)%")
        }
        if let cycles = snapshot.cycleCount {
            if let rated = snapshot.designCycleCount, rated > 0 {
                parts.append("\(cycles)/\(rated) cycles")
            } else {
                parts.append("\(cycles) cycles")
            }
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private func telemetryString(for snapshot: CoreWattageSnapshot, voltage: Double) -> String {
        if let amp = snapshot.amperage {
            return String(format: "%.1fV • %.2fA", voltage, abs(amp))
        }
        return String(format: "%.1fV", voltage)
    }
}
