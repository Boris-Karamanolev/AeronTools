import AppKit
import CoreGraphics
import Foundation
import Observation
import SwiftUI

// MARK: - ContrastOverlayTone

/// Presets for the screen-wide contrast comfort overlay, modeled after Samsung's Enhanced Comfort,
/// Color Filter, and Extra Dim modes.
///
/// Compositing a translucent mid-tone layer (`P' = (1 - α) * P + α * C`) lifts harsh pure blacks
/// slightly and tames peak whites, compressing extreme contrast ratios to reduce halation and eye fatigue.
nonisolated public enum ContrastOverlayTone: String, CaseIterable, Codable, Identifiable, Sendable {
    case enhancedComfort
    case neutralMatte
    case warmPaper
    case softSage
    case extraDim

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .enhancedComfort: return "Enhanced Comfort"
        case .neutralMatte: return "Neutral Matte"
        case .warmPaper: return "Warm Paper"
        case .softSage: return "Soft Sage"
        case .extraDim: return "Extra Dim"
        }
    }

    public var shortTitle: String {
        switch self {
        case .enhancedComfort: return "Comfort"
        case .neutralMatte: return "Neutral"
        case .warmPaper: return "Paper"
        case .softSage: return "Sage"
        case .extraDim: return "Dim"
        }
    }

    public var subtitle: String {
        switch self {
        case .enhancedComfort:
            return "Soft warm-neutral veil that lifts pitch blacks and tames bright whites."
        case .neutralMatte:
            return "Pure gray contrast softening with no color tint."
        case .warmPaper:
            return "Warm amber paper tint that softens contrast and cuts harsh blue glare."
        case .softSage:
            return "Muted green-gray reading filter for long text and code sessions."
        case .extraDim:
            return "Darkens the screen smoothly below minimum hardware brightness."
        }
    }

    /// sRGB base color composited over the screen.
    public var rgb: (red: Double, green: Double, blue: Double) {
        switch self {
        case .enhancedComfort: return (0.56, 0.52, 0.45)
        case .neutralMatte:    return (0.50, 0.50, 0.50)
        case .warmPaper:       return (0.66, 0.56, 0.40)
        case .softSage:        return (0.45, 0.53, 0.47)
        case .extraDim:        return (0.06, 0.05, 0.04)
        }
    }

    /// Upper opacity cap at 100% strength so the screen always stays crisp and legible.
    public var maxAlpha: Double {
        switch self {
        case .enhancedComfort: return 0.42
        case .neutralMatte:    return 0.42
        case .warmPaper:       return 0.44
        case .softSage:        return 0.40
        case .extraDim:        return 0.72
        }
    }

    public var swatchColor: Color {
        let c = rgb
        return Color(red: c.red, green: c.green, blue: c.blue)
    }

    /// The colour-table blend for this tone at a strength.
    public func veil(for intensity: Float) -> ColorVeil {
        let c = rgb
        return ColorVeil(red: Float(c.red), green: Float(c.green), blue: Float(c.blue),
                         alpha: Float(effectiveAlpha(for: intensity)))
    }

    /// Converts a user-facing 0…1 strength slider into how far every value moves toward the tone's colour.
    public func effectiveAlpha(for intensity: Float) -> Double {
        let clamped = max(0.0, min(1.0, Double(intensity)))
        return clamped * maxAlpha
    }

    /// Resulting sRGB luminance bounds for pure black (`0`) and pure white (`1`) under this tone and strength.
    public func outputBounds(for intensity: Float) -> (blackFloor: Double, whiteCeiling: Double) {
        let alpha = effectiveAlpha(for: intensity)
        let c = rgb
        let luma = 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue
        let blackFloor = alpha * luma
        let whiteCeiling = (1.0 - alpha) + alpha * luma
        return (blackFloor, whiteCeiling)
    }
}

// MARK: - ContrastOverlayScope

