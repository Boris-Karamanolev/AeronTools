import SwiftUI
import AppKit
import ServiceManagement

// Settings ▸ Wireless Display, and its Tesla hotspot setup guide.

extension SettingsView {
    var wirelessTab: some View {
        WirelessSettingsTabView(wireless: wireless, showTeslaSetupSheet: $showTeslaSetupSheet, showDiagnostics: $showDiagnostics)
    }

    func timeBinding(_ keyPath: ReferenceWritableKeyPath<DisplayStateModel, Int>) -> Binding<Date> {
        Binding(
            get: {
                let minutes = model[keyPath: keyPath]
                return Calendar.current.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
            },
            set: { model[keyPath: keyPath] = BrightnessSchedule.minuteOfDay($0) }
        )
    }

    var brightnessAutomationFooter: String? {
        switch model.brightnessAutomation {
        case .off:
            return nil
        case .matchMacBook:
            return "External displays follow the MacBook screen's brightness, including auto-brightness. Paused while the MacBook screen is off."
        case .schedule:
            return "Applied when night or day begins and when a monitor connects. You can still adjust brightness in between."
        }
    }

    // MARK: - About Tab
}

// MARK: - WirelessSettingsTabView

struct WirelessSettingsTabView: View {
    @Bindable var wireless: WirelessDisplayManager
    private var accessibilityPermission: AccessibilityPermission { .shared }
    @Binding var showTeslaSetupSheet: Bool
    @Binding var showDiagnostics: Bool

