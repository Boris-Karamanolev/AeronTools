import SwiftUI

// MARK: - ContrastOverlayCardView

struct ContrastOverlayCardView: View {
    @Bindable var manager = ContrastOverlayManager.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            CardHeader(
                systemImage: manager.isEnabled ? "eye.fill" : "eye",
                title: "Contrast Comfort",
                status: manager.statusText,
                tint: manager.isEnabled ? .teal : .secondary,
                dotColor: manager.isEnabled ? .teal : .secondary,
                plateOpacity: manager.isEnabled ? 0.18 : 0.14,
                dotSpacing: 5
            ) {
                Toggle("Enable Contrast Comfort", isOn: $manager.isEnabled)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
            }

            if manager.isEnabled {
                Divider()
                    .opacity(0.35)

                // Tone preset selector
                HStack(spacing: 4) {
                    ForEach(ContrastOverlayTone.allCases) { preset in
                        let isSelected = manager.tone == preset
                        Button {
                            manager.tone = preset
                        } label: {
                            VStack(spacing: 3) {
                                Circle()
                                    .fill(preset.swatchColor)
                                    .overlay(
                                        Circle()
                                            .strokeBorder(Color.primary.opacity(0.25), lineWidth: 0.75)
                                    )
                                    .frame(width: 14, height: 14)

                                Text(preset.shortTitle)
                                    .font(.system(size: 9.5, weight: isSelected ? .semibold : .medium))
                                    .foregroundStyle(isSelected ? .primary : .secondary)
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 5)
                            .background(
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .fill(isSelected ? Color.teal.opacity(0.18) : Color.clear)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                                            .strokeBorder(
                                                isSelected ? Color.teal.opacity(0.7) : Color.primary.opacity(0.08),
                                                lineWidth: isSelected ? 1 : 0.5
                                            )
                                    )
                            )
                            .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                        }
                        .buttonStyle(.plain)
                        .help("\(preset.title): \(preset.subtitle)")
                    }
                }

                // Strength slider matching MonitorLevelControls alignment
                HStack(spacing: 8) {
                    Image(systemName: "circle.lefthalf.filled")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(width: 14)

                    Slider(
                        value: $manager.intensity,
                        in: ContrastOverlaySettings.minimumIntensity...ContrastOverlaySettings.maximumIntensity
                    )
                    .controlSize(.regular)

                    Text("\(manager.intensityPercent)%")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .frame(width: 36, alignment: .trailing)
                }
            }
        }
        .cardStyle()
    }
}