nonisolated public enum ContrastOverlayScope: String, CaseIterable, Codable, Identifiable, Sendable {
    case allDisplays
    case builtinOnly
    case externalOnly

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .allDisplays:  return "All displays"
        case .builtinOnly:  return "MacBook screen only"
        case .externalOnly: return "External displays only"
        }
    }

    public func includesDisplay(isBuiltin: Bool) -> Bool {
        switch self {
        case .allDisplays:  return true
        case .builtinOnly:  return isBuiltin
        case .externalOnly: return !isBuiltin
        }
    }
}

// MARK: - ContrastOverlaySchedule

nonisolated public enum ContrastOverlaySchedule {
    /// Returns true when `minuteOfDay` (0..<1440) falls inside `[startMinute, endMinute)`.
    /// Supports overnight ranges such as 21:00 → 07:00 as well as same-day ranges.
    public static func isWithinWindow(minuteOfDay: Int, startMinute: Int, endMinute: Int) -> Bool {
        let now = normalized(minuteOfDay)
        let start = normalized(startMinute)
        let end = normalized(endMinute)
        guard start != end else { return false }
        if start < end {
            return now >= start && now < end
        } else {
            return now >= start || now < end
        }
    }

    private static func normalized(_ minute: Int) -> Int {
        ((minute % 1440) + 1440) % 1440
    }
}

// MARK: - ContrastOverlayAutomation

/// What turns the overlay on and off by itself. It can still be switched by hand in between.
nonisolated public enum ContrastOverlayAutomation: String, CaseIterable, Codable, Identifiable, Sendable {
    case off
    case schedule
    case nightShift

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .off: "Never"
        case .schedule: "On a Schedule"
        case .nightShift: "With Night Shift"
        }
    }
}

// MARK: - ContrastOverlaySettings

nonisolated public struct ContrastOverlaySettings: Codable, Equatable, Sendable {
    public var isEnabled: Bool
    public var tone: ContrastOverlayTone
    public var intensity: Float
    public var scope: ContrastOverlayScope
    public var showCardInPopover: Bool
    public var automation: ContrastOverlayAutomation
    /// Minutes after midnight.
    public var scheduleStartMinutes: Int
    /// Minutes after midnight.
    public var scheduleEndMinutes: Int

    public static let minimumIntensity: Float = 0.05
    public static let maximumIntensity: Float = 1.0

    public static let `default` = ContrastOverlaySettings(
        isEnabled: false,
        tone: .enhancedComfort,
        intensity: 0.35,
        scope: .allDisplays,
        showCardInPopover: true,
        automation: .off,
        scheduleStartMinutes: 21 * 60,
        scheduleEndMinutes: 7 * 60
    )

    public init(
        isEnabled: Bool,
        tone: ContrastOverlayTone,
        intensity: Float,
        scope: ContrastOverlayScope,
        showCardInPopover: Bool,
        automation: ContrastOverlayAutomation,
        scheduleStartMinutes: Int,
        scheduleEndMinutes: Int
    ) {
        self.isEnabled = isEnabled
        self.tone = tone
        self.intensity = Self.clampedIntensity(intensity)
        self.scope = scope
        self.showCardInPopover = showCardInPopover
        self.automation = automation
        self.scheduleStartMinutes = max(0, min(1439, scheduleStartMinutes))
        self.scheduleEndMinutes = max(0, min(1439, scheduleEndMinutes))
    }

    public static func clampedIntensity(_ value: Float) -> Float {
        max(minimumIntensity, min(maximumIntensity, value))
    }
}

