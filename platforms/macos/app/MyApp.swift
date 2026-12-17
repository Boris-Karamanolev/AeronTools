import SwiftUI
import AppKit

@main
struct AeronToolsApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var appDelegate

    var body: some Scene {
        Settings {
            // Avoid creating the model (which can switch displays) while hosting unit tests.
            if AppDelegate.isRunningTests {
                EmptyView()
            } else {
                SettingsView()
            }
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Hosting unit tests must not touch displays, shortcuts or event taps.
    nonisolated static var isRunningTests: Bool {
        ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard !Self.isRunningTests else { return }
        setupMainMenu()
        DisplayStateModel.shared.updateDockVisibility()
        StatusBarController.shared.start()
        HotKeyManager.shared.start()
        ContrastOverlayManager.shared.start()
        MediaKeyController.shared.setEnabled(DisplayStateModel.shared.mediaKeysControlPointerDisplay)
        LastWindowQuitController.shared.setEnabled(DisplayStateModel.shared.quitAppOnLastWindowClosed)
        SmoothScrollController.shared.apply()
        EngineHostActions.install()
        AccessoryBatteryAlerts.shared.prepareAtLaunch()
        Task {
            await SharedCoreEngine.shared.startIfNeeded()
            // The built-in screen waits for the engine; decide now that it can switch, e.g. off for a monitor that
            // was already connected at launch.
            DisplayStateModel.shared.refreshDisplays()
            await SharedCoreEngine.shared.startWatching()
        }
        // Wake is posted on the workspace center only. Accessories often lose their settings across sleep, so the
        // engine re-probes them here; `DisplayStateModel` observes wake separately to re-check the displays.
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { await SharedCoreEngine.shared.systemDidWake() }
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        guard !Self.isRunningTests else { return }
        ContrastOverlayManager.shared.prepareForTermination()
        SharedCoreEngine.shared.prepareForTermination()
        DisplayStateModel.shared.prepareForTermination()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        SettingsWindowController.shared.show()
        return true
    }

    @objc func showSettings() {
        SettingsWindowController.shared.show()
    }

    @objc func showAbout() {
        NSApplication.shared.orderFrontStandardAboutPanel(nil)
    }

    private func setupMainMenu() {
        let mainMenu = NSMenu()

        // App Menu
        let appMenuItem = NSMenuItem()
        let appMenu = NSMenu()
        appMenu.addItem(withTitle: "About Aeron Tools", action: #selector(showAbout), keyEquivalent: "")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "Settings…", action: #selector(showSettings), keyEquivalent: ",")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "Hide Aeron Tools", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let hideOthers = NSMenuItem(title: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        appMenu.addItem(hideOthers)
        appMenu.addItem(withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "Quit Aeron Tools", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appMenuItem.submenu = appMenu
        mainMenu.addItem(appMenuItem)

        // Window Menu
        let windowMenuItem = NSMenuItem()
        let windowMenu = NSMenu(title: "Window")
        windowMenu.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        windowMenu.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        windowMenuItem.submenu = windowMenu
        mainMenu.addItem(windowMenuItem)

        NSApplication.shared.mainMenu = mainMenu
    }
}
