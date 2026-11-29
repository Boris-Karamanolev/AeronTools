import SwiftUI
import CoreGraphics
import AppKit
import Observation

// MARK: - ExternalDisplayInfo

public struct ExternalDisplayInfo: Identifiable, Equatable, Sendable {
    public let id: CGDirectDisplayID
    /// Stable per-monitor key for saved settings (see MonitorIdentity).
    let settingsKey: String
    public var name: String
    public var brightness: Float
    public var volume: Float
    public var isMuted: Bool
    public var inputSources: [UInt8]
    public var currentInput: UInt8?
    /// False when DDC/CI is unavailable and brightness falls back to software dimming.
    public var hasHardwareControl: Bool
}

// MARK: - DisplayStateModel

@Observable
@MainActor
public final class DisplayStateModel {
    public static let shared = DisplayStateModel()

    public internal(set) var externalDisplays: [ExternalDisplayInfo] = []
    public internal(set) var isBuiltinPresent: Bool = false
    public internal(set) var isBuiltinTurnedOff: Bool = false {
        didSet {
            guard isBuiltinTurnedOff != oldValue else { return }
            updateScreenOffFallback()
            updateBrightnessObservers()
        }
    }

    // MARK: Settings
    // Stored in the shared engine preferences (see AppPreferencesStore).

    @ObservationIgnored let prefs = AppPreferencesStore.shared

    public var autoTurnOffBuiltin: Bool {
        get { prefs.values.autoTurnOffBuiltin }
        set {
            prefs.update { $0.autoTurnOffBuiltin = newValue }
            if newValue {
                // Switching it on with a monitor already connected counts as that monitor arriving.
                applyBuiltinPolicy(externalAdded: false, previousExternalCount: 0)
            }
        }
    }

    public var turnOffKeyboardWithScreen: Bool {
        get { prefs.values.turnOffKeyboardWithScreen }
        set { prefs.update { $0.turnOffKeyboardWithScreen = newValue } }
    }

    public var mediaKeysControlPointerDisplay: Bool {
        get { prefs.values.mediaKeysControlPointerDisplay }
        set {
            prefs.update { $0.mediaKeysControlPointerDisplay = newValue }
            MediaKeyController.shared.setEnabled(newValue)
        }
    }

    public var quitAppOnLastWindowClosed: Bool {
        get { prefs.values.quitAppOnLastWindowClosed }
        set {
            prefs.update { $0.quitAppOnLastWindowClosed = newValue }
            LastWindowQuitController.shared.setEnabled(newValue)
        }
    }

    public var switchAudioToMonitor: Bool {
        get { prefs.values.switchAudioToMonitor }
        set { prefs.update { $0.switchAudioToMonitor = newValue } }
    }

    public var showMenuBarIcon: Bool {
        get { prefs.values.showMenuBarIcon }
        set {
            prefs.update { $0.showMenuBarIcon = newValue }
            StatusBarController.shared.setMenuBarVisible(newValue)
        }
    }

    public var showDockIcon: Bool {
        get { prefs.values.showDockIcon }
        set {
            prefs.update { $0.showDockIcon = newValue }
            updateDockVisibility()
        }
    }

    public var showWattageMeter: Bool {
        get { prefs.values.showWattageMeter }
        set { prefs.update { $0.showWattageMeter = newValue } }
    }

    public var showBatteryHealth: Bool {
        get { prefs.values.showBatteryHealth }
        set { prefs.update { $0.showBatteryHealth = newValue } }
    }

    public var showThermals: Bool {
        get { prefs.values.showThermals }
        set { prefs.update { $0.showThermals = newValue } }
    }

    public var showWirelessDisplayCard: Bool {
        get { prefs.values.showWirelessDisplayCard }
        set { prefs.update { $0.showWirelessDisplayCard = newValue } }
    }

    public var showAccessoriesCard: Bool {
        get { prefs.values.showAccessoriesCard }
        set { prefs.update { $0.showAccessoriesCard = newValue } }
    }

    public var menuBarStat: MenuBarStat {
        get { MenuBarStat(prefs.values.menuBarStat) }
        set { prefs.update { $0.menuBarStat = newValue.core } }
    }

    public var showInputSwitching: Bool {
        get { prefs.values.showInputSwitching }
        set { prefs.update { $0.showInputSwitching = newValue } }
    }

    public var showResolutionMenu: Bool {
        get { prefs.values.showResolutionMenu }
        set { prefs.update { $0.showResolutionMenu = newValue } }
    }

    public var brightnessAutomation: BrightnessAutomation {
        get { BrightnessAutomation(prefs.values.brightnessAutomation) }
        set {
            prefs.update { $0.brightnessAutomation = newValue.core }
            resetBrightnessAutomation()
        }
    }

    /// Minutes after midnight.
    public var scheduleNightStart: Int {
        get { Int(prefs.values.scheduleNightStart) }
        set {
            prefs.update { $0.scheduleNightStart = UInt16(clamping: newValue) }
            resetBrightnessAutomation()
        }
    }

    public var scheduleDayStart: Int {
        get { Int(prefs.values.scheduleDayStart) }
        set {
            prefs.update { $0.scheduleDayStart = UInt16(clamping: newValue) }
            resetBrightnessAutomation()
        }
    }

