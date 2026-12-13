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
            updatePanelBlackout()
        }
    }

    // MARK: Settings
    // Only the settings that must do something when they change. Views bind the rest straight to
    // `AppPreferencesStore`, where all of them are stored.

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
        set {
            prefs.update { $0.turnOffKeyboardWithScreen = newValue }
            // Takes effect on a screen that is already off, too.
            guard isBuiltinTurnedOff else { return }
            if newValue {
                DisplayHardwareManager.shared.turnOffKeyboardBacklight()
            } else {
                restoreKeyboardBacklight()
            }
        }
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

    public var brightnessAutomation: CoreBrightnessAutomation {
        get { prefs.values.brightnessAutomation }
        set {
            prefs.update { $0.brightnessAutomation = newValue }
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
    /// The monitors the built-in screen was turned off for, by identity: a monitor that comes back under a new
    /// display ID (after sleep or a reconnect) still matches, and macOS's placeholder display, which only exists
    /// while the panel is off, never does.
    var knownMonitors = Set<MonitorIdentity>()
    /// Set while `applyBuiltinPolicy` runs, so switching the screen can't re-enter it.
    var isApplyingBuiltinPolicy = false
    /// The last built-in screen decision logged.
    var lastBuiltinDecision = ""
    /// The screens are asleep (macOS's screensDidSleep until screensDidWake). A sleeping monitor reads as inactive,
    /// like an unplugged one, and macOS can't reconfigure displays then, so the built-in screen is left alone.
    var screensAsleep = false
    /// After a switch of the built-in screen failed, none is tried again before this: a failing switch blocks the
    /// main thread for seconds, and retrying it on every display refresh kept WindowServer reconfiguring.
    var builtinSwitchRetryAfter: Date?
    /// Switches of the built-in screen that failed in a row; picks the next retry's delay.
    var builtinSwitchFailures = 0
    var builtinSwitchRetryTask: Task<Void, Never>?
    var audioSwitchTask: Task<Void, Never>?
    var keyboardRestoreTask: Task<Void, Never>?
    var connectTasks: [CGDirectDisplayID: Task<Void, Never>] = [:]
    /// Tells when an app records from the microphone or camera (see `DisplayStateModel+CaptureWake`).
    var captureActivity: CaptureActivityObserver?
    /// While the panel is on only for the privacy dot: the display that was main before, which stays main.
    var captureWakeMainDisplay: CGDirectDisplayID?
    /// Turns the panel off once the microphone and camera have stayed free long enough.
    var captureWakeEndTask: Task<Void, Never>?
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
        // macOS keeps gamma tables after the app that set them quits: a crashed run may have left a screen black.
        if !AppDelegate.isRunningTests {
            CGDisplayRestoreColorSyncSettings()
        }
        setupReconfigurationCallback()
        setupNotificationObservers()
        // The "keep awake while on power adapter" rule needs to know when the charger comes and goes.
        PowerSource.onChange { DisplayStateModel.shared.updateCaffeine() }
        refreshDisplays()
        resetBrightnessAutomation()
        if !AppDelegate.isRunningTests {
            startWatchingCaptureActivity()
        }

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
