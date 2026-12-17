import AppKit
import QuartzCore

/// Glides a wheel mouse's steps the way a trackpad scrolls, for every mouse.
///
/// A wheel step reaches apps as one jump of a few lines. This takes each step, swallows it, and posts the same distance
/// as a short ease-out glide of pixel scrolls, one per frame of the screen's refresh. Trackpads, Magic Mouse and the
/// MX Master's own smooth scrolling already send continuous scrolls, so they pass untouched, as does a scroll with a
/// modifier key held (zooming, horizontal scrolling). Needs Accessibility, like the media keys.
///
/// Costs nothing between scrolls: the event tap sees only scroll events, and the frame clock runs only during a glide.
@MainActor
final class SmoothScrollController {
    static let shared = SmoothScrollController()

    private var glide: WheelGlide?
    private var screenObserver: NSObjectProtocol?

    private init() {
        AccessibilityPermission.shared.onChange { [weak self] in
            guard let self, self.isEnabled else { return }
            AccessibilityPermission.shared.isGranted ? self.start() : self.stop()
        }
    }

    var isEnabled: Bool {
        get { AppPreferencesStore.shared.values.smoothWheelScrolling }
        set {
            AppPreferencesStore.shared.update { $0.smoothWheelScrolling = newValue }
            apply()
        }
    }

    /// Starts or stops to match the setting, as at launch.
    func apply() {
        isEnabled ? start() : stop()
    }

    private func start() {
        guard glide == nil else { return }
        let permission = AccessibilityPermission.shared
        permission.request()
        // Started again from the permission change handler once the user grants access.
        guard permission.isGranted, let screen = NSScreen.screens.first else { return }
        glide = WheelGlide(paceTo: screen)
        // The frame clock follows the main screen, so a new arrangement gets a new one.
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                let controller = SmoothScrollController.shared
                guard controller.glide != nil else { return }
                controller.stop()
                controller.start()
            }
        }
    }

    private func stop() {
        glide?.stop()
        glide = nil
        if let screenObserver {
            NotificationCenter.default.removeObserver(screenObserver)
        }
        screenObserver = nil
    }
}

// MARK: - WheelGlide