    public var scheduleDayBrightness: Float {
        get { prefs.values.scheduleDayBrightness }
        set {
            prefs.update { $0.scheduleDayBrightness = newValue }
            resetBrightnessAutomation()
        }
    }

    public var scheduleNightBrightness: Float {
        get { prefs.values.scheduleNightBrightness }
        set {
            prefs.update { $0.scheduleNightBrightness = newValue }
            resetBrightnessAutomation()
        }
    }

    // Keep-awake rules. The engine applies them; changing one re-evaluates keep-awake there.

    public var caffeineWithExternalDisplay: Bool {
        get { prefs.values.caffeineWithExternalDisplay }
        set { prefs.update { $0.caffeineWithExternalDisplay = newValue } }
    }

    public var caffeineOnPowerAdapter: Bool {
        get { prefs.values.caffeineOnPowerAdapter }
        set { prefs.update { $0.caffeineOnPowerAdapter = newValue } }
    }

    public var caffeineWhileStreaming: Bool {
        get { prefs.values.caffeineWhileStreaming }
        set { prefs.update { $0.caffeineWhileStreaming = newValue } }
    }

    public func updateDockVisibility() {
        if showDockIcon || SettingsWindowController.shared.isWindowVisible {
            NSApp.setActivationPolicy(.regular)
        } else {
            NSApp.setActivationPolicy(.accessory)
        }
    }

    // MARK: Caffeine State
    // The engine decides keep-awake and holds the power assertion; this renders its state.

    var keepAwake: CoreCaffeineState { SharedCoreEngine.shared.keepAwake }

    /// Manual caffeine, optionally ending at `caffeineEndDate`.
    public var isCaffeinated: Bool {
        get { keepAwake.isManual }
        set { SharedCoreEngine.shared.setKeepAwake(newValue) }
    }
    public var caffeineEndDate: Date? {
        keepAwake.endsAtMs.map { Date(timeIntervalSince1970: TimeInterval($0) / 1000) }
    }
    /// Manual caffeine or an automatic rule; this is what actually keeps the Mac awake.
    public var isCaffeineActive: Bool { keepAwake.isActive }
    public var isCaffeineAutomatic: Bool { keepAwake.isAutomatic }

    // MARK: Internal State
    // Shared with the extensions in the other `DisplayStateModel+…` files.

    var builtinDisplayID: CGDirectDisplayID?
    var isTransitioning: Bool = false
    var previousExternalCount: Int = 0
    var settleTask: Task<Void, Never>?
    var screenOffFallbackTask: Task<Void, Never>?
    var reconfigTask: Task<Void, Never>?
    var pendingAddedExternals = Set<CGDirectDisplayID>()
    // Externals seen while the panel was on; macOS's placeholder display only exists while it's off, so it never lands here.
    var realExternalIDs = Set<CGDirectDisplayID>()
    var audioSwitchTask: Task<Void, Never>?
    var keyboardRestoreTask: Task<Void, Never>?
    var connectTasks: [CGDirectDisplayID: Task<Void, Never>] = [:]
    /// What brightness automation last applied; the engine decides from it whether to act again.
    var automationMemory = CoreAutomationMemory(lastMatched: nil, lastWasNight: nil)
    var scheduleTask: Task<Void, Never>?
    // Native displays reporting brightness changes, and those polled where macOS offers no notification.
    var observedBrightnessIDs = Set<CGDirectDisplayID>()
    var polledBrightnessIDs = Set<CGDirectDisplayID>()
    var brightnessPollTask: Task<Void, Never>?

    public var hasExternalDisplays: Bool {
        !externalDisplays.isEmpty
    }

    /// True when either a physical external monitor or an active Wireless Extended Display can serve as the active screen.
    public var canTurnOffBuiltin: Bool {
        hasExternalDisplays || WirelessDisplayManager.shared.hasActiveVirtualDisplay
    }

    private init() {
        let defaults = UserDefaults.standard
        let cachedID = UInt32(defaults.integer(forKey: "cachedBuiltinDisplayID"))
        if cachedID != 0 {
            self.builtinDisplayID = cachedID
            self.isBuiltinPresent = true
        }

        DisplayHardwareManager.shared.onNativeBrightnessChange = { [weak self] displayID, level in
            self?.nativeBrightnessChanged(displayID, to: level)
        }
        setupReconfigurationCallback()
        setupNotificationObservers()
        // The "keep awake while on power adapter" rule needs to know when the charger comes and goes.
        PowerSource.onChange { DisplayStateModel.shared.updateCaffeine() }
        refreshDisplays()
        resetBrightnessAutomation()

        // A previous run may have quit or crashed before its delayed backlight restore ran.
        if !isBuiltinTurnedOff {
            DisplayHardwareManager.shared.restoreKeyboardBacklight()
        }
        updateCaffeine()
    }

    // MARK: - Shutdown

    /// Leaves the Mac as the app found it.
    public func prepareForTermination() {
        WirelessDisplayManager.shared.stopSessionForTermination()
        turnOnBuiltin()
        DisplayHardwareManager.shared.resetAllGamma()
    }
}
