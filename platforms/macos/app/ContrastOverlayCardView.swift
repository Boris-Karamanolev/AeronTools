import SwiftUI

// MARK: - ContrastOverlayCardView

struct ContrastOverlayCardView: View {
    @Bindable var manager = ContrastOverlayManager.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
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

            // Strength, styled like the tones above but quieter.
            HStack(spacing: 4) {
                ForEach(ContrastOverlayStrength.allCases) { strength in
                    let isSelected = manager.strength == strength
                    Button {
                        manager.strength = strength
                    } label: {
                        Text(strength.title)
                            .font(.system(size: 9.5, weight: isSelected ? .semibold : .medium))
                            .foregroundStyle(isSelected ? .primary : .secondary)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 3)
                            .background(
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(isSelected ? Color.primary.opacity(0.1) : Color.clear)
                            )
                            .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .help("\(strength.title): \(manager.tone.percentText(at: strength))")
                }
            }
        }
        .cardStyle()
    }
}
