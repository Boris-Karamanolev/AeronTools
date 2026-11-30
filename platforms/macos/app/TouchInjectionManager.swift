import Foundation
import CoreGraphics
import ApplicationServices

// MARK: - Touch & Pointer Event Injection Engine

/// One pointer event the injector posts.
nonisolated enum PointerEvent: Equatable, Sendable {
    /// `clickCount` is set for the clicks of a double click; 0 leaves the system's own count.
    case mouse(CGEventType, at: CGPoint, button: CGMouseButton, clickCount: Int = 0)
    /// Pixels, vertical first, as `CGEvent` takes them.
    case scroll(dy: Int32, dx: Int32)
}

/// Translates normalized `(0.0...1.0)` web canvas coordinates from a Tesla, iPad, or desktop browser
/// into global CoreGraphics display coordinates for the specific virtual display and posts `CGEvent`s.
nonisolated final class TouchInjectionManager: @unchecked Sendable {
    private let eventQueue = DispatchQueue(label: "com.aeronlabs.aerontools.touch", qos: .userInteractive)
    private let eventSource = CGEventSource(stateID: .hidSystemState)
    private let hasActiveViewers: @Sendable () -> Bool
    private let viewerCheckInterval: TimeInterval
    private let displayBounds: @Sendable (CGDirectDisplayID) -> CGRect
    /// Where events go instead of the system; only tests set it.
    private let eventSink: (@Sendable (PointerEvent) -> Void)?

    private let configLock = NSLock()
    private var _targetDisplayID: CGDirectDisplayID = CGMainDisplayID()
    private var _isEnabled: Bool = true

    // Only touched on `eventQueue`.
    private var isLeftButtonDown = false
    /// Where the pointer last was, so a button released without the viewer goes up where it was held.
    private var lastPoint: CGPoint = .zero
    /// Bumped by every press, so the watch started for an earlier press ends.
    private var pressGeneration: UInt64 = 0
    private var cachedDisplayID: CGDirectDisplayID = 0
    private var cachedBounds: CGRect = .zero
    private var lastBoundsCheckTime: CFAbsoluteTime = 0

    /// - Parameters:
    ///   - hasActiveViewers: Asked on the injector's queue while the left button is held. Once it answers
    ///     false the button is released: the viewer that pressed it is gone and can't send the "up".
    ///   - viewerCheckInterval: How often that is asked.
    ///   - displayBounds: A display's frame in global coordinates.
    ///   - eventSink: Receives the events instead of the system. For tests.
    init(
        hasActiveViewers: @escaping @Sendable () -> Bool = { true },
        viewerCheckInterval: TimeInterval = 1,
        displayBounds: @escaping @Sendable (CGDirectDisplayID) -> CGRect = { CGDisplayBounds($0) },
        eventSink: (@Sendable (PointerEvent) -> Void)? = nil
    ) {
        self.hasActiveViewers = hasActiveViewers
        self.viewerCheckInterval = viewerCheckInterval
        self.displayBounds = displayBounds
        self.eventSink = eventSink
    }

    /// Points the injector at a display. Turning touch off or moving to another display releases a
    /// held button first: the viewer's own "up" would be dropped, or land on the wrong screen.
    func updateTarget(displayID: CGDirectDisplayID?, isEnabled: Bool) {
        let newTarget = displayID ?? CGMainDisplayID()
        configLock.lock()
        let changed = _targetDisplayID != newTarget || (_isEnabled && !isEnabled)
        _targetDisplayID = newTarget
        _isEnabled = isEnabled
        configLock.unlock()
        if changed {
            releaseHeldButton()
        }
    }

    /// Fast-path injection directly from the network queue without hopping through `@MainActor`.
    func injectTouch(_ payload: TouchEventPayload) {
        configLock.lock()
        let enabled = _isEnabled
        let targetID = _targetDisplayID
        configLock.unlock()

        // The server only passes on sanitized payloads; this is the last stop before the system.
        guard enabled, let payload = payload.sanitized() else { return }
        eventQueue.async { [weak self] in
            self?.performInject(payload, intoDisplay: targetID)
        }
    }

    /// Lets go of the left button if a viewer left it held. Queued behind the events already accepted.
    func releaseHeldButton() {
        eventQueue.async { [weak self] in
            self?.releaseIfHeld()
        }
    }

    /// The same, finished before it returns: for a session that is ending, or the app quitting.
    func releaseHeldButtonAndWait() {
        eventQueue.sync { releaseIfHeld() }
    }

    /// Returns once every event accepted so far has been posted.
    func waitUntilIdle() {
        eventQueue.sync {}
    }

    private func releaseIfHeld() {
        guard isLeftButtonDown else { return }
        isLeftButtonDown = false
        emit(.mouse(.leftMouseUp, at: lastPoint, button: .left))
    }

    /// While the button stays down from this press, keeps asking whether anyone is still watching.
    private func watchViewers(press: UInt64) {
        eventQueue.asyncAfter(deadline: .now() + viewerCheckInterval) { [weak self] in
            guard let self, self.isLeftButtonDown, self.pressGeneration == press else { return }
            if self.hasActiveViewers() {
                self.watchViewers(press: press)
            } else {
                self.releaseIfHeld()
            }
        }
    }

    private func emit(_ event: PointerEvent) {
        if let eventSink {
            eventSink(event)
            return
        }
        switch event {
        case .mouse(let type, let point, let button, let clickCount):
            guard let mouse = CGEvent(
                mouseEventSource: eventSource,
                mouseType: type,
                mouseCursorPosition: point,
                mouseButton: button
            ) else {
                return
            }
            if clickCount > 0 {
                mouse.setIntegerValueField(.mouseEventClickState, value: Int64(clickCount))
            }
            mouse.post(tap: .cghidEventTap)
        case .scroll(let dy, let dx):
            CGEvent(
                scrollWheelEvent2Source: eventSource,
                units: .pixel,
                wheelCount: 2,
                wheel1: dy,
                wheel2: dx,
                wheel3: 0
            )?.post(tap: .cghidEventTap)
        }
    }

    private func bounds(for displayID: CGDirectDisplayID) -> CGRect {
        let now = CFAbsoluteTimeGetCurrent()
        if displayID == cachedDisplayID, cachedBounds.width > 0, (now - lastBoundsCheckTime) < 2.0 {
            return cachedBounds
        }
        let fresh = displayBounds(displayID)
        cachedDisplayID = displayID
        cachedBounds = fresh
        lastBoundsCheckTime = now
        return fresh
    }

    private func performInject(_ payload: TouchEventPayload, intoDisplay displayID: CGDirectDisplayID) {
        let rect = bounds(for: displayID)
        guard rect.width > 0, rect.height > 0 else {
            // The display is gone, and with it the place the viewer's "up" would have landed.
            releaseIfHeld()
            return
        }

        let globalPoint = CGPoint(
            x: rect.origin.x + CGFloat(payload.x) * rect.width,
            y: rect.origin.y + CGFloat(payload.y) * rect.height
        )
        lastPoint = globalPoint

        switch payload.type {
        case "down":
            isLeftButtonDown = true
            pressGeneration &+= 1
            emit(.mouse(.mouseMoved, at: globalPoint, button: .left))
            emit(.mouse(.leftMouseDown, at: globalPoint, button: .left))
            watchViewers(press: pressGeneration)

        case "move":
            emit(.mouse(isLeftButtonDown ? .leftMouseDragged : .mouseMoved, at: globalPoint, button: .left))

        case "up":
            isLeftButtonDown = false
            emit(.mouse(.leftMouseUp, at: globalPoint, button: .left))

        case "click":
            isLeftButtonDown = false
            emit(.mouse(.leftMouseDown, at: globalPoint, button: .left))
            emit(.mouse(.leftMouseUp, at: globalPoint, button: .left))

        case "doubleClick":
            isLeftButtonDown = false
            for clickCount in 1...2 {
                emit(.mouse(.leftMouseDown, at: globalPoint, button: .left, clickCount: clickCount))
                emit(.mouse(.leftMouseUp, at: globalPoint, button: .left, clickCount: clickCount))
            }

        case "rightClick":
            // Ensure any held left button from a long-press gesture is cleanly released first
            releaseIfHeld()
            emit(.mouse(.rightMouseDown, at: globalPoint, button: .right))
            emit(.mouse(.rightMouseUp, at: globalPoint, button: .right))

        case "scroll":
            emit(.mouse(.mouseMoved, at: globalPoint, button: .left))
            emit(.scroll(
                dy: TouchEventPayload.scrollPixels(payload.deltaY),
                dx: TouchEventPayload.scrollPixels(payload.deltaX)
            ))

        default:
            break
        }
    }
}