    var body: some View {
        Form {
            SettingsSection(title: "Wireless Display") {
                HStack(alignment: .center, spacing: 12) {
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 8) {
                            StatusDot(isActive: wireless.isStreaming)
                            Text(wireless.isStreaming ? "Streaming" : "Ready to Stream")
                                .font(.headline)
                        }
                        Text(wireless.primaryStreamURL)
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(wireless.isStreaming ? Color.accentColor : .secondary)
                            .textSelection(.enabled)
                    }

                    Spacer()

                    Button {
                        wireless.copyURLToClipboard()
                    } label: {
                        Label("Copy URL", systemImage: "doc.on.doc")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    if wireless.isStreaming {
                        Button {
                            wireless.openInLocalBrowser()
                        } label: {
                            Label("Open Viewer", systemImage: "safari")
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }

                    Button {
                        wireless.toggleSession()
                    } label: {
                        Label(
                            wireless.isStreaming ? "Stop" : "Start",
                            systemImage: wireless.isStreaming ? "stop.fill" : "play.fill"
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(wireless.isStreaming ? .red : .accentColor)
                    .disabled(wireless.isStartingOrStopping)
                }

                if wireless.isStreaming {
                    HStack(spacing: 12) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(Color.black.opacity(0.82))
                            if let preview = wireless.previewImage {
                                Image(decorative: preview, scale: 1.0)
                                    .resizable()
                                    .aspectRatio(contentMode: .fit)
                                    .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                            } else {
                                Image(systemName: "tv.and.mediabox")
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .frame(width: 112, height: 70)

                        VStack(alignment: .leading, spacing: 4) {
                            Text(wireless.config.sourceType.rawValue)
                                .font(.caption.weight(.semibold))
                            Text("Output: \(wireless.config.preset.width)×\(wireless.config.preset.height) (\(wireless.config.preset.aspectRatioLabel)) · Desktop: \(wireless.config.logicalWidth)×\(wireless.config.logicalHeight)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            HStack(spacing: 10) {
                                let fps = Int(wireless.measuredFPS.rounded())
                                Text(fps > 0 ? "\(fps) FPS" : "Active")
                                    .font(.system(.caption, design: .monospaced).weight(.semibold))
                                    .foregroundStyle(.green)
                                if wireless.frameKB > 0 {
                                    Text("\(wireless.frameKB) KB/frame")
                                        .font(.system(.caption, design: .monospaced))
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                        Spacer()
                    }
                    .padding(.top, 2)
                }
            }

            SettingsSection(title: "Display Configuration", footer: "Touch and pointer control lets the browser move and click the pointer on this Mac.") {
                Picker("Mode", selection: $wireless.config.sourceType) {
                    ForEach(DisplaySourceType.allCases) { source in
                        Text(source.rawValue).tag(source)
                    }
                }

                Picker("Target Resolution", selection: $wireless.config.preset) {
                    ForEach(DisplayPreset.allCases) { preset in
                        Text(preset.rawValue).tag(preset)
                    }
                }

                Picker("UI Scaling", selection: $wireless.config.scale) {
                    ForEach(DisplayScale.allCases) { scale in
                        Text(scale.rawValue).tag(scale)
                    }
                }

                Picker("Frame Rate", selection: $wireless.config.fps) {
                    Text("20 FPS (Power Saver)").tag(20)
                    Text("30 FPS (Recommended)").tag(30)
                    Text("45 FPS").tag(45)
                    Text("60 FPS (Smooth)").tag(60)
                }

                ValueSlider(
                    title: "Stream Quality",
                    value: $wireless.config.jpegQuality,
                    range: 0.35...0.92,
                    format: { "\(Int(($0 * 100).rounded()))%" }
                )

                Toggle("Allow touch & pointer control from browser", isOn: $wireless.config.allowTouch)
            }

            SettingsSection(title: "Network & Tesla Hotspot", footer: networkFooter) {
                Picker("Connection Mode", selection: $wireless.connectionMode) {
                    ForEach(ConnectionMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode)
                    }
                }

                if wireless.connectionMode != .sameNetwork {
                    LabeledContent("Tesla Browser Bridge") {
                        HStack(spacing: 6) {
                            Button("Configure 198.18.0.1") {
                                wireless.applyTeslaHotspotAliasWithAdminPrompt()
                            }
                            Button("Setup Guide…") {
                                showTeslaSetupSheet = true
                            }
                        }
                        .controlSize(.small)
                    }
                }

                LabeledContent("HTTP Port") {
                    TextField(
                        "Port",
                        value: Binding(
                            get: { Int(wireless.serverPort) },
                            set: { newVal in
                                if (1024...65535).contains(newVal) {
                                    wireless.serverPort = UInt16(newVal)
                                }
                            }
                        ),
                        format: .number.grouping(.never)
                    )
                    .frame(width: 84)
                    .multilineTextAlignment(.trailing)
                    .disabled(wireless.isStreaming)
                }
            }

            SettingsSection(title: "Permissions", footer: "Screen Recording captures the display for streaming. Accessibility lets the browser control the pointer.") {
                PermissionStatusRow(title: "Screen Recording", isGranted: wireless.hasScreenRecordingPermission) {
                    wireless.requestScreenRecordingPermission()
                }
                PermissionStatusRow(title: "Accessibility", isGranted: accessibilityPermission.isGranted) {
                    accessibilityPermission.request()
                }
            }

            SettingsSection(title: "Diagnostics") {
                DisclosureGroup("Session Log (\(wireless.diagnostics.count))", isExpanded: $showDiagnostics) {
                    if wireless.diagnostics.isEmpty {
                        Text("No events logged yet.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(Array(wireless.diagnostics.prefix(15))) { entry in
                                HStack(alignment: .firstTextBaseline, spacing: 6) {
                                    Text(entry.level.rawValue)
                                        .font(.system(size: 9, weight: .bold, design: .monospaced))
                                        .foregroundStyle(levelColor(entry.level))
                                        .frame(width: 34, alignment: .leading)
                                    Text(entry.message)
                                        .font(.system(size: 11, design: .monospaced))
                                        .foregroundStyle(.secondary)
                                        .textSelection(.enabled)
                                }
                            }
                        }
                        .padding(.vertical, 4)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .onAppear { wireless.setPreviewVisible(true) }
        .onDisappear { wireless.setPreviewVisible(false) }
    }

    private var networkFooter: String {
        var footer = wireless.connectionMode.subtitle
        if wireless.connectionMode != .sameNetwork {
            footer += " The browser bridge binds 198.18.0.1 so Tesla's browser allows local hotspot traffic."
        }
        return footer
    }

    private func levelColor(_ level: DiagnosticEntry.Level) -> Color {
        switch level {
        case .info: return .secondary
        case .success: return .green
        case .warning: return .orange
        case .error: return .red
        }
    }
}

// MARK: - Tesla Hotspot Setup Guide Sheet

struct TeslaSetupGuideSheet: View {
    let wireless: WirelessDisplayManager
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Tesla Wi-Fi & Hotspot Setup Guide", systemImage: "car.fill")
                    .font(.headline)
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }

            Divider()

            VStack(alignment: .leading, spacing: 10) {
                Text("Option A · Phone Hotspot (Easiest)")
                    .font(.subheadline.weight(.semibold))
                Text("1. Turn on Personal Hotspot on your iPhone or Android phone.\n2. Connect both your Mac and your Tesla to the phone hotspot.\n3. Open **\(wireless.primaryStreamURL)** in the Tesla Web Browser.")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Divider()

                Text("Option B · Direct Mac Wi-Fi Hotspot (198.18.0.1 Bridge)")
                    .font(.subheadline.weight(.semibold))
                Text("Tesla's browser blocks standard local RFC1918 IPs (`192.168.x.x`), but allows benchmark subnet **`198.18.0.1`**:\n1. Enable Internet Sharing in **System Settings → General → Sharing → Internet Sharing** (share to Wi-Fi).\n2. Connect your Tesla Wi-Fi to your Mac's hotspot and check **Remain connected in Drive**.\n3. Click **Configure 198.18.0.1** below and open **`http://198.18.0.1:\(wireless.serverPort)`** in the Tesla browser.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack {
                Button("Configure 198.18.0.1 Alias…") {
                    wireless.applyTeslaHotspotAliasWithAdminPrompt()
                }
                .buttonStyle(.borderedProminent)

                Button("Copy http://198.18.0.1:\(wireless.serverPort)") {
                    wireless.copyURLToClipboard("http://198.18.0.1:\(wireless.serverPort)")
                }
                .buttonStyle(.bordered)
            }
        }
        .padding(20)
        .frame(width: 480)
    }
}