/// The event tap and the glide, on a thread of their own so that a busy main thread never holds a scroll back.
/// Everything below `init` runs on that thread.
nonisolated final class WheelGlide: NSObject, @unchecked Sendable {
    /// One line of a wheel step, in pixels: what Safari and Chrome already scroll for it.
    static let pixelsPerLine = 40.0
    /// How quickly a glide settles: it covers about 95% of its distance in three times this.
    static let easing = 0.07
    /// Marks the scrolls this posts, so the tap lets them through.
    private static let marker: Int64 = 0x4145_524F_4E53

    private let link: CADisplayLink
    private let source = CGEventSource(stateID: .privateState)
    private var tap: CFMachPort?
    private var runLoop: CFRunLoop?
    /// Pixels still to scroll, and the fraction of one not posted yet; x is horizontal.
    private var remaining = (x: 0.0, y: 0.0)
    private var carry = (x: 0.0, y: 0.0)

    @MainActor
    init(paceTo screen: NSScreen) {
        // A display link is made on the main thread, then run from the glide's own.
        let target = Target()
        link = screen.displayLink(target: target, selector: #selector(Target.frame(_:)))
        super.init()
        target.glide = self
        self.link.isPaused = true
        let fastest = Float(screen.maximumFramesPerSecond)
        self.link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: fastest, preferred: fastest)
        source?.userData = Self.marker

        let ready = DispatchSemaphore(value: 0)
        let thread = Thread { [self] in
            run(signalling: ready)
        }
        thread.name = "Smooth scrolling"
        thread.qualityOfService = .userInteractive
        thread.start()
        ready.wait()
    }

    /// Ends the thread. Safe from any thread.
    func stop() {
        guard let runLoop else { return }
        CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue) { [self] in
            link.invalidate()
            if let tap {
                CGEvent.tapEnable(tap: tap, enable: false)
                // Releasing the port alone leaves the tap registered with the window server.
                CFMachPortInvalidate(tap)
            }
            tap = nil
            CFRunLoopStop(CFRunLoopGetCurrent())
        }
        CFRunLoopWakeUp(runLoop)
    }

    private func run(signalling ready: DispatchSemaphore) {
        let mask = CGEventMask(1 << CGEventType.scrollWheel.rawValue)
        guard let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: wheelTapCallback,
            userInfo: Unmanaged.passUnretained(self).toOpaque()
        ) else {
            Task { @MainActor in dlog("Smooth scrolling: couldn't create the event tap") }
            link.invalidate()
            ready.signal()
            return
        }
        self.tap = tap
        runLoop = CFRunLoopGetCurrent()
        CFRunLoopAddSource(runLoop, CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0), .commonModes)
        link.add(to: .current, forMode: .common)
        ready.signal()
        CFRunLoopRun()
    }

    /// Returns false to let the scroll through, true when it's swallowed and will be glided instead.
    fileprivate func take(_ event: CGEvent) -> Bool {
        guard event.getIntegerValueField(.eventSourceUserData) != Self.marker,
              event.getIntegerValueField(.scrollWheelEventIsContinuous) == 0,
              event.flags.intersection([.maskCommand, .maskControl, .maskAlternate, .maskShift]).isEmpty else {
            return false
        }
        let lines = (
            x: event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2),
            y: event.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1)
        )
        guard lines.x != 0 || lines.y != 0 else { return false }
        // Turning the wheel back stops the glide at once instead of first finishing it.
        remaining.x = Self.add(lines.x * Self.pixelsPerLine, to: remaining.x)
        remaining.y = Self.add(lines.y * Self.pixelsPerLine, to: remaining.y)
        link.isPaused = false
        return true
    }

    static func add(_ pixels: Double, to remaining: Double) -> Double {
        pixels == 0 ? remaining : (pixels * remaining < 0 ? pixels : remaining + pixels)
    }

    fileprivate func frame(_ link: CADisplayLink) {
        let interval = max(link.targetTimestamp - link.timestamp, 1.0 / 240)
        let share = 1 - exp(-interval / Self.easing)
        let x = Self.advance(&remaining.x, carry: &carry.x, by: share)
        let y = Self.advance(&remaining.y, carry: &carry.y, by: share)
        if x != 0 || y != 0,
           let event = CGEvent(
               scrollWheelEvent2Source: source, units: .pixel, wheelCount: 2,
               wheel1: y, wheel2: x, wheel3: 0
           ) {
            event.post(tap: .cgSessionEventTap)
        }
        if remaining.x == 0, remaining.y == 0 {
            link.isPaused = true
        }
    }

    /// Moves one axis its share of what's left, and returns the whole pixels to post. A fraction waits for the next
    /// frame; the last frame rounds it off, so a glide posts its full distance.
    static func advance(_ remaining: inout Double, carry: inout Double, by share: Double) -> Int32 {
        let move = abs(remaining) < 1 ? remaining : remaining * share
        remaining -= move
        let total = carry + move
        let whole = remaining == 0 ? total.rounded() : total.rounded(.towardZero)
        carry = remaining == 0 ? 0 : total - whole
        return Int32(whole)
    }

    fileprivate func reenableTap() {
        if let tap {
            CGEvent.tapEnable(tap: tap, enable: true)
        }
    }

    /// The display link's target, kept apart so that the link (which retains its target) doesn't keep the glide alive.
    private final class Target: NSObject {
        weak var glide: WheelGlide?

        @objc func frame(_ link: CADisplayLink) {
            glide?.frame(link)
        }
    }
}

// Runs on the glide's thread, whose run loop holds the tap.
private nonisolated func wheelTapCallback(
    proxy: CGEventTapProxy,
    type: CGEventType,
    event: CGEvent,
    userInfo: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    guard let userInfo else { return Unmanaged.passUnretained(event) }
    let glide = Unmanaged<WheelGlide>.fromOpaque(userInfo).takeUnretainedValue()
    switch type {
    case .tapDisabledByTimeout, .tapDisabledByUserInput:
        glide.reenableTap()
        return Unmanaged.passUnretained(event)
    case .scrollWheel:
        return glide.take(event) ? nil : Unmanaged.passUnretained(event)
    default:
        return Unmanaged.passUnretained(event)
    }
}
