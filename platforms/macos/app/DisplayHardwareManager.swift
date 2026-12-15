import Foundation
import CoreGraphics
import IOKit
import CoreAudio
import AudioToolbox
import Darwin
import os

private let displayLogger = Logger(subsystem: Bundle.main.bundleIdentifier ?? "AeronTools", category: "Display")

/// A colour blended over everything a screen shows: each channel becomes `alpha * color + (1 - alpha) * value`.
nonisolated public struct ColorVeil: Equatable, Sendable {
    public var red: Float
    public var green: Float
    public var blue: Float
    public var alpha: Float

    /// Part of the way from this veil to another, for fades.
    public func blended(to other: ColorVeil, _ progress: Float) -> ColorVeil {
        func mix(_ a: Float, _ b: Float) -> Float { a + (b - a) * progress }
        return ColorVeil(red: mix(red, other.red), green: mix(green, other.green), blue: mix(blue, other.blue),
                         alpha: mix(alpha, other.alpha))
    }

    public func withAlpha(_ alpha: Float) -> ColorVeil {
        ColorVeil(red: red, green: green, blue: blue, alpha: alpha)
    }
}

func dlog(_ message: String) {
    displayLogger.notice("\(message, privacy: .public)")
}

// CGDisplayIsActive returns -1 for a disabled panel once macOS's placeholder display takes over, so only 1 means active.
func isDisplayActive(_ displayID: CGDirectDisplayID) -> Bool {
    CGDisplayIsActive(displayID) == 1
}

// MARK: - DisplayHardwareManager

public final class DisplayHardwareManager {
    public static let shared = DisplayHardwareManager()

    private let rtldDefault = UnsafeMutableRawPointer(bitPattern: -2)
    
    // Function signatures
    private typealias SLSGetDisplayListFunc = @convention(c) (UInt32, UnsafeMutablePointer<CGDirectDisplayID>, UnsafeMutablePointer<UInt32>) -> CGError
    private typealias DisplayServicesGetBrightnessFunc = @convention(c) (CGDirectDisplayID, UnsafeMutablePointer<Float>) -> Int32
    private typealias DisplayServicesSetBrightnessFunc = @convention(c) (CGDirectDisplayID, Float) -> Int32
    private typealias DisplayServicesCanChangeBrightnessFunc = @convention(c) (CGDirectDisplayID) -> Bool
    private typealias DisplayServicesRegisterBrightnessFunc = @convention(c) (CGDirectDisplayID, UnsafeRawPointer?, CFNotificationCallback) -> Int32
    private typealias DisplayServicesUnregisterBrightnessFunc = @convention(c) (CGDirectDisplayID, UnsafeRawPointer?) -> Int32

    private var slsGetDisplayList: SLSGetDisplayListFunc?
    private var dsGetBrightness: DisplayServicesGetBrightnessFunc?
    private var dsSetBrightness: DisplayServicesSetBrightnessFunc?
    private var dsCanChangeBrightness: DisplayServicesCanChangeBrightnessFunc?
    private var dsRegisterBrightness: DisplayServicesRegisterBrightnessFunc?
    private var dsUnregisterBrightness: DisplayServicesUnregisterBrightnessFunc?

    private init() {
        loadDynamicSymbols()
    }

    private func loadDynamicSymbols() {
        // 1. SkyLight, to find the built-in panel while it's off. The engine turns it off and on.
        let skyLightHandle = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY)
        if let symList = dlsym(skyLightHandle ?? rtldDefault, "SLSGetDisplayList") {
            slsGetDisplayList = unsafeBitCast(symList, to: SLSGetDisplayListFunc.self)
        }

        // 2. DisplayServices for native Apple displays
        let dsHandle = dlopen("/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices", RTLD_LAZY)
        if let getBrightSym = dlsym(dsHandle ?? rtldDefault, "DisplayServicesGetBrightness") {
            dsGetBrightness = unsafeBitCast(getBrightSym, to: DisplayServicesGetBrightnessFunc.self)
        }
        if let setBrightSym = dlsym(dsHandle ?? rtldDefault, "DisplayServicesSetBrightness") {
            dsSetBrightness = unsafeBitCast(setBrightSym, to: DisplayServicesSetBrightnessFunc.self)
        }

