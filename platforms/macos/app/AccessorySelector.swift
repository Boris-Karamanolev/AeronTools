import SwiftUI

// MARK: - Selector

struct AccessorySelector: View {
    let pages: [AccessoryPage]
    let selectedID: String
    let onSelect: (String) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(pages) { page in
                    Button {
                        onSelect(page.id)
                    } label: {
                        VStack(spacing: 6) {
                            Image(systemName: page.systemImage)
                                .font(.system(size: 20))
                                .foregroundStyle(page.id == selectedID ? Color.accentColor : Color.primary)
                                .frame(width: 60, height: 42)
                                .background(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .fill(page.id == selectedID ? Color.accentColor.opacity(0.15) : Color.primary.opacity(0.05))
                                )
                            HStack(spacing: 4) {
                                StatusDot(isActive: page.connected)
                                Text(page.title)
                                    .font(.system(size: 11, weight: page.id == selectedID ? .semibold : .regular))
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: 82)
                        }
                        .frame(width: 84)
                    }
                    .buttonStyle(.plain)
                    .opacity(page.connected ? 1 : 0.45)
                }
            }
            .padding(.vertical, 2)
        }
        .scrollIndicators(.never)
    }
}
