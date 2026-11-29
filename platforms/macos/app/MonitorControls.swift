import SwiftUI

// Controls for one external monitor, shared by the popover's card and Settings ▸ Displays.

// MARK: - MonitorLevelControls

/// The brightness row and the volume row with its mute button. The two rows are laid out by the enclosing stack.
struct MonitorLevelControls: View {
    /// Where the rows appear; only sizes differ.
    enum Style {
        case popover
        case settings

        var iconFont: Font {
            self == .popover ? .system(size: 12) : .caption
        }

        /// The popover gives every icon the same width so the sliders line up.
        var iconWidth: CGFloat? {
            self == .popover ? 14 : nil
        }

        var sliderSize: ControlSize {
            self == .popover ? .regular : .small
        }

        var valueFont: Font {
            self == .popover ? .system(size: 11, weight: .medium, design: .monospaced) : .system(.caption, design: .monospaced)
        }

        var valueWidth: CGFloat {
            self == .popover ? 36 : 38
        }
    }

    let display: ExternalDisplayInfo
    let model: DisplayStateModel
    let style: Style

    var body: some View {
        HStack(spacing: 8) {
            icon("sun.min.fill")

            Slider(
                value: Binding(
                    get: { display.brightness },
                    set: { model.updateBrightness(for: display.id, level: $0) }
                ),
                in: 0...1
            )
            .controlSize(style.sliderSize)

            icon("sun.max.fill")
            value("\(Int(display.brightness * 100))%")
        }

        HStack(spacing: 8) {
            Button {
                model.toggleMonitorMuted(for: display.id)
            } label: {
                icon(display.isMuted ? "speaker.slash.fill" : "speaker.fill", color: display.isMuted ? .red : .secondary)
            }
            .buttonStyle(.plain)
            .help(display.isMuted ? "Unmute Monitor" : "Mute Monitor")

            Slider(
                value: Binding(
                    get: { display.volume },
                    set: { model.updateVolume(for: display.id, level: $0) }
                ),
                in: 0...1
            )
            .controlSize(style.sliderSize)
            .disabled(display.isMuted)

            icon("speaker.wave.3.fill")
            value(display.isMuted ? "Muted" : "\(Int(display.volume * 100))%")
        }
    }

    private func icon(_ systemName: String, color: Color = .secondary) -> some View {
        Image(systemName: systemName)
            .font(style.iconFont)
            .foregroundStyle(color)
            .frame(width: style.iconWidth)
    }

    private func value(_ text: String) -> some View {
        Text(text)
            .font(style.valueFont)
            .foregroundStyle(.secondary)
            .frame(width: style.valueWidth, alignment: .trailing)
    }
}

// MARK: - DisplayModeLoader

/// Loads a display's resolution choices for `content`, and reloads them when the display changes or a mode is
/// picked through the function `content` is handed.
struct DisplayModeLoader<Content: View>: View {
    let displayID: CGDirectDisplayID
    let model: DisplayStateModel
    /// Gets the choices, the current mode's ID, and a function that switches to a mode.
    let content: ([DisplayModeOption], Int32?, @escaping (Int32) -> Void) -> Content

    @State private var modes: [DisplayModeOption] = []
    @State private var currentModeID: Int32?

    init(
        displayID: CGDirectDisplayID,
        model: DisplayStateModel,
        @ViewBuilder content: @escaping ([DisplayModeOption], Int32?, @escaping (Int32) -> Void) -> Content
    ) {
        self.displayID = displayID
        self.model = model
        self.content = content
    }

    var body: some View {
        content(modes, currentModeID) { modeID in
            model.setDisplayMode(modeID, for: displayID)
            reloadModes()
        }
        .onAppear(perform: reloadModes)
        .onChange(of: displayID) { reloadModes() }
    }

    private func reloadModes() {
        let result = model.displayModes(for: displayID)
        modes = result.options
        currentModeID = result.currentID
    }
}