        if let canChangeSym = dlsym(dsHandle ?? rtldDefault, "DisplayServicesCanChangeBrightness") {
            dsCanChangeBrightness = unsafeBitCast(canChangeSym, to: DisplayServicesCanChangeBrightnessFunc.self)
        }
        if let registerSym = dlsym(dsHandle ?? rtldDefault, "DisplayServicesRegisterForBrightnessChangeNotifications"),
           let unregisterSym = dlsym(dsHandle ?? rtldDefault, "DisplayServicesUnregisterForBrightnessChangeNotifications") {
            dsRegisterBrightness = unsafeBitCast(registerSym, to: DisplayServicesRegisterBrightnessFunc.self)
            dsUnregisterBrightness = unsafeBitCast(unregisterSym, to: DisplayServicesUnregisterBrightnessFunc.self)
        }
    }

    // MARK: - Query Displays

    public func getOnlineDisplayIDs() -> [CGDirectDisplayID] {
        var onlineDisplays = [CGDirectDisplayID](repeating: 0, count: 32)
        var displayCount: UInt32 = 0
        CGGetOnlineDisplayList(32, &onlineDisplays, &displayCount)
        return Array(onlineDisplays.prefix(Int(displayCount)))
    }

    /// The online displays that are asleep (display sleep, or a monitor in standby): they read as inactive, as if
    /// unplugged.
    public func asleepDisplayIDs() -> [CGDirectDisplayID] {
        getOnlineDisplayIDs().filter { CGDisplayIsAsleep($0) != 0 }
    }

    // A disabled built-in panel can stay "online" while CGDisplayIsBuiltin reports 0, so exclude it by ID and require externals to be active.
    public func getExternalDisplayIDs(builtinID: CGDirectDisplayID?) -> [CGDirectDisplayID] {
        getOnlineDisplayIDs().filter { id in
            id != builtinID && CGDisplayIsBuiltin(id) == 0 && isDisplayActive(id)
        }
    }

    public func findBuiltinDisplayID() -> CGDirectDisplayID? {
        // 1. Check online displays first
        let online = getOnlineDisplayIDs()
        for id in online {
            if CGDisplayIsBuiltin(id) != 0 {
                return id
            }
        }

        // 2. If disabled/detached, locate via SLSGetDisplayList
        if let listFunc = slsGetDisplayList {
            var list = [CGDirectDisplayID](repeating: 0, count: 32)
            var count: UInt32 = 0
            if listFunc(32, &list, &count) == .success {
                let all = Array(list.prefix(Int(count)))
                for id in all {
                    if CGDisplayIsBuiltin(id) != 0 {
                        return id
                    }
                }
            }
        }

        return nil
    }

    // MARK: - Lid

    /// Whether the MacBook's lid is closed (clamshell mode). False on Macs without one.
    public var isLidClosed: Bool {
        let rootDomain = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPMrootDomain"))
        defer { IOObjectRelease(rootDomain) }
        let state = IORegistryEntryCreateCFProperty(rootDomain, "AppleClamshellState" as CFString, kCFAllocatorDefault, 0)
        return state?.takeRetainedValue() as? Bool == true
    }

    /// Called on the main actor when the lid opens or closes. The power manager announces it, so nothing polls.
    public var onLidChange: (() -> Void)? {
        didSet { if onLidChange != nil, lidNotifier == 0 { startObservingLid() } }
    }
    private var lidNotifier: io_object_t = 0

    private func startObservingLid() {
        guard let port = IONotificationPortCreate(kIOMainPortDefault) else { return }
        IONotificationPortSetDispatchQueue(port, .main)
        let rootDomain = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPMrootDomain"))
        defer { IOObjectRelease(rootDomain) }
        IOServiceAddInterestNotification(port, rootDomain, kIOGeneralInterest, lidMessageCallback, nil, &lidNotifier)
    }

    // MARK: - Brightness

    /// DisplayServices only drives Apple panels: the built-in screen, Studio Display and Pro Display XDR.
    public func supportsNativeBrightness(_ displayID: CGDirectDisplayID) -> Bool {
        if CGDisplayIsBuiltin(displayID) != 0 {
            return dsGetBrightness != nil
        }
        return dsCanChangeBrightness?(displayID) == true
    }

    public func nativeBrightness(for displayID: CGDirectDisplayID) -> Float? {
        guard supportsNativeBrightness(displayID), let getBrightnessFunc = dsGetBrightness else { return nil }
        var value: Float = 0
        return getBrightnessFunc(displayID, &value) == 0 ? value : nil
    }

    public func setNativeBrightness(_ level: Float, for displayID: CGDirectDisplayID) {
        guard supportsNativeBrightness(displayID) else { return }
        _ = dsSetBrightness?(displayID, level)
    }

    /// Called on the main actor when macOS changes a native display's brightness: brightness keys,
    /// auto-brightness, System Settings, or this app.
    public var onNativeBrightnessChange: ((CGDirectDisplayID, Float) -> Void)?

    /// Starts brightness-change notifications for a native display. Returns false when unavailable,
    /// so the caller can fall back to polling `nativeBrightness(for:)`.
    public func startObservingBrightness(of displayID: CGDirectDisplayID) -> Bool {
        guard supportsNativeBrightness(displayID), let register = dsRegisterBrightness else { return false }
        return register(displayID, Self.observerToken(for: displayID), nativeBrightnessCallback) == 0
    }

    public func stopObservingBrightness(of displayID: CGDirectDisplayID) {
        _ = dsUnregisterBrightness?(displayID, Self.observerToken(for: displayID))
    }

    /// The display ID doubles as the observer token, so the callback knows which display changed.
    fileprivate static func observerToken(for displayID: CGDirectDisplayID) -> UnsafeRawPointer? {
        UnsafeRawPointer(bitPattern: UInt(displayID))
    }

    // MARK: - Colour Table (Gamma)
    // A screen's colour table carries the software brightness (a factor; 0 holds the screen black) and the contrast
    // overlay's veil. Both are straight lines, so the table needs only its two ends. It applies after macOS has drawn
    // everything, so it costs nothing per frame, covers every Space, and stays out of screenshots.

    private var gammaFactors: [CGDirectDisplayID: Float] = [:]
    private var colorVeils: [CGDirectDisplayID: ColorVeil] = [:]

    /// Scales a display's output through its colour table; 1 removes the effect. The brightness control for
    /// monitors without DDC/CI.
    public func setGammaFactor(_ factor: Float, for displayID: CGDirectDisplayID) {
        let clamped = max(0.05, min(1.0, factor))
        changeGamma(of: displayID) { gammaFactors[displayID] = clamped >= 0.999 ? nil : clamped }
    }

    /// Blends a colour over everything a screen shows, or stops (nil, or no alpha).
    public func setColorVeil(_ veil: ColorVeil?, for displayID: CGDirectDisplayID) {
        changeGamma(of: displayID) { colorVeils[displayID] = (veil?.alpha ?? 0) > 0 ? veil : nil }
    }

    /// Makes a display the main one, with the menu bar and Dock, keeping every screen where it is around it.
    public func makeMainDisplay(_ displayID: CGDirectDisplayID) {
        var ids = [CGDirectDisplayID](repeating: 0, count: 16)
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(16, &ids, &count) == .success else { return }
        let displays = ids.prefix(Int(count)).filter { CGDisplayMirrorsDisplay($0) == kCGNullDirectDisplay }
        guard displays.contains(displayID) else { return }
        let origin = CGDisplayBounds(displayID).origin
        var config: CGDisplayConfigRef?
        guard CGBeginDisplayConfiguration(&config) == .success else { return }
        for id in displays {
            let bounds = CGDisplayBounds(id)
            CGConfigureDisplayOrigin(config, id, Int32(bounds.minX - origin.x), Int32(bounds.minY - origin.y))
        }
        if CGCompleteDisplayConfiguration(config, .forSession) != .success {
            CGCancelDisplayConfiguration(config)
        }
    }

    /// Holds a screen's picture at black through its colour table, or lets it go.
    public func setBlackedOut(_ blackedOut: Bool, for displayID: CGDirectDisplayID) {
        changeGamma(of: displayID) { gammaFactors[displayID] = blackedOut ? 0 : nil }
    }

    /// macOS resets colour tables on display reconfiguration and wake.
    public func reapplyGamma() {
        for displayID in Set(gammaFactors.keys).union(colorVeils.keys) {
            applyGamma(to: displayID)
        }
    }

    /// For a display that's gone.
    public func forgetGamma(for displayID: CGDirectDisplayID) {
        gammaFactors.removeValue(forKey: displayID)
        colorVeils.removeValue(forKey: displayID)
    }

    /// Never leave a screen dimmed or tinted after the app quits.
    public func resetAllGamma() {
        guard !gammaFactors.isEmpty || !colorVeils.isEmpty else { return }
        gammaFactors.removeAll()
        colorVeils.removeAll()
        CGDisplayRestoreColorSyncSettings()
    }

    private func changeGamma(of displayID: CGDirectDisplayID, _ change: () -> Void) {
        let wasSet = gammaFactors[displayID] != nil || colorVeils[displayID] != nil
        change()
        if gammaFactors[displayID] != nil || colorVeils[displayID] != nil {
            applyGamma(to: displayID)
        } else if wasSet {
            // There's no per-display reset, so restore every display and re-apply the others.
            CGDisplayRestoreColorSyncSettings()
            reapplyGamma()
        }
    }

    private func applyGamma(to displayID: CGDirectDisplayID) {
        let factor = gammaFactors[displayID] ?? 1
        let veil = colorVeils[displayID] ?? ColorVeil(red: 0, green: 0, blue: 0, alpha: 0)
        func ends(_ color: Float) -> [CGGammaValue] {
            let floor = veil.alpha * color
            return [floor * factor, (floor + 1 - veil.alpha) * factor]
        }
        var red = ends(veil.red)
        var green = ends(veil.green)
        var blue = ends(veil.blue)
        CGSetDisplayTransferByTable(displayID, 2, &red, &green, &blue)
    }

    // MARK: - Monitor Audio Device Lookup and Output Switching

    /// The monitor's CoreAudio output device, which macOS names after the display.
    private func findAudioDeviceForMonitor(displayName: String) -> AudioObjectID? {
        let candidates = allAudioDeviceIDs().filter(hasOutputStreams).compactMap { id -> AudioDeviceCandidate? in
            guard let name = audioDeviceName(id) else { return nil }
            return AudioDeviceCandidate(id: id, name: name, isDisplayTransport: isDisplayTransport(id))
        }
        return Self.bestAudioMatch(for: displayName, among: candidates)
    }

    struct AudioDeviceCandidate {
        let id: AudioObjectID
        let name: String
        let isDisplayTransport: Bool
    }

    /// Exact name first, then a device whose name contains the display's. DisplayPort/HDMI devices win ties so a
    /// similarly named USB or Bluetooth device is never picked.
    nonisolated static func bestAudioMatch(for displayName: String, among candidates: [AudioDeviceCandidate]) -> AudioObjectID? {
        func normalized(_ string: String) -> String {
            string.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let target = normalized(displayName)
        guard target.count >= 2 else { return nil }
        func pick(_ matches: (String) -> Bool) -> AudioObjectID? {
            let found = candidates.filter { matches(normalized($0.name)) }
            return (found.first(where: \.isDisplayTransport) ?? found.first)?.id
        }
        return pick { $0 == target } ?? pick { $0.contains(target) }
    }

    private func allAudioDeviceIDs() -> [AudioObjectID] {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var dataSize: UInt32 = 0
        let system = AudioObjectID(kAudioObjectSystemObject)
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &dataSize) == noErr, dataSize > 0 else { return [] }
        var deviceIDs = [AudioObjectID](repeating: 0, count: Int(dataSize) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &dataSize, &deviceIDs) == noErr else { return [] }
        return deviceIDs
    }

    private func audioDeviceName(_ device: AudioObjectID) -> String? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioObjectPropertyName,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var name: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        guard AudioObjectGetPropertyData(device, &address, 0, nil, &size, &name) == noErr else { return nil }
        return name?.takeRetainedValue() as String?
    }

    private func isDisplayTransport(_ device: AudioObjectID) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var transport: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        guard AudioObjectGetPropertyData(device, &address, 0, nil, &size, &transport) == noErr else { return false }
        return transport == kAudioDeviceTransportTypeDisplayPort || transport == kAudioDeviceTransportTypeHDMI
    }

    public func isDefaultOutput(monitorName: String) -> Bool {
        guard let defaultDevice = defaultOutputDevice() else { return false }
        return findAudioDeviceForMonitor(displayName: monitorName) == defaultDevice
    }

    private var defaultOutputAddress: AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
    }

    private func defaultOutputDevice() -> AudioObjectID? {
        var address = defaultOutputAddress
        var device = AudioObjectID(0)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device) == noErr,
              device != 0 else { return nil }
        return device
    }

    /// True for the MacBook's internal speakers; false for headphones on the jack and any non-built-in device
    /// (USB/Bluetooth/AirPlay speakers, headsets, etc).
    private func isBuiltInSpeakers(_ device: AudioObjectID) -> Bool {
        var transportAddress = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var transport: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        guard AudioObjectGetPropertyData(device, &transportAddress, 0, nil, &size, &transport) == noErr,
              transport == kAudioDeviceTransportTypeBuiltIn else { return false }

        // Headphones on the built-in jack also report a built-in transport; their data source is 'hdpn'.
        var sourceAddress = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyDataSource,
            mScope: kAudioDevicePropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain
        )
        var source: UInt32 = 0
        size = UInt32(MemoryLayout<UInt32>.size)
        if AudioObjectHasProperty(device, &sourceAddress),
           AudioObjectGetPropertyData(device, &sourceAddress, 0, nil, &size, &source) == noErr {
            return source != 0x6864_706E // 'hdpn'
        }
        return true
    }

    private func hasOutputStreams(_ device: AudioObjectID) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreams,
            mScope: kAudioDevicePropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain
        )
        var size: UInt32 = 0
        return AudioObjectGetPropertyDataSize(device, &address, 0, nil, &size) == noErr && size > 0
    }

    public enum OutputSwitchResult {
        case switched, notOnSpeakers, monitorAudioNotFound
    }

    /// Makes the monitor the default output, but only when sound is currently going to the MacBook speakers.
    public func switchOutputToMonitorIfOnSpeakers(displayName: String) -> OutputSwitchResult {
        guard let current = defaultOutputDevice(), isBuiltInSpeakers(current) else { return .notOnSpeakers }
        guard let monitor = findAudioDeviceForMonitor(displayName: displayName), hasOutputStreams(monitor) else {
            return .monitorAudioNotFound
        }
        var address = defaultOutputAddress
        var device = monitor
        let status = AudioObjectSetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, UInt32(MemoryLayout<AudioObjectID>.size), &device
        )
        guard status == noErr else {
            dlog("Failed to switch audio output to \(displayName): \(status)")
            return .monitorAudioNotFound
        }
        dlog("Switched audio output to \(displayName)")
        return .switched
    }

    // MARK: - Built-in Keyboard Backlight (private CoreBrightness KeyboardBrightnessClient)

    private static let savedKeyboardStateKey = "savedKeyboardBacklight"

    private lazy var keyboardClient: NSObject? = {
        dlopen("/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness", RTLD_LAZY)
        guard let cls = NSClassFromString("KeyboardBrightnessClient") as? NSObject.Type else {
            dlog("KeyboardBrightnessClient not available")
            return nil
        }
        return cls.init()
    }()

    private func builtinKeyboardIDs(_ client: NSObject) -> [UInt64] {
        let copySel = NSSelectorFromString("copyKeyboardBacklightIDs")
        let builtInSel = NSSelectorFromString("isKeyboardBuiltIn:")
        guard client.responds(to: copySel), client.responds(to: builtInSel),
              let ids = client.perform(copySel)?.takeRetainedValue() as? [NSNumber] else { return [] }
        typealias IsBuiltIn = @convention(c) (AnyObject, Selector, UInt64) -> Bool
        let isBuiltIn = unsafeBitCast(client.method(for: builtInSel), to: IsBuiltIn.self)
        return ids.map(\.uint64Value).filter { isBuiltIn(client, builtInSel, $0) }
    }

    private func setKeyboard(_ client: NSObject, id: UInt64, brightness: Float, autoBrightness: Bool) {
        typealias SetAuto = @convention(c) (AnyObject, Selector, Bool, UInt64) -> Bool
        typealias SetBrightness = @convention(c) (AnyObject, Selector, Float, UInt64) -> Bool
        let autoSel = NSSelectorFromString("enableAutoBrightness:forKeyboard:")
        let brightnessSel = NSSelectorFromString("setBrightness:forKeyboard:")
        guard client.responds(to: autoSel), client.responds(to: brightnessSel) else { return }
        _ = unsafeBitCast(client.method(for: autoSel), to: SetAuto.self)(client, autoSel, autoBrightness, id)
        _ = unsafeBitCast(client.method(for: brightnessSel), to: SetBrightness.self)(client, brightnessSel, brightness, id)
    }

    /// Saves the built-in keyboard's backlight state (persisted, so a restart can still restore it) and turns it off.
    public func turnOffKeyboardBacklight() {
        guard let client = keyboardClient else { return }
        typealias GetBrightness = @convention(c) (AnyObject, Selector, UInt64) -> Float
        typealias GetAuto = @convention(c) (AnyObject, Selector, UInt64) -> Bool
        let brightnessSel = NSSelectorFromString("brightnessForKeyboard:")
        let autoSel = NSSelectorFromString("isAutoBrightnessEnabledForKeyboard:")
        guard client.responds(to: brightnessSel), client.responds(to: autoSel) else { return }
        let getBrightness = unsafeBitCast(client.method(for: brightnessSel), to: GetBrightness.self)
        let getAuto = unsafeBitCast(client.method(for: autoSel), to: GetAuto.self)

        var saved: [String: [String: Any]] = [:]
        for id in builtinKeyboardIDs(client) {
            saved[String(id)] = ["brightness": getBrightness(client, brightnessSel, id), "auto": getAuto(client, autoSel, id)]
            setKeyboard(client, id: id, brightness: 0, autoBrightness: false)
        }
        // Don't overwrite an earlier save with the already-dark state.
        if !saved.isEmpty && UserDefaults.standard.dictionary(forKey: Self.savedKeyboardStateKey) == nil {
            UserDefaults.standard.set(saved, forKey: Self.savedKeyboardStateKey)
        }
    }

    /// Re-applies the saved backlight state. Pass `clearSaved: false` to keep it around for another attempt.
    public func restoreKeyboardBacklight(clearSaved: Bool = true) {
        guard let saved = UserDefaults.standard.dictionary(forKey: Self.savedKeyboardStateKey) as? [String: [String: Any]],
              let client = keyboardClient else { return }
        for (key, state) in saved {
            guard let id = UInt64(key) else { continue }
            let brightness = (state["brightness"] as? NSNumber)?.floatValue ?? 0.5
            let auto = state["auto"] as? Bool ?? true
            setKeyboard(client, id: id, brightness: brightness, autoBrightness: auto)
        }
        if clearSaved {
            UserDefaults.standard.removeObject(forKey: Self.savedKeyboardStateKey)
        }
    }

    // MARK: - Display Modes

    public func displayModes(for displayID: CGDirectDisplayID) -> (options: [DisplayModeOption], currentID: Int32?) {
        let currentID = CGDisplayCopyDisplayMode(displayID)?.ioDisplayModeID
        let options = allDisplayModes(for: displayID).map(DisplayModeOption.init)
        return (DisplayModeOption.menuOptions(from: options, keeping: currentID), currentID)
    }

    @discardableResult
    public func setDisplayMode(_ modeID: Int32, for displayID: CGDirectDisplayID) -> Bool {
        guard let mode = allDisplayModes(for: displayID).first(where: { $0.ioDisplayModeID == modeID }) else { return false }
        var configRef: CGDisplayConfigRef?
        guard CGBeginDisplayConfiguration(&configRef) == .success, let config = configRef else { return false }
        guard CGConfigureDisplayWithDisplayMode(config, displayID, mode, nil) == .success else {
            CGCancelDisplayConfiguration(config)
            return false
        }
        let status = CGCompleteDisplayConfiguration(config, .permanently)
        if status != .success {
            dlog("Failed to set display mode \(modeID) on \(displayID): \(status)")
        }
        return status == .success
    }

    private func allDisplayModes(for displayID: CGDirectDisplayID) -> [CGDisplayMode] {
        // Without this option macOS hides the non-HiDPI variants of each size.
        let options = [kCGDisplayShowDuplicateLowResolutionModes: kCFBooleanTrue] as CFDictionary
        let modes = CGDisplayCopyAllDisplayModes(displayID, options) as? [CGDisplayMode] ?? []
        return modes.filter { $0.isUsableForDesktopGUI() }
    }
}