nonisolated extension ContrastOverlaySettings {
    private enum CodingKeys: String, CodingKey {
        case isEnabled, tone, intensity, scope, showCardInPopover, automation, scheduleStartMinutes, scheduleEndMinutes
        /// Read only: builds before 1.1.33 saved just whether the schedule was on.
        case scheduleEnabled
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let legacySchedule = try container.decodeIfPresent(Bool.self, forKey: .scheduleEnabled) ?? false
        self.init(
            isEnabled: try container.decode(Bool.self, forKey: .isEnabled),
            tone: try container.decode(ContrastOverlayTone.self, forKey: .tone),
            intensity: try container.decode(Float.self, forKey: .intensity),
            scope: try container.decode(ContrastOverlayScope.self, forKey: .scope),
            showCardInPopover: try container.decode(Bool.self, forKey: .showCardInPopover),
            automation: try container.decodeIfPresent(ContrastOverlayAutomation.self, forKey: .automation)
                ?? (legacySchedule ? .schedule : .off),
            scheduleStartMinutes: try container.decode(Int.self, forKey: .scheduleStartMinutes),
            scheduleEndMinutes: try container.decode(Int.self, forKey: .scheduleEndMinutes)
        )
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(isEnabled, forKey: .isEnabled)
        try container.encode(tone, forKey: .tone)
        try container.encode(intensity, forKey: .intensity)
        try container.encode(scope, forKey: .scope)
        try container.encode(showCardInPopover, forKey: .showCardInPopover)
        try container.encode(automation, forKey: .automation)
        try container.encode(scheduleStartMinutes, forKey: .scheduleStartMinutes)
        try container.encode(scheduleEndMinutes, forKey: .scheduleEndMinutes)
    }
}

// MARK: - ContrastOverlayManager

/// Lays the contrast comfort tone over every screen in scope, through each screen's colour table: no window, so
/// nothing to composite, nothing for a Space switch to drop or stutter over, and nothing in screenshots.
@Observable
@MainActor
public final class ContrastOverlayManager {
    public static let shared = ContrastOverlayManager()

    private static let defaultsKey = "contrastOverlaySettingsV1"

    public private(set) var settings: ContrastOverlaySettings
    public private(set) var activeDisplayCount: Int = 0

    /// The veil each screen's colour table has now, mid-fade included.
    @ObservationIgnored private var appliedVeils: [CGDirectDisplayID: ColorVeil] = [:]
    @ObservationIgnored private var fadeTask: Task<Void, Never>?
    @ObservationIgnored private var scheduleTask: Task<Void, Never>?
    @ObservationIgnored private var lastScheduleInWindow: Bool?
    @ObservationIgnored private var nightShift: NightShiftObserver?
    @ObservationIgnored private var hasStarted = false

    // MARK: Bindable Settings

    public var isEnabled: Bool {
        get { settings.isEnabled }
        set {
            guard newValue != settings.isEnabled else { return }
            updateSettings { $0.isEnabled = newValue }
            syncOverlays(animated: true)
        }
    }

    public var tone: ContrastOverlayTone {
        get { settings.tone }
        set {
            guard newValue != settings.tone else { return }
            updateSettings { $0.tone = newValue }
            syncOverlays(animated: true)
        }
    }

    public var intensity: Float {
        get { settings.intensity }
        set {
            let clamped = ContrastOverlaySettings.clampedIntensity(newValue)
            guard abs(clamped - settings.intensity) > 0.0001 else { return }
            updateSettings { $0.intensity = clamped }
            syncOverlays(animated: false)
        }
    }

    public var scope: ContrastOverlayScope {
        get { settings.scope }
        set {
            guard newValue != settings.scope else { return }
            updateSettings { $0.scope = newValue }
            syncOverlays(animated: true)
        }
    }

    public var showCardInPopover: Bool {
        get { settings.showCardInPopover }
        set {
            guard newValue != settings.showCardInPopover else { return }
            updateSettings { $0.showCardInPopover = newValue }
        }
    }

    public var automation: ContrastOverlayAutomation {
        get { settings.automation }
        set {
            guard newValue != settings.automation else { return }
            updateSettings { $0.automation = newValue }
            startAutomation()
        }
    }

    public var scheduleStartMinutes: Int {
        get { settings.scheduleStartMinutes }
        set {
            let clamped = max(0, min(1439, newValue))
            guard clamped != settings.scheduleStartMinutes else { return }
            updateSettings { $0.scheduleStartMinutes = clamped }
            if automation == .schedule {
                resetSchedule(applyImmediately: true)
            }
        }
    }

    public var scheduleEndMinutes: Int {
        get { settings.scheduleEndMinutes }
        set {
            let clamped = max(0, min(1439, newValue))
            guard clamped != settings.scheduleEndMinutes else { return }
            updateSettings { $0.scheduleEndMinutes = clamped }
            if automation == .schedule {
                resetSchedule(applyImmediately: true)
            }
        }
    }

