import SwiftUI
import AppKit
import ServiceManagement

// Settings ▸ General: login, menu bar, cards, keep-awake, Game Mode and shortcuts.

extension SettingsView {
    var generalTab: some View {
        Form {
            SettingsSection(title: "Menu Bar & Dock", footer: "Aeron Tools always stays reachable: hiding the menu bar icon keeps it in the Dock, and the other way around.") {
                Toggle("Show icon in menu bar", isOn: Binding(
                    get: { model.showMenuBarIcon },
                    set: { newValue in
                        if !newValue && !model.showDockIcon {
                            // Don't allow turning off both, keep Dock icon active
                            model.showDockIcon = true
                        }
                        model.showMenuBarIcon = newValue
                    }
                ))
                Toggle("Keep icon in Dock", isOn: Binding(
                    get: { model.showDockIcon },
                    set: { newValue in
                        if !newValue && !model.showMenuBarIcon {
                            // Don't allow turning off both, keep Menu Bar active
                            model.showMenuBarIcon = true
                        }
                        model.showDockIcon = newValue
                    }
                ))
                if model.showMenuBarIcon {
                    Picker("Show next to menu bar icon", selection: prefs.binding(\.menuBarStat)) {
                        ForEach(CoreMenuBarStat.allCases) { stat in
                            Text(stat.title).tag(stat)
                        }
                    }
                }
                Toggle("Launch at login", isOn: $launchAtLogin)
                    .onChange(of: launchAtLogin) { _, enabled in
                        let isEnabled = SMAppService.mainApp.status == .enabled
                        // Reverting the toggle after a failure re-enters here; don't retry then.
                        guard enabled != isEnabled else { return }
                        do {
                            if enabled {
                                try SMAppService.mainApp.register()
                            } else {
                                try SMAppService.mainApp.unregister()
                            }
                        } catch {
                            dlog("Launch at login change failed: \(error.localizedDescription)")
                        }
                        launchAtLogin = SMAppService.mainApp.status == .enabled
                        loginItemNeedsApproval = SMAppService.mainApp.status == .requiresApproval
                    }
                if loginItemNeedsApproval {
                    PermissionNotice(
                        message: "Allow Aeron Tools in Login Items to finish setting this up.",
                        buttonTitle: "Open Login Items…",
                        action: { SMAppService.openSystemSettingsLoginItems() }
                    )
                }
            }

            SettingsSection(title: "Window Behavior", footer: "Automatically quits an app when its last window is closed. Finder and menu bar apps are excluded.") {
                Toggle("Quit app when last window closes", isOn: $model.quitAppOnLastWindowClosed)
                if model.quitAppOnLastWindowClosed && !accessibilityPermission.isGranted {
                    PermissionNotice(
                        message: "Accessibility is needed to detect when apps close their last window.",
                        buttonTitle: "Open Settings…",
                        action: accessibilityPermission.openSystemSettings
                    )
                }
            }

            SettingsSection(title: "Mouse", footer: "Glides each wheel step like a trackpad, timed to the screen's refresh. Trackpads, Magic Mouse and the MX Master's own smooth scrolling are left alone, and so is scrolling with a modifier key held.") {
                Toggle("Smooth scrolling for mouse wheels", isOn: Binding(
                    get: { prefs.values.smoothWheelScrolling },
                    set: { SmoothScrollController.shared.isEnabled = $0 }
                ))
                if prefs.values.smoothWheelScrolling && !accessibilityPermission.isGranted {
                    PermissionNotice(
                        message: "Accessibility is needed to smooth the wheel's scrolling.",
                        buttonTitle: "Open Settings…",
                        action: accessibilityPermission.openSystemSettings
                    )
                }
            }

            SettingsSection(title: "Game Mode", footer: "Forces macOS Game Mode on to prioritize CPU and GPU access and lower Bluetooth and AirPods latency.") {
                LabeledContent {
                    HStack(spacing: 8) {
                        if gameMode.status?.policy != .automatic && gameMode.status != nil {
                            Button("Automatic") {
                                gameMode.setPolicy(.automatic)
                            }
                            .disabled(gameMode.isUpdating)
                        }
                        Button(gameMode.isForcedOn ? "Forced On" : "Force Game Mode On") {
                            gameMode.toggleForcedOn()
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(gameMode.isForcedOn ? .green : .accentColor)
                        .disabled(gameMode.isUpdating)
                    }
                } label: {
                    HStack(spacing: 8) {
                        StatusDot(isActive: gameMode.isGameModeActive)
                        Text(gameMode.statusText)
                    }
                }
            }

            SettingsSection(title: "Caffeine", footer: "Prevents display sleep and idle system sleep. Use the cup in the menu bar popover for a timer.") {
                Toggle("Keep Mac awake", isOn: $model.isCaffeinated)
                Toggle("Keep awake while an external display is connected", isOn: prefs.binding(\.caffeineWithExternalDisplay))
                Toggle("Keep awake while Wireless Display is streaming", isOn: prefs.binding(\.caffeineWhileStreaming))
                Toggle("Keep awake while on power adapter", isOn: prefs.binding(\.caffeineOnPowerAdapter))
            }

            SettingsSection(title: "Menu Bar Popover", footer: "Choose which cards the popover shows. Power and thermal readings only refresh while they're visible.") {
                Toggle("Contrast comfort", isOn: $contrastOverlay.showCardInPopover)
                Toggle("Wireless Display", isOn: prefs.binding(\.showWirelessDisplayCard))
                Toggle("Power & battery", isOn: prefs.binding(\.showWattageMeter))
                Toggle("Battery health and cycle count", isOn: prefs.binding(\.showBatteryHealth))
                    .disabled(!prefs.values.showWattageMeter)
                Toggle("Thermals", isOn: prefs.binding(\.showThermals))
                Toggle("Accessories", isOn: prefs.binding(\.showAccessoriesCard))
            }

            SettingsSection(title: "Keyboard Shortcuts", footer: "Shortcuts work everywhere, even with the MacBook screen off. Use ⌘, ⌃ or ⌥ in each shortcut.") {
                ForEach(HotKeyAction.allCases) { action in
                    ShortcutRecorder(action: action)
                }
            }
        }
        .formStyle(.grouped)
    }
}