// MARK: - DDC VCP Codes

nonisolated enum DDCVCP {
    static let brightness: UInt8 = 0x10
    static let inputSource: UInt8 = 0x60
    static let volume: UInt8 = 0x62
}

// MARK: - DisplayModeOption

nonisolated public struct DisplayModeOption: Identifiable, Hashable, Sendable {
    public let id: Int32
    public let width: Int
    public let height: Int
    public let pixelWidth: Int
    public let pixelHeight: Int
    public let refreshRate: Double

    public init(id: Int32, width: Int, height: Int, pixelWidth: Int, pixelHeight: Int, refreshRate: Double) {
        self.id = id
        self.width = width
        self.height = height
        self.pixelWidth = pixelWidth
        self.pixelHeight = pixelHeight
        self.refreshRate = refreshRate
    }

    init(_ mode: CGDisplayMode) {
        self.init(id: mode.ioDisplayModeID, width: mode.width, height: mode.height,
                  pixelWidth: mode.pixelWidth, pixelHeight: mode.pixelHeight, refreshRate: mode.refreshRate)
    }

    public var isHiDPI: Bool { pixelWidth > width }

    public var title: String {
        var title = "\(width) × \(height)"
        if isHiDPI {
            title += " (HiDPI)"
        }
        if refreshRate > 0 {
            title += " · \(Int(refreshRate.rounded())) Hz"
        }
        return title
    }

    /// One entry per distinct size, scale and refresh rate (macOS lists many duplicates), largest first.
    /// The current mode always represents its group so the menu can show it as selected.
    static func menuOptions(from modes: [DisplayModeOption], keeping currentID: Int32?) -> [DisplayModeOption] {
        struct GroupKey: Hashable {
            let width: Int, height: Int, isHiDPI: Bool, refresh: Int
        }
        var groups: [GroupKey: DisplayModeOption] = [:]
        for mode in modes {
            let key = GroupKey(width: mode.width, height: mode.height, isHiDPI: mode.isHiDPI, refresh: Int(mode.refreshRate.rounded()))
            if groups[key] == nil || mode.id == currentID {
                groups[key] = mode
            }
        }
        return groups.values.sorted {
            if $0.width != $1.width { return $0.width > $1.width }
            if $0.height != $1.height { return $0.height > $1.height }
            if $0.isHiDPI != $1.isHiDPI { return $0.isHiDPI }
            return $0.refreshRate > $1.refreshRate
        }
    }
}

// DisplayServices delivers these on a background thread with the new level under "value".
private nonisolated func nativeBrightnessCallback(
    center: CFNotificationCenter?,
    observer: UnsafeMutableRawPointer?,
    name: CFNotificationName?,
    object: UnsafeRawPointer?,
    userInfo: CFDictionary?
) {
    guard let observer,
          let value = (userInfo as NSDictionary?)?["value"] as? NSNumber else { return }
    let displayID = CGDirectDisplayID(truncatingIfNeeded: UInt(bitPattern: observer))
    let level = value.floatValue
    Task { @MainActor in
        DisplayHardwareManager.shared.onNativeBrightnessChange?(displayID, level)
    }
}

/// The power manager's message for a lid opening or closing: `kIOPMMessageClamshellStateChange`, a C macro.
private let clamshellStateChangeMessage: UInt32 = 0xE003_4100

// Delivered on the main queue (see `startObservingLid`).
private nonisolated func lidMessageCallback(
    refcon: UnsafeMutableRawPointer?, service: io_service_t, messageType: UInt32, argument: UnsafeMutableRawPointer?
) {
    guard messageType == clamshellStateChangeMessage else { return }
    MainActor.assumeIsolated {
        DisplayHardwareManager.shared.onLidChange?()
    }
}
