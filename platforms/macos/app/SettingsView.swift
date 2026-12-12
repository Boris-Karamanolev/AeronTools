import SwiftUI
import AppKit
import ServiceManagement

public struct SettingsView: View {
    @Bindable var model = DisplayStateModel.shared
    var prefs: AppPreferencesStore { .shared }
    @Bindable var wireless = WirelessDisplayManager.shared
    @Bindable var gameMode = GameModeManager.shared
    @Bindable var contrastOverlay = ContrastOverlayManager.shared
    @Bindable var logoLight = AppleLogoLightController.shared
    @State var launchAtLogin = SMAppService.mainApp.status == .enabled
    @State var loginItemNeedsApproval = SMAppService.mainApp.status == .requiresApproval
    var accessibilityPermission: AccessibilityPermission { .shared }
    @State var showTeslaSetupSheet = false
    @State var showDiagnostics = false

    /// The tab area, and the margin around it.
    static let tabSize = CGSize(width: 580, height: 620)
    static let margin: CGFloat = 20
    /// What the settings window's content measures, so the window can be created at its final size.
    static let windowSize = CGSize(width: tabSize.width + margin * 2, height: tabSize.height + margin * 2)

    public init() {}

    public var body: some View {
        TabView {
            generalTab
                .tabItem {
                    Label("General", systemImage: "gearshape")
                }

            displaysTab
                .tabItem {
                    Label("Displays", systemImage: "display.2")
                }

            wirelessTab
                .tabItem {
                    Label("Wireless", systemImage: "tv.and.mediabox")
                }

            AccessoriesSettingsTabView()
                .tabItem {
                    Label("Accessories", systemImage: "magicmouse")
                }

            aboutTab
                .tabItem {
                    Label("About", systemImage: "info.circle")
                }
        }
        .frame(width: Self.tabSize.width, height: Self.tabSize.height)
        .padding(Self.margin)
        .sheet(isPresented: $showTeslaSetupSheet) {
            TeslaSetupGuideSheet(wireless: wireless)
        }
        .task {
            // Later changes (e.g. returning from System Settings) are picked up when the app reactivates.
            wireless.refreshPermissions()
            wireless.refreshNetworkInterfaces()
            await gameMode.refreshStatus()
        }
    }

    // MARK: - About Tab

    private var aboutTab: some View {
        VStack(spacing: 14) {
            Spacer()

            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .interpolation(.high)
                .frame(width: 84, height: 84)

            Text("Aeron Tools")
                .font(.title2.bold())

            Text("Version \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.1")")
                .font(.caption)
                .foregroundStyle(.secondary)

            Text("Control external monitor brightness and sound, turn off the built-in MacBook display, stream a Wireless Extended Display to Tesla or iPad, and monitor live power & thermals.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 32)

            Spacer()

            Text("© 2026 Aeron Labs")
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