    public var intensityPercent: Int {
        Int((intensity * 100).rounded())
    }

    public var statusText: String {
        if isEnabled {
            return "\(tone.shortTitle) · \(intensityPercent)%"
        }
        switch automation {
        case .off: return "Off"
        case .schedule: return "Scheduled"
        case .nightShift: return "With Night Shift"
        }
    }

    // MARK: Lifecycle

    private init() {
        if AppDelegate.isRunningTests {
            self.settings = .default
        } else {
            self.settings = Self.loadPersistedSettings()
        }
    }

    public func start() {
        guard !AppDelegate.isRunningTests, !hasStarted else { return }
        hasStarted = true
        installObservers()
        startAutomation()
    }

    public func toggle() {
        isEnabled.toggle()
    }

    public func selectTone(_ newTone: ContrastOverlayTone, enabling: Bool = false) {
        if enabling && !isEnabled {
            updateSettings {
                $0.tone = newTone
                $0.isEnabled = true
            }
            syncOverlays(animated: true)
        } else {
            tone = newTone
        }
    }

    public func prepareForTermination() {
        scheduleTask?.cancel()
        scheduleTask = nil
        nightShift = nil
        fadeTask?.cancel()
        fadeTask = nil
        for id in appliedVeils.keys {
            applyVeil(nil, to: id)
        }
    }

    // MARK: Colour Tables

    private static let fadeSteps = 12
    private static let fadeStepDuration: Duration = .milliseconds(18)

    public func syncOverlays(animated: Bool = false) {
        guard !AppDelegate.isRunningTests else { return }
        fadeTask?.cancel()
        fadeTask = nil

        let target = tone.veil(for: intensity)
        let targetIDs = isEnabled ? matchingDisplayIDs() : []
        // Screens in scope go to the target; screens leaving it fade their own veil out, then drop it.
        var fades: [CGDirectDisplayID: (from: ColorVeil, to: ColorVeil)] = [:]
        for id in targetIDs {
            fades[id] = (appliedVeils[id] ?? target.withAlpha(0), target)
        }
        for (id, veil) in appliedVeils where !targetIDs.contains(id) {
            fades[id] = (veil, veil.withAlpha(0))
        }
        activeDisplayCount = targetIDs.count

        guard animated else {
            for (id, fade) in fades { applyVeil(fade.to, to: id) }
            return
        }
        fadeTask = Task { @MainActor in
            for step in 1...Self.fadeSteps {
                try? await Task.sleep(for: Self.fadeStepDuration)
                guard !Task.isCancelled else { return }
                let progress = Float(step) / Float(Self.fadeSteps)
                for (id, fade) in fades { self.applyVeil(fade.from.blended(to: fade.to, progress), to: id) }
            }
        }
    }

    private func applyVeil(_ veil: ColorVeil?, to displayID: CGDirectDisplayID) {
        let veil = (veil?.alpha ?? 0) > 0 ? veil : nil
        appliedVeils[displayID] = veil
        DisplayHardwareManager.shared.setColorVeil(veil, for: displayID)
    }

    private func matchingDisplayIDs() -> Set<CGDirectDisplayID> {
        Set(NSScreen.screens.compactMap { screen in
            guard let id = screen.displayID,
                  // Never veil Aeron Tools' own Wireless Virtual Display.
                  !VirtualDisplayManager.isVirtualDisplay(id),
                  scope.includesDisplay(isBuiltin: CGDisplayIsBuiltin(id) != 0) else { return nil }
            return id
        })
    }

    // MARK: Observers

    private func installObservers() {
        let defaultCenter = NotificationCenter.default
        defaultCenter.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { @MainActor in
                ContrastOverlayManager.shared.syncOverlays(animated: false)
            }
        }

        let workspaceCenter = NSWorkspace.shared.notificationCenter
        for name in [NSWorkspace.didWakeNotification, NSWorkspace.screensDidWakeNotification] {
            workspaceCenter.addObserver(forName: name, object: nil, queue: .main) { _ in
                Task { @MainActor in
                    let manager = ContrastOverlayManager.shared
                    manager.evaluateScheduleTransition()
                    manager.scheduleNextTransition()
                    manager.syncOverlays(animated: false)
                }
            }
        }

