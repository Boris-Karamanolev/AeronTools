import CoreGraphics
import Foundation
import Testing
@testable import AeronTools

// MARK: - Touch requests

@Suite("Touch requests from a viewer are validated before they reach the system")
struct TouchRequestValidationTests {
    private func request(_ target: String, body: String = "") -> ParsedHTTPRequest {
        let raw = "POST \(target) HTTP/1.1\r\nHost: 192.168.1.20:8080\r\nContent-Length: \(body.utf8.count)\r\n\r\n\(body)"
        return HTTPRequestParser.parse(from: Data(raw.utf8))!
    }

    /// Everything `Double.init` reads as not finite, including a number too large to hold.
    private let notFinite = ["nan", "NaN", "-nan", "inf", "-inf", "+inf", "infinity", "-Infinity", "1e999", "-1e999"]

    @Test("A request the viewer page sends is read as it was sent")
    func ordinaryRequest() {
        let move = TouchEventPayload.parse(request("/api/touch?k=x&t=move&x=0.3750&y=0.8125"))
        #expect(move == TouchEventPayload(type: "move", x: 0.375, y: 0.8125, deltaX: nil, deltaY: nil))

        let scroll = TouchEventPayload.parse(request("/api/touch?k=x&t=scroll&x=0.5&y=0.5&dx=-12&dy=40"))
        #expect(scroll == TouchEventPayload(type: "scroll", x: 0.5, y: 0.5, deltaX: -12, deltaY: 40))
    }

    @Test("A value that is not finite is refused in every field", arguments: ["x", "y", "dx", "dy"])
    func nonFiniteRefused(field: String) {
        for bad in notFinite {
            var fields = ["x": "0.5", "y": "0.5", "dx": "1", "dy": "1"]
            fields[field] = bad
            let query = ["x", "y", "dx", "dy"].map { "\($0)=\(fields[$0]!)" }.joined(separator: "&")
            #expect(TouchEventPayload.parse(request("/api/touch?k=x&t=scroll&\(query)")) == nil, "\(field)=\(bad)")
        }
    }

    @Test("A delta that is not a number is refused rather than read as no delta")
    func malformedDeltaRefused() {
        #expect(TouchEventPayload.parse(request("/api/touch?t=scroll&x=0&y=0&dy=fast")) == nil)
        #expect(TouchEventPayload.parse(request("/api/touch?t=scroll&x=0&y=0&dx=&dy=1")) == nil)
    }

    @Test("Finite extremes are held to the canvas and to the largest scroll step")
    func extremesClamped() {
        // The request that used to end the process.
        let huge = TouchEventPayload.parse(request("/api/touch?k=x&t=scroll&x=0&y=0&dy=1e99"))
        #expect(huge == TouchEventPayload(type: "scroll", x: 0, y: 0, deltaX: nil, deltaY: 10_000))

        let negative = TouchEventPayload.parse(request("/api/touch?t=scroll&x=-1e99&y=1e99&dx=-1e99&dy=-1.7976931348623157e308"))
        #expect(negative == TouchEventPayload(type: "scroll", x: 0, y: 1, deltaX: -10_000, deltaY: -10_000))

        let justOver = TouchEventPayload.parse(request("/api/touch?t=scroll&x=0&y=0&dx=2147483648&dy=-2147483649"))
        #expect(justOver?.deltaX == 10_000)
        #expect(justOver?.deltaY == -10_000)
    }

