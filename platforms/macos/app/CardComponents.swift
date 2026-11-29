import SwiftUI

// MARK: - Shared Card Components

/// Building blocks the popover's cards share, so they all look the same: the card container, a header row
/// (icon, title, status line, trailing readout) and the accessories' battery badge.

extension View {
    /// The popover's standard card container.
    func cardStyle() -> some View {
        padding(11)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(Color(nsColor: .quaternaryLabelColor).opacity(0.15))
                    .overlay(
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5)
                    )
            )
    }
}

/// Tinted icon plate, title and a status line with a dot, then a trailing readout.
struct CardHeader<Trailing: View>: View {
    let systemImage: String
    let title: String
    let status: String
    /// Colours the icon and its plate.
    var tint: Color = .accentColor
    let dotColor: Color
    /// The plate is the tint at this opacity.
    var plateOpacity: Double = 0.18
    var dotSpacing: CGFloat = 4
    /// Smallest gap kept before the trailing readout; nil is the system's default spacer length.
    var minimumGap: CGFloat?
    @ViewBuilder let trailing: () -> Trailing

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: systemImage)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(tint)
                .frame(width: 30, height: 30)
                .background(tint.opacity(plateOpacity), in: Circle())

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)

                HStack(spacing: dotSpacing) {
                    Circle()
                        .fill(dotColor)
                        .frame(width: 5, height: 5)
                    Text(status)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: minimumGap)

            trailing()
        }
    }
}

extension CardHeader where Trailing == AccessoryBatteryBadge? {
    /// An accessory's header: green dot while the device is answering, grey while it sleeps, and the standard
    /// battery badge, shown only when the device reports a level.
    init(systemImage: String, name: String, status: String, isOnline: Bool, batteryPercent: Int?, isCharging: Bool) {
        self.init(systemImage: systemImage, title: name, status: status,
                  dotColor: isOnline ? .green : .secondary, minimumGap: 0) {
            batteryPercent.map { AccessoryBatteryBadge(percent: $0, isCharging: isCharging) }
        }
    }
}

/// The large figure at a card's trailing edge, with its unit and a caption underneath.
struct CardReadout: View {
    let value: String
    let unit: String
    let caption: String

    var body: some View {
        VStack(alignment: .trailing, spacing: 1) {
            HStack(alignment: .firstTextBaseline, spacing: 1.5) {
                Text(value)
                    .font(.system(size: 18, weight: .bold, design: .rounded))
                Text(unit)
                    .font(.system(size: 11, weight: .semibold, design: .rounded))
                    .foregroundStyle(.secondary)
            }
            Text(caption)
                .font(.system(size: 9, weight: .medium))
                .foregroundStyle(.tertiary)
        }
    }
}

/// Battery level as a system battery symbol plus percentage; orange when low and not charging.
struct AccessoryBatteryBadge: View {
    let percent: Int
    let isCharging: Bool

    var body: some View {
        Label {
            Text("\(percent)%")
                .font(.system(size: 12, weight: .medium, design: .rounded))
                .monospacedDigit()
        } icon: {
            Image(systemName: isCharging ? "battery.100percent.bolt" : symbol)
        }
        .foregroundStyle(percent <= 15 && !isCharging ? Color.orange : Color.primary)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(isCharging ? "Battery \(percent) percent, charging" : "Battery \(percent) percent")
    }

    private var symbol: String {
        switch percent {
        case ..<13: return "battery.0percent"
        case ..<38: return "battery.25percent"
        case ..<63: return "battery.50percent"
        case ..<88: return "battery.75percent"
        default: return "battery.100percent"
        }
    }
}
