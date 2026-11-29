import SwiftUI

// MARK: - WirelessDisplayCardView

struct WirelessDisplayCardView: View {
    @Bindable var wireless = WirelessDisplayManager.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            CardHeader(
                systemImage: "tv.and.mediabox",
                title: "Wireless Display",
                status: statusSubtitle,
                tint: wireless.isStreaming ? .green : .accentColor,
                dotColor: wireless.isStreaming ? .green : .secondary,
                plateOpacity: wireless.isStreaming ? 0.18 : 0.15,
                dotSpacing: 5
            ) {
                Button(wireless.isStreaming ? "Stop" : "Start") {
                    wireless.toggleSession()
                }
                .buttonStyle(.bordered)
                .tint(wireless.isStreaming ? .red : .accentColor)
                .controlSize(.regular)
                .font(.system(size: 12, weight: .medium))
                .disabled(wireless.isStartingOrStopping)
            }

            if wireless.isStreaming {
                Divider()
                    .opacity(0.35)

                // Stream URL + Quick Copy / Open Actions
                HStack(spacing: 6) {
                    Image(systemName: "link")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(.secondary)

                    Text(wireless.primaryStreamURL)
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .foregroundStyle(Color.accentColor)
                        .lineLimit(1)
                        .truncationMode(.middle)

                    Spacer()

                    Button {
                        wireless.copyURLToClipboard()
                    } label: {
                        Image(systemName: "doc.on.doc")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help("Copy Stream URL")

                    Button {
                        wireless.openInLocalBrowser()
                    } label: {
                        Image(systemName: "safari")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help("Open Viewer in Browser")
                }
            } else if !wireless.hasScreenRecordingPermission {
                Button("Grant Screen Recording Access…") {
                    wireless.requestScreenRecordingPermission()
                }
                .buttonStyle(.link)
                .font(.system(size: 11))
            }
        }
        .cardStyle()
    }

    private var statusSubtitle: String {
        let preset = wireless.config.preset
        if wireless.isStreaming {
            let fps = Int(wireless.measuredFPS.rounded())
            if fps > 0 {
                return "\(preset.shortName) · \(fps) FPS"
            }
            return "Streaming · \(preset.width)×\(preset.height)"
        }
        return "\(preset.shortName) · \(preset.width)×\(preset.height)"
    }
}