    @Test("A JSON body goes through the same checks")
    func jsonBody() {
        let fine = TouchEventPayload.parse(request("/api/touch", body: #"{"type":"click","x":0.5,"y":0.25}"#))
        #expect(fine == TouchEventPayload(type: "click", x: 0.5, y: 0.25, deltaX: nil, deltaY: nil))

        let huge = TouchEventPayload.parse(request("/api/touch", body: #"{"type":"scroll","x":7,"y":-7,"deltaX":-1e99,"deltaY":1e99}"#))
        #expect(huge == TouchEventPayload(type: "scroll", x: 1, y: 0, deltaX: -10_000, deltaY: 10_000))

        // JSON has no NaN or infinity; a number too large for a Double must not get through as one.
        for body in [
            #"{"type":"scroll","x":0,"y":0,"deltaY":1e999}"#,
            #"{"type":"scroll","x":-1e999,"y":0}"#,
            #"{"type":"scroll","x":0,"y":0,"deltaY":NaN}"#,
            #"{"type":"scroll","x":0,"y":0,"deltaY":Infinity}"#,
            #"{"type":"scroll","x":"0","y":0}"#,
            #"{"type":"scroll"}"#
        ] {
            let parsed = TouchEventPayload.parse(request("/api/touch", body: body))
            if let parsed {
                #expect(parsed.x.isFinite && parsed.y.isFinite, "\(body)")
                #expect(abs(parsed.deltaY ?? 0) <= 10_000, "\(body)")
            }
        }
    }

    @Test("Converting a scroll delta to pixels never traps")
    func scrollPixels() {
        #expect(TouchEventPayload.scrollPixels(nil) == 0)
        #expect(TouchEventPayload.scrollPixels(.nan) == 0)
        #expect(TouchEventPayload.scrollPixels(.signalingNaN) == 0)
        #expect(TouchEventPayload.scrollPixels(.infinity) == 0)
        #expect(TouchEventPayload.scrollPixels(-.infinity) == 0)
        #expect(TouchEventPayload.scrollPixels(1e99) == 10_000)
        #expect(TouchEventPayload.scrollPixels(-1e99) == -10_000)
        #expect(TouchEventPayload.scrollPixels(.greatestFiniteMagnitude) == 10_000)
        #expect(TouchEventPayload.scrollPixels(-.greatestFiniteMagnitude) == -10_000)
        #expect(TouchEventPayload.scrollPixels(Double(Int32.max) + 1) == 10_000)
        #expect(TouchEventPayload.scrollPixels(Double(Int32.min) - 1) == -10_000)
        #expect(TouchEventPayload.scrollPixels(2.5) == 3)
        #expect(TouchEventPayload.scrollPixels(-41.4) == -41)
    }
}

// MARK: - Touch injection

/// Collects what an injector would have posted to the system.
private final class PointerEventLog: @unchecked Sendable {
    private let lock = NSLock()
    private var recorded: [PointerEvent] = []

    func record(_ event: PointerEvent) {
        lock.withLock { recorded.append(event) }
    }

    var events: [PointerEvent] {
        lock.withLock { recorded }
    }

    func count(of type: CGEventType) -> Int {
        events.filter {
            if case .mouse(type, _, _, _) = $0 { return true }
            return false
        }.count
    }
}

private final class ViewerPresence: @unchecked Sendable {
    private let lock = NSLock()
    private var present = true

    var isPresent: Bool {
        get { lock.withLock { present } }
        set { lock.withLock { present = newValue } }
    }
}

@Suite("Touch injection never traps and never leaves the left button held")
struct TouchInjectionTests {
    private let display: CGDirectDisplayID = 77
    private let frame = CGRect(x: 100, y: 50, width: 1000, height: 500)

    private func makeInjector(
        log: PointerEventLog,
        viewers: ViewerPresence = ViewerPresence(),
        viewerCheckInterval: TimeInterval = 60
    ) -> TouchInjectionManager {
        let frame = self.frame
        let display = self.display
        let injector = TouchInjectionManager(
            hasActiveViewers: { viewers.isPresent },
            viewerCheckInterval: viewerCheckInterval,
            displayBounds: { $0 == display ? frame : .zero },
            eventSink: { log.record($0) }
        )
        injector.updateTarget(displayID: display, isEnabled: true)
        return injector
    }

    private func payload(_ type: String, dx: Double? = nil, dy: Double? = nil) -> TouchEventPayload {
        TouchEventPayload(type: type, x: 0.5, y: 0.5, deltaX: dx, deltaY: dy)
    }

    private let center = CGPoint(x: 600, y: 300)

    @Test("A scroll with huge deltas is clamped and posted")
    func hugeScrollIsClamped() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("scroll", dx: -1e99, dy: 1e99))
        injector.injectTouch(payload("scroll", dx: -.greatestFiniteMagnitude, dy: .greatestFiniteMagnitude))
        injector.waitUntilIdle()
        let scroll = PointerEvent.scroll(dy: 10_000, dx: -10_000)
        let move = PointerEvent.mouse(.mouseMoved, at: center, button: .left)
        #expect(log.events == [move, scroll, move, scroll])
    }

    @Test("A payload with a value that is not finite posts nothing, whatever built it")
    func nonFiniteIsDropped() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("scroll", dy: .nan))
        injector.injectTouch(payload("scroll", dx: .infinity))
        injector.injectTouch(payload("scroll", dy: -.infinity))
        injector.injectTouch(TouchEventPayload(type: "down", x: .nan, y: 0.5, deltaX: nil, deltaY: nil))
        injector.injectTouch(TouchEventPayload(type: "click", x: 0.5, y: .infinity, deltaX: nil, deltaY: nil))
        injector.waitUntilIdle()
        #expect(log.events.isEmpty)
    }