        for name in [Notification.Name.NSSystemClockDidChange, .NSSystemTimeZoneDidChange] {
            defaultCenter.addObserver(forName: name, object: nil, queue: .main) { _ in
                Task { @MainActor in
                    let manager = ContrastOverlayManager.shared
                    manager.evaluateScheduleTransition()
                    manager.scheduleNextTransition()
                }
            }
        }
    }

    // MARK: Automation

    /// Hands the switch to the chosen automation and applies it now. Each one waits for an event (a timer set
    /// for the next boundary, or Night Shift's own notification), so none polls.
    private func startAutomation() {
        scheduleTask?.cancel()
        scheduleTask = nil
        nightShift = nil
        switch automation {
        case .off:
            syncOverlays(animated: false)
        case .schedule:
            resetSchedule(applyImmediately: true)
        case .nightShift:
            nightShift = NightShiftObserver { isOn in
                ContrastOverlayManager.shared.isEnabled = isOn
            }
            if let nightShift, nightShift.isOn != isEnabled {
                isEnabled = nightShift.isOn
            } else {
                syncOverlays(animated: false)
            }
        }
    }

    private func resetSchedule(applyImmediately: Bool) {
        scheduleTask?.cancel()
        scheduleTask = nil
        lastScheduleInWindow = nil

        guard automation == .schedule else { return }

        let nowMinutes = BrightnessSchedule.minuteOfDay(Date())
        let inWindow = ContrastOverlaySchedule.isWithinWindow(
            minuteOfDay: nowMinutes,
            startMinute: scheduleStartMinutes,
            endMinute: scheduleEndMinutes
        )
        lastScheduleInWindow = inWindow
        if applyImmediately && isEnabled != inWindow {
            isEnabled = inWindow
        } else {
            syncOverlays(animated: false)
        }
        scheduleNextTransition()
    }

    private func evaluateScheduleTransition() {
        guard automation == .schedule else { return }
        let nowMinutes = BrightnessSchedule.minuteOfDay(Date())
        let inWindow = ContrastOverlaySchedule.isWithinWindow(
            minuteOfDay: nowMinutes,
            startMinute: scheduleStartMinutes,
            endMinute: scheduleEndMinutes
        )
        if lastScheduleInWindow != inWindow {
            lastScheduleInWindow = inWindow
            isEnabled = inWindow
        }
    }

    /// Sleeps until the next start or end boundary so the schedule needs zero polling.
    private func scheduleNextTransition() {
        scheduleTask?.cancel()
        scheduleTask = nil
        guard automation == .schedule, !AppDelegate.isRunningTests else { return }

        let now = Date()
        let next = [scheduleStartMinutes, scheduleEndMinutes].compactMap { minutes in
            Calendar.current.nextDate(
                after: now,
                matching: DateComponents(hour: minutes / 60, minute: minutes % 60),
                matchingPolicy: .nextTime
            )
        }.min()
        guard let next else { return }

        scheduleTask = Task { @MainActor in
            // Sleep 1s past the boundary so the minute-of-day check lands cleanly on the new side.
            let delay = max(1, next.timeIntervalSince(now) + 1)
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled else { return }
            self.evaluateScheduleTransition()
            self.scheduleNextTransition()
        }
    }

    // MARK: Persistence

    private func updateSettings(_ mutate: (inout ContrastOverlaySettings) -> Void) {
        var next = settings
        mutate(&next)
        next.intensity = ContrastOverlaySettings.clampedIntensity(next.intensity)
        guard next != settings else { return }
        settings = next
        guard !AppDelegate.isRunningTests else { return }
        if let data = try? JSONEncoder().encode(next) {
            UserDefaults.standard.set(data, forKey: Self.defaultsKey)
        }
    }

    private static func loadPersistedSettings() -> ContrastOverlaySettings {
        guard let data = UserDefaults.standard.data(forKey: defaultsKey),
              let decoded = try? JSONDecoder().decode(ContrastOverlaySettings.self, from: data) else {
            return .default
        }
        return decoded
    }
}
