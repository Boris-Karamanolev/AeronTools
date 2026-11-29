import SwiftUI

// MARK: - ExternalDisplayCard

struct ExternalDisplayCard: View {
    let display: ExternalDisplayInfo
    @Bindable var model: DisplayStateModel
    private var prefs: AppPreferencesStore { .shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            // Monitor Title Row
            HStack(spacing: 7) {
                Image(systemName: "display")
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                Text(display.name)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.tail)

                Spacer()

                if (prefs.values.showInputSwitching && display.hasHardwareControl) || prefs.values.showResolutionMenu {
                    DisplayOptionsMenu(display: display, model: model)
                }
            }

            if !display.hasHardwareControl {
                Text("This monitor doesn't support DDC/CI, so brightness is dimmed in software.")
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            MonitorLevelControls(display: display, model: model, style: .popover)
        }
        .cardStyle()
    }
}

// MARK: - DisplayOptionsMenu

/// Input source and resolution choices for one external monitor.
private struct DisplayOptionsMenu: View {
    let display: ExternalDisplayInfo
    let model: DisplayStateModel
    private var prefs: AppPreferencesStore { .shared }

    var body: some View {
        DisplayModeLoader(displayID: display.id, model: model) { modes, currentModeID, selectMode in
            Menu {
                if prefs.values.showInputSwitching && display.hasHardwareControl {
                    Section("Input") {
                        ForEach(model.inputChoices(for: display), id: \.self) { code in
                            Toggle(ddcInputSourceName(code: code), isOn: Binding(
                                get: { display.currentInput == code },
                                set: { isOn in
                                    if isOn {
                                        model.selectInput(code, for: display.id)
                                    }
                                }
                            ))
                        }
                    }
                }
                if prefs.values.showResolutionMenu && !modes.isEmpty {
                    Menu("Resolution") {
                        ForEach(modes) { mode in
                            Toggle(mode.title, isOn: Binding(
                                get: { mode.id == currentModeID },
                                set: { isOn in
                                    if isOn {
                                        selectMode(mode.id)
                                    }
                                }
                            ))
                        }
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Input & Resolution")
        }
    }
}

// MARK: - MacBookDisplayCard

struct MacBookDisplayCard: View {
    @Bindable var model: DisplayStateModel

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "laptopcomputer")
                .font(.system(size: 17))
                .foregroundStyle(model.isBuiltinTurnedOff ? .secondary : .primary)

            VStack(alignment: .leading, spacing: 2) {
                Text("MacBook Screen")
                    .font(.system(size: 13, weight: .semibold))

                HStack(spacing: 5) {
                    Circle()
                        .fill(model.isBuiltinTurnedOff ? Color.secondary : Color.green)
                        .frame(width: 6, height: 6)
                    Text(model.isBuiltinTurnedOff ? "Turned Off" : "Active")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }

            Spacer()

            Button(model.isBuiltinTurnedOff ? "Turn On" : "Turn Off") {
                model.toggleBuiltinDisplay()
            }
            .buttonStyle(.bordered)
            .controlSize(.regular)
            .font(.system(size: 12, weight: .medium))
            .disabled(!model.canTurnOffBuiltin && !model.isBuiltinTurnedOff)
        }
        .cardStyle()
    }
}