    @Test("A press, drag and release is posted as before")
    func pressDragRelease() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("down"))
        injector.injectTouch(TouchEventPayload(type: "move", x: 1, y: 1, deltaX: nil, deltaY: nil))
        injector.injectTouch(TouchEventPayload(type: "up", x: 1, y: 1, deltaX: nil, deltaY: nil))
        injector.injectTouch(payload("move"))
        injector.waitUntilIdle()
        let corner = CGPoint(x: 1100, y: 550)
        #expect(log.events == [
            .mouse(.mouseMoved, at: center, button: .left),
            .mouse(.leftMouseDown, at: center, button: .left),
            .mouse(.leftMouseDragged, at: corner, button: .left),
            .mouse(.leftMouseUp, at: corner, button: .left),
            .mouse(.mouseMoved, at: center, button: .left)
        ])
        // Nothing is held any more, so there is nothing to release.
        injector.releaseHeldButtonAndWait()
        #expect(log.count(of: .leftMouseUp) == 1)
    }

    @Test("Turning touch off releases a held button, once")
    func disablingReleases() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("down"))
        injector.updateTarget(displayID: display, isEnabled: false)
        // The viewer's own "up" is dropped now that touch is off.
        injector.injectTouch(payload("up"))
        injector.updateTarget(displayID: display, isEnabled: false)
        injector.waitUntilIdle()
        #expect(log.events.last == .mouse(.leftMouseUp, at: center, button: .left))
        #expect(log.count(of: .leftMouseUp) == 1)
    }

    @Test("Moving to another display releases a held button where it was pressed")
    func retargetingReleases() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("down"))
        injector.updateTarget(displayID: 78, isEnabled: true)
        injector.waitUntilIdle()
        #expect(log.events.last == .mouse(.leftMouseUp, at: center, button: .left))
    }

    @Test("Setting the same target again leaves a held button alone")
    func sameTargetKeepsHolding() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("down"))
        injector.updateTarget(displayID: display, isEnabled: true)
        injector.waitUntilIdle()
        #expect(log.count(of: .leftMouseUp) == 0)
        injector.releaseHeldButtonAndWait()
    }

    @Test("A session that stops releases a held button before it returns")
    func stoppingReleases() {
        let log = PointerEventLog()
        let injector = makeInjector(log: log)
        injector.injectTouch(payload("down"))
        injector.releaseHeldButtonAndWait()
        #expect(log.events.last == .mouse(.leftMouseUp, at: center, button: .left))
        injector.releaseHeldButtonAndWait()
        #expect(log.count(of: .leftMouseUp) == 1)
    }

    @Test("A viewer that disconnects mid-press has the button released for it")
    func viewerLeavingReleases() async throws {
        let log = PointerEventLog()
        let viewers = ViewerPresence()
        let injector = makeInjector(log: log, viewers: viewers, viewerCheckInterval: 0.02)
        injector.injectTouch(payload("down"))

        // Still watching: the press is held across several checks.
        try await Task.sleep(for: .milliseconds(150))
        injector.waitUntilIdle()
        #expect(log.count(of: .leftMouseUp) == 0)

        viewers.isPresent = false
        for _ in 0..<200 where log.count(of: .leftMouseUp) == 0 {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(log.events.last == .mouse(.leftMouseUp, at: center, button: .left))

        // The check ends with the press.
        try await Task.sleep(for: .milliseconds(100))
        injector.waitUntilIdle()
        #expect(log.count(of: .leftMouseUp) == 1)
    }
}
