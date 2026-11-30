import Foundation
import Network

// MARK: - Pure HTTP Request Parser (Testable)

nonisolated struct ParsedHTTPRequest: Sendable, Equatable {
    let method: String
    let path: String
    let queryItems: [String: String]
    let headers: [String: String]
    let body: Data
    let totalConsumedBytes: Int
}

nonisolated enum HTTPRequestParser {
    private static let headerDelimiter = Data("\r\n\r\n".utf8)

    /// Attempts to parse a single complete HTTP/1.1 request from the front of `buffer`.
    /// Returns `nil` if more bytes are needed (e.g., headers incomplete or `Content-Length` body not yet fully received).
    static func parse(from buffer: Data) -> ParsedHTTPRequest? {
        guard let headerEndRange = buffer.range(of: headerDelimiter) else {
            return nil
        }

        let headerData = buffer[buffer.startIndex..<headerEndRange.lowerBound]
        guard let headerString = String(data: headerData, encoding: .utf8) else {
            return nil
        }

        let lines = headerString.split(omittingEmptySubsequences: true, whereSeparator: \.isNewline)
        guard let requestLine = lines.first else { return nil }

        let parts = requestLine.split(separator: " ", omittingEmptySubsequences: true)
        guard parts.count >= 2 else { return nil }

        let method = String(parts[0]).uppercased()
        let rawTargetSub = parts[1]

        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let val = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            headers[key] = val
        }

        let contentLength = Int(headers["content-length"] ?? "0") ?? 0
        let bodyStartIndex = headerEndRange.upperBound
        let totalRequiredBytes = (bodyStartIndex - buffer.startIndex) + max(0, contentLength)
        guard buffer.count >= totalRequiredBytes else {
            return nil
        }

        let bodyEndIndex = buffer.index(bodyStartIndex, offsetBy: max(0, contentLength))
        let body = contentLength > 0 ? buffer.subdata(in: bodyStartIndex..<bodyEndIndex) : Data()

        // Fast-path target & query string slicing (avoids URLComponents heap allocations)
        let path: String
        var queryItems: [String: String] = [:]
        if let qIndex = rawTargetSub.firstIndex(of: "?") {
            path = String(rawTargetSub[..<qIndex])
            let querySub = rawTargetSub[rawTargetSub.index(after: qIndex)...]
            var pairStart = querySub.startIndex
            while pairStart < querySub.endIndex {
                let pairEnd = querySub[pairStart...].firstIndex(of: "&") ?? querySub.endIndex
                let pair = querySub[pairStart..<pairEnd]
                if let eq = pair.firstIndex(of: "=") {
                    let k = String(pair[..<eq])
                    let v = String(pair[pair.index(after: eq)...])
                    if !k.isEmpty {
                        queryItems[k] = v
                    }
                }
                if pairEnd == querySub.endIndex { break }
                pairStart = querySub.index(after: pairEnd)
            }
        } else {
            path = String(rawTargetSub)
        }

        return ParsedHTTPRequest(
            method: method,
            path: path,
            queryItems: queryItems,
            headers: headers,
            body: body,
            totalConsumedBytes: totalRequiredBytes
        )
    }

    static func isCaptivePortalProbe(path: String) -> Bool {
        switch path {
        case "/generate_204", "/gen_204", "/hotspot-detect.html", "/library/test/success.html", "/ncsi.txt", "/connecttest.txt":
            return true
        default:
            return false
        }
    }
}

// MARK: - Request Authorization & Routing (Testable)

/// What the server does with a request. Everything that shows the screen or moves the pointer is
/// only reachable with the session token.
nonisolated enum StreamRoute: Equatable, Sendable {
    /// An operating system's connectivity check. Answered without a token so a hotspot client
    /// doesn't put up its sign-in sheet; it carries no frame and no input.
    case captiveProbe(noContent: Bool)
    /// No token, or the wrong one.
    case forbidden
    /// A valid token on a method the endpoint doesn't take. `allow` is the method it does take.
    case methodNotAllowed(allow: String)
    case touch
    case frame
    case mjpeg
    case status
    case viewer
}

nonisolated enum StreamRequestRouter {
    /// The query parameter that carries the session token on every request, e.g. `/?k=…`.
    static let tokenQueryKey = "k"

    /// Left out: characters that are easy to confuse when the address is typed on a car or tablet.
    private static let tokenAlphabet = Array("abcdefghjkmnpqrstuvwxyz23456789")
    private static let tokenLength = 12

    /// A new random token for one streaming session: about 59 bits from the system's secure generator.
    /// It is kept short because the address is often typed by hand; it can only be guessed over the
    /// network, one request at a time, while the session runs.
    static func makeSessionToken() -> String {
        var generator = SystemRandomNumberGenerator()
        return String((0..<tokenLength).map { _ in tokenAlphabet.randomElement(using: &generator)! })
    }

    /// True when the request carries the session's token. An empty session token matches nothing.
    static func isAuthorized(_ request: ParsedHTTPRequest, sessionToken: String) -> Bool {
        guard !sessionToken.isEmpty, let offered = request.queryItems[tokenQueryKey] else { return false }
        // Compared without stopping at the first difference, so timing says nothing about the token.
        let expected = Array(sessionToken.utf8)
        let given = Array(offered.utf8)
        var difference = UInt8(expected.count == given.count ? 0 : 1)
        for index in 0..<expected.count {
            difference |= expected[index] ^ (index < given.count ? given[index] : 0)
        }
        return difference == 0
    }

    static func route(
        _ request: ParsedHTTPRequest,
        sessionToken: String,
        captivePortalBypass: Bool
    ) -> StreamRoute {
        if captivePortalBypass, HTTPRequestParser.isCaptivePortalProbe(path: request.path) {
            return .captiveProbe(noContent: request.path == "/generate_204" || request.path == "/gen_204")
        }
        guard isAuthorized(request, sessionToken: sessionToken) else { return .forbidden }

        // Input only by POST: a link, an image tag or a prefetch can't cause a click.
        if request.path == "/api/touch" {
            return request.method == "POST" ? .touch : .methodNotAllowed(allow: "POST")
        }
        guard request.method == "GET" else { return .methodNotAllowed(allow: "GET") }
        switch request.path {
        case "/frame.jpg": return .frame
        case "/stream.mjpg": return .mjpeg
        case "/api/status": return .status
        default: return .viewer
        }
    }
}

// MARK: - Embedded Low-Latency HTTP + MJPEG + Touch + Captive Portal Server

nonisolated final class StreamingWebServer: @unchecked Sendable {
    private struct FrameWaiter {
        let id: UUID
        let connection: NWConnection
        let clientLastIndex: UInt64
        let keepAlive: Bool
        let remainingBuffer: Data
        let timeoutWorkItem: DispatchWorkItem
    }

    private struct MJPEGClient {
        let id: UUID
        let connection: NWConnection
        var lastSentIndex: UInt64
        var isSending: Bool
    }

    /// Resumes the caller waiting in `start` exactly once, with the listener's first outcome.
    private final class ListenerStartup: @unchecked Sendable {
        private let lock = NSLock()
        private var continuation: CheckedContinuation<Void, Error>?

        init(_ continuation: CheckedContinuation<Void, Error>) {
            self.continuation = continuation
        }

        /// False when the caller was already resumed.
        @discardableResult
        func resume(with result: Result<Void, Error>) -> Bool {
            lock.lock()
            let waiting = continuation
            continuation = nil
            lock.unlock()
            waiting?.resume(with: result)
            return waiting != nil
        }
    }

    private let serverQueue = DispatchQueue(label: "com.aeronlabs.aerontools.webserver", qos: .userInteractive)
    /// Guards everything below it: the server is used from the main actor, its own queue and the capture queue.
    private let stateLock = NSLock()
    private var listener: NWListener?
    /// Bumped whenever the listener is replaced or stopped, so a late callback from an old listener is ignored.
    private var listenerGeneration: UInt64 = 0
    private var isRunning: Bool = false
    private var activeConnections: [UUID: NWConnection] = [:]
    /// Connections that have sent a request with the session token. Only these may sit idle.
    private var authorizedConnections: Set<UUID> = []
    /// For every other connection, the moment it is dropped unless a complete request arrives first.
    private var requestDeadlines: [UUID: DispatchWorkItem] = [:]
    private var frameWaiters: [UUID: FrameWaiter] = [:]
    private var mjpegClients: [UUID: MJPEGClient] = [:]
    /// The long-polling client briefly has no request open between frames, so a recent frame request
    /// also counts as an active viewer.
    private var lastFrameRequestTime: CFAbsoluteTime = 0
    private static let viewerGracePeriod: CFAbsoluteTime = 2.0

    private var _pipeline: ScreenCapturePipeline?
    private var _config: CoreWirelessDisplaySettings = SharedCoreEngine.defaultPreferences.wirelessDisplay
    private var _captivePortalBypass: Bool = true
    private var _sessionToken: String = ""
    private var _cachedHTMLData: Data = Data()

    private var _onTouchEvent: (@Sendable (TouchEventPayload) -> Void)?
    private var _onLog: (@Sendable (DiagnosticEntry.Level, String) -> Void)?
    private var _onListenerFailure: (@Sendable (String) -> Void)?

    /// Receives every touch a viewer sends, already sanitized. Called on the server's queue.
    var onTouchEvent: (@Sendable (TouchEventPayload) -> Void)? {
        get { stateLock.withLock { _onTouchEvent } }
        set { stateLock.withLock { _onTouchEvent = newValue } }
    }

    var onLog: (@Sendable (DiagnosticEntry.Level, String) -> Void)? {
        get { stateLock.withLock { _onLog } }
        set { stateLock.withLock { _onLog = newValue } }
    }

    /// The listener failed after it had started. A failure while starting is thrown by `start` instead.
    var onListenerFailure: (@Sendable (String) -> Void)? {
        get { stateLock.withLock { _onListenerFailure } }
        set { stateLock.withLock { _onListenerFailure = newValue } }
    }

    /// The most sockets held open at once. A viewer uses a handful; anything on the network can open more.
    private let maxConnections: Int
    /// How long a connection that hasn't shown the session token may take to send a complete request.
    private let requestTimeout: TimeInterval
    private let loopbackOnly: Bool

    /// - Parameter loopbackOnly: Listen on this Mac only. For tests.
    init(maxConnections: Int = 32, requestTimeout: TimeInterval = 5, loopbackOnly: Bool = false) {
        self.maxConnections = maxConnections
        self.requestTimeout = requestTimeout
        self.loopbackOnly = loopbackOnly
    }

    private static let captive204Response = Data(
        "HTTP/1.1 204 No Content\r\nContent-Type: text/plain\r\nContent-Length: 0\r\nCache-Control: no-store, no-cache\r\nConnection: keep-alive\r\n\r\n".utf8
    )

    private static let captiveHTMLBody = Data("<HTML><HEAD><TITLE>Success</TITLE></HEAD><BODY>Success</BODY></HTML>".utf8)
    private static let forbiddenHTMLBody = Data(
        "<!DOCTYPE html><html><head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Aeron Tools</title></head><body style=\"font-family:-apple-system,sans-serif;background:#0f141f;color:#e6e9ef;text-align:center;padding:12vh 24px\"><h2>Link needed</h2><p>Open the full address shown in Aeron Tools on your Mac, including the part after the question mark.</p></body></html>".utf8
    )
    private static let mjpegPartTrailer = Data("\r\n".utf8)

    func updateConfiguration(
        config: CoreWirelessDisplaySettings,
        captivePortalBypass: Bool
    ) {
        let renderedHTML = Data(WebClientHTML.render(config: config, touchEnabled: config.allowTouch).utf8)
        stateLock.lock()
        _config = config
        _captivePortalBypass = captivePortalBypass
        _cachedHTMLData = renderedHTML
        stateLock.unlock()
    }

    func updatePipeline(_ pipeline: ScreenCapturePipeline?) {
        stateLock.lock()
        _pipeline = pipeline
        stateLock.unlock()
    }

    /// Whether any browser is watching: an open MJPEG stream, a waiting long-poll, or a recent frame request.
    /// Called from the capture queue for every frame, so it only takes the state lock briefly.
    func hasActiveViewers() -> Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        return !mjpegClients.isEmpty
            || !frameWaiters.isEmpty
            || CFAbsoluteTimeGetCurrent() - lastFrameRequestTime < Self.viewerGracePeriod
    }

    /// Called directly from `ScreenCapturePipeline` on `sampleQueue` as soon as a new JPEG frame is ready.
    func notifyNewFrame(data: Data, index: UInt64) {
        let running = stateLock.withLock { isRunning }
        guard running else { return }
        serverQueue.async { [weak self] in
            self?.flushWaitingClients(jpegData: data, index: index)
        }
    }

    /// Starts listening and returns once the listener is ready. Throws when it can't listen, for
    /// example because another process has the port: the system reports that only after `start(queue:)`.
    func start(
        port: UInt16,
        pipeline: ScreenCapturePipeline?,
        config: CoreWirelessDisplaySettings,
        captivePortalBypass: Bool,
        sessionToken: String
    ) async throws {
        stop()

        let renderedHTML = Data(WebClientHTML.render(config: config, touchEnabled: config.allowTouch).utf8)

        let params = NWParameters.tcp
        if loopbackOnly {
            params.requiredInterfaceType = .loopback
        }
        params.allowLocalEndpointReuse = true
        params.serviceClass = .interactiveVideo
        if let tcpOptions = params.defaultProtocolStack.transportProtocol as? NWProtocolTCP.Options {
            tcpOptions.noDelay = true
            tcpOptions.enableKeepalive = true
            tcpOptions.keepaliveIdle = 15
        }

        guard let nwPort = NWEndpoint.Port(rawValue: port) else {
            throw NSError(domain: "StreamingWebServer", code: -1, userInfo: [NSLocalizedDescriptionKey: "Invalid TCP port \(port)"])
        }

        let newListener = try NWListener(using: params, on: nwPort)

        let generation: UInt64 = stateLock.withLock {
            _pipeline = pipeline
            _config = config
            _captivePortalBypass = captivePortalBypass
            _sessionToken = sessionToken
            _cachedHTMLData = renderedHTML
            listenerGeneration &+= 1
            listener = newListener
            return listenerGeneration
        }

        newListener.newConnectionHandler = { [weak self] connection in
            self?.handleNewConnection(connection)
        }

        let queue = serverQueue
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            let startup = ListenerStartup(continuation)
            newListener.stateUpdateHandler = { [weak self] state in
                switch state {
                case .ready:
                    self?.setRunning(true, generation: generation)
                    if startup.resume(with: .success(())) {
                        self?.onLog?(.success, "HTTP & stream server listening on port \(port)")
                    }
                case .failed(let error):
                    self?.cancelListener(generation: generation)
                    if !startup.resume(with: .failure(error)) {
                        self?.onListenerFailure?(error.localizedDescription)
                    }
                case .cancelled:
                    self?.setRunning(false, generation: generation)
                    startup.resume(with: .failure(CancellationError()))
                default:
                    break
                }
            }
            newListener.start(queue: queue)

            // A listener that is neither ready nor failed (it can wait indefinitely for a network) must not
            // leave the session "starting" forever.
            queue.asyncAfter(deadline: .now() + Self.startupTimeout) { [weak self] in
                let timedOut = NSError(
                    domain: "StreamingWebServer",
                    code: -2,
                    userInfo: [NSLocalizedDescriptionKey: "The server did not start listening on port \(port) in time"]
                )
                if startup.resume(with: .failure(timedOut)) {
                    self?.cancelListener(generation: generation)
                }
            }
        }
    }

    private static let startupTimeout: TimeInterval = 5

    /// Records the listener's state, unless it has been replaced or stopped since.
    private func setRunning(_ running: Bool, generation: UInt64) {
        stateLock.lock()
        if generation == listenerGeneration {
            isRunning = running
        }
        stateLock.unlock()
    }

    /// Cancels the listener of `generation` if it is still the current one.
    private func cancelListener(generation: UInt64) {
        stateLock.lock()
        guard generation == listenerGeneration else {
            stateLock.unlock()
            return
        }
        isRunning = false
        let failed = listener
        listener = nil
        stateLock.unlock()
        failed?.cancel()
    }

    func stop() {
        stateLock.lock()
        isRunning = false
        let stoppedListener = listener
        listener = nil
        listenerGeneration &+= 1
        _sessionToken = ""
        // The pipeline belongs to the session that just ended; the server must not keep it alive.
        _pipeline = nil
        let currentConnections = Array(activeConnections.values)
        activeConnections.removeAll()
        authorizedConnections.removeAll()
        let deadlines = Array(requestDeadlines.values)
        requestDeadlines.removeAll()
        let waiters = Array(frameWaiters.values)
        frameWaiters.removeAll()
        mjpegClients.removeAll()
        stateLock.unlock()

        stoppedListener?.cancel()
        for deadline in deadlines {
            deadline.cancel()
        }
        for waiter in waiters {
            waiter.timeoutWorkItem.cancel()
        }
        for conn in currentConnections {
            conn.cancel()
        }
    }

    private func snapshotConfig() -> (
        pipeline: ScreenCapturePipeline?,
        config: CoreWirelessDisplaySettings,
        captivePortalBypass: Bool,
        sessionToken: String,
        htmlData: Data
    ) {
        stateLock.lock()
        defer { stateLock.unlock() }
        return (_pipeline, _config, _captivePortalBypass, _sessionToken, _cachedHTMLData)
    }

    // MARK: - Connection & HTTP Loop

    private func handleNewConnection(_ connection: NWConnection) {
        let connId = UUID()
        stateLock.lock()
        let hasRoom = activeConnections.count < maxConnections
        if hasRoom {
            activeConnections[connId] = connection
        }
        stateLock.unlock()
        guard hasRoom else {
            // Never started, so it holds no buffer; the client sees the connection close.
            connection.cancel()
            return
        }

        connection.stateUpdateHandler = { [weak self] state in
            switch state {
            case .failed, .cancelled:
                self?.removeConnection(connId)
            default:
                break
            }
        }

        connection.start(queue: serverQueue)
        awaitRequest(on: connection, id: connId, buffer: Data())
    }

    private func removeConnection(_ id: UUID) {
        stateLock.lock()
        activeConnections.removeValue(forKey: id)
        authorizedConnections.remove(id)
        let deadline = requestDeadlines.removeValue(forKey: id)
        let waiter = frameWaiters.removeValue(forKey: id)
        mjpegClients.removeValue(forKey: id)
        stateLock.unlock()
        deadline?.cancel()
        waiter?.timeoutWorkItem.cancel()
    }

    /// Waits for the connection's next request. Until a connection has shown the session token it gets
    /// `requestTimeout` to deliver each complete request, so a socket that only connects, or trickles
    /// bytes, is dropped instead of holding its slot and its buffer.
    private func awaitRequest(on connection: NWConnection, id: UUID, buffer: Data) {
        armRequestDeadline(on: connection, id: id)
        receiveLoop(on: connection, id: id, buffer: buffer)
    }

    private func armRequestDeadline(on connection: NWConnection, id: UUID) {
        let deadline = DispatchWorkItem { [weak self] in
            guard let self else { return }
            let expired = self.stateLock.withLock { self.requestDeadlines.removeValue(forKey: id) != nil }
            guard expired else { return }
            connection.cancel()
            self.removeConnection(id)
        }
        stateLock.lock()
        guard activeConnections[id] != nil, !authorizedConnections.contains(id) else {
            stateLock.unlock()
            return
        }
        let previous = requestDeadlines.updateValue(deadline, forKey: id)
        stateLock.unlock()
        previous?.cancel()
        serverQueue.asyncAfter(deadline: .now() + requestTimeout, execute: deadline)
    }

    /// A complete request arrived: its deadline is met, and a request with the token lifts it for good.
    private func requestArrived(on id: UUID, authorized: Bool) {
        stateLock.lock()
        let deadline = requestDeadlines.removeValue(forKey: id)
        if authorized, activeConnections[id] != nil {
            authorizedConnections.insert(id)
        }
        stateLock.unlock()
        deadline?.cancel()
    }

    private func receiveLoop(on connection: NWConnection, id: UUID, buffer: Data) {
        if let request = HTTPRequestParser.parse(from: buffer) {
            let remaining = buffer.subdata(in: (buffer.startIndex + request.totalConsumedBytes)..<buffer.endIndex)
            routeHTTPRequest(request, on: connection, id: id, remainingBuffer: remaining)
            return
        }

        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, isComplete, error in
            guard let self else { return }
            var accumulated = buffer
            if let data, !data.isEmpty {
                accumulated.append(data)
            }

            if let request = HTTPRequestParser.parse(from: accumulated) {
                let remaining = accumulated.subdata(in: (accumulated.startIndex + request.totalConsumedBytes)..<accumulated.endIndex)
                self.routeHTTPRequest(request, on: connection, id: id, remainingBuffer: remaining)
                return
            }

            if isComplete || error != nil || accumulated.count > 262_144 {
                connection.cancel()
                self.removeConnection(id)
                return
            }

            self.receiveLoop(on: connection, id: id, buffer: accumulated)
        }
    }

    private func routeHTTPRequest(
        _ request: ParsedHTTPRequest,
        on connection: NWConnection,
        id: UUID,
        remainingBuffer: Data
    ) {
        let snapshot = snapshotConfig()
        let keepAlive = (request.headers["connection"]?.lowercased() != "close")

        let route = StreamRequestRouter.route(
            request,
            sessionToken: snapshot.sessionToken,
            captivePortalBypass: snapshot.captivePortalBypass
        )

        switch route {
        case .forbidden, .captiveProbe:
            requestArrived(on: id, authorized: false)
        case .methodNotAllowed, .touch, .frame, .mjpeg, .status, .viewer:
            requestArrived(on: id, authorized: true)
        }

        switch route {
        case .forbidden:
            sendRawResponse(
                status: "403 Forbidden",
                contentType: "text/html; charset=utf-8",
                body: Self.forbiddenHTMLBody,
                keepAlive: keepAlive,
                on: connection,
                id: id,
                remainingBuffer: remainingBuffer
            )
            return
        case .methodNotAllowed(let allow):
            sendRawResponse(
                status: "405 Method Not Allowed",
                contentType: "text/plain",
                extraHeaders: ["Allow: \(allow)"],
                body: Data(),
                keepAlive: keepAlive,
                on: connection,
                id: id,
                remainingBuffer: remainingBuffer
            )
            return
        case .captiveProbe, .touch, .frame, .mjpeg, .status, .viewer:
            break
        }

        // 1. Fast-path Touch / Mouse / Scroll API endpoint
        if route == .touch {
            // Parsed even while touch is off, so a malformed request is answered the same either way.
            guard let payload = TouchEventPayload.parse(request) else {
                sendRawResponse(
                    status: "400 Bad Request",
                    contentType: "text/plain",
                    body: Data(),
                    keepAlive: keepAlive,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
                return
            }
            if snapshot.config.allowTouch {
                onTouchEvent?(payload)
            }
            if keepAlive {
                connection.send(content: Self.captive204Response, completion: .contentProcessed { [weak self] error in
                    guard let self else { return }
                    if error != nil {
                        connection.cancel()
                        self.removeConnection(id)
                    } else {
                        self.awaitRequest(on: connection, id: id, buffer: remainingBuffer)
                    }
                })
            } else {
                sendRawResponse(
                    status: "204 No Content",
                    contentType: "text/plain",
                    body: Data(),
                    keepAlive: false,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
            }
            return
        }

        // 2. Single JPEG frame endpoint (/frame.jpg?last=42&wait=1)
        if route == .frame {
            stateLock.lock()
            lastFrameRequestTime = CFAbsoluteTimeGetCurrent()
            stateLock.unlock()
            let clientLastIndex = UInt64(request.queryItems["last"] ?? "0") ?? 0
            let shouldWait = request.queryItems["wait"] == "1"
            let frame = snapshot.pipeline?.latestFrame()

            if let frame, clientLastIndex > 0, frame.index == clientLastIndex {
                if shouldWait {
                    enqueueFrameWaiter(
                        id: id,
                        connection: connection,
                        clientLastIndex: clientLastIndex,
                        keepAlive: keepAlive,
                        remainingBuffer: remainingBuffer
                    )
                } else {
                    sendRawResponse(
                        status: "204 No Content",
                        contentType: "text/plain",
                        extraHeaders: ["X-Frame-Index: \(frame.index)"],
                        body: Data(),
                        keepAlive: keepAlive,
                        on: connection,
                        id: id,
                        remainingBuffer: remainingBuffer
                    )
                }
                return
            }

            if let jpegData = frame?.data {
                sendRawResponse(
                    status: "200 OK",
                    contentType: "image/jpeg",
                    extraHeaders: ["X-Frame-Index: \(frame?.index ?? 1)"],
                    body: jpegData,
                    keepAlive: keepAlive,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
            } else {
                sendRawResponse(
                    status: "503 Service Unavailable",
                    contentType: "text/plain",
                    body: Data("No frame ready".utf8),
                    keepAlive: keepAlive,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
            }
            return
        }

        // 3. Captive Portal Bypass / Detection endpoints (Android / Tesla / Apple / Windows)
        if case .captiveProbe(let noContent) = route {
            if noContent {
                sendRawResponse(
                    status: "204 No Content",
                    contentType: "text/plain",
                    body: Data(),
                    keepAlive: keepAlive,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
            } else {
                sendRawResponse(
                    status: "200 OK",
                    contentType: "text/html; charset=utf-8",
                    body: Self.captiveHTMLBody,
                    keepAlive: keepAlive,
                    on: connection,
                    id: id,
                    remainingBuffer: remainingBuffer
                )
            }
            return
        }

        // 4. Multipart MJPEG stream endpoint (/stream.mjpg)
        if route == .mjpeg {
            startMJPEGStream(on: connection, id: id)
            return
        }

        // 5. Status JSON endpoint
        if route == .status {
            let c = snapshot.config
            let body = Data("{\"ok\":true,\"width\":\(c.preset.width),\"height\":\(c.preset.height),\"fps\":\(c.fps)}".utf8)
            sendRawResponse(
                status: "200 OK",
                contentType: "application/json",
                body: body,
                keepAlive: keepAlive,
                on: connection,
                id: id,
                remainingBuffer: remainingBuffer
            )
            return
        }

        // 6. Main Viewer Web UI (served from pre-rendered cache)
        let htmlBody = snapshot.htmlData.isEmpty
            ? Data(WebClientHTML.render(config: snapshot.config, touchEnabled: snapshot.config.allowTouch).utf8)
            : snapshot.htmlData
        sendRawResponse(
            status: "200 OK",
            contentType: "text/html; charset=utf-8",
            body: htmlBody,
            keepAlive: keepAlive,
            on: connection,
            id: id,
            remainingBuffer: remainingBuffer
        )
    }

    // MARK: - Event-Driven Long-Poll Waiters & MJPEG Push

    private func enqueueFrameWaiter(
        id: UUID,
        connection: NWConnection,
        clientLastIndex: UInt64,
        keepAlive: Bool,
        remainingBuffer: Data
    ) {
        let timeoutItem = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.stateLock.lock()
            let expired = self.frameWaiters.removeValue(forKey: id)
            self.stateLock.unlock()

            guard let expired else { return }
            self.sendRawResponse(
                status: "204 No Content",
                contentType: "text/plain",
                extraHeaders: ["X-Frame-Index: \(expired.clientLastIndex)"],
                body: Data(),
                keepAlive: expired.keepAlive,
                on: expired.connection,
                id: expired.id,
                remainingBuffer: expired.remainingBuffer
            )
        }

        let waiter = FrameWaiter(
            id: id,
            connection: connection,
            clientLastIndex: clientLastIndex,
            keepAlive: keepAlive,
            remainingBuffer: remainingBuffer,
            timeoutWorkItem: timeoutItem
        )

        stateLock.lock()
        let previous = frameWaiters.updateValue(waiter, forKey: id)
        stateLock.unlock()
        previous?.timeoutWorkItem.cancel()

        // Hold up to 550ms when screen is static; wakes in <1ms as soon as any pixel changes.
        serverQueue.asyncAfter(deadline: .now() + 0.55, execute: timeoutItem)
    }

    private func flushWaitingClients(jpegData: Data, index: UInt64) {
        stateLock.lock()
        let waiters: [FrameWaiter]
        if frameWaiters.isEmpty {
            waiters = []
        } else {
            waiters = Array(frameWaiters.values)
            frameWaiters.removeAll()
        }
        let mjpegIds = Array(mjpegClients.keys)
        stateLock.unlock()

        for waiter in waiters {
            waiter.timeoutWorkItem.cancel()
            sendRawResponse(
                status: "200 OK",
                contentType: "image/jpeg",
                extraHeaders: ["X-Frame-Index: \(index)"],
                body: jpegData,
                keepAlive: waiter.keepAlive,
                on: waiter.connection,
                id: waiter.id,
                remainingBuffer: waiter.remainingBuffer
            )
        }

        for clientId in mjpegIds {
            sendMJPEGFrameIfReady(id: clientId, jpegData: jpegData, index: index)
        }
    }

    // MARK: - Continuous Event-Driven MJPEG Push Stream

    private func startMJPEGStream(on connection: NWConnection, id: UUID) {
        let header = [
            "HTTP/1.1 200 OK",
            "Content-Type: multipart/x-mixed-replace; boundary=frameboundary",
            "Cache-Control: no-store, no-cache, must-revalidate, max-age=0",
            "Pragma: no-cache",
            "Referrer-Policy: no-referrer",
            "Connection: close",
            "\r\n"
        ].joined(separator: "\r\n")

        connection.send(content: Data(header.utf8), completion: .contentProcessed { [weak self] error in
            guard let self, error == nil else {
                connection.cancel()
                self?.removeConnection(id)
                return
            }
            self.stateLock.lock()
            self.mjpegClients[id] = MJPEGClient(id: id, connection: connection, lastSentIndex: 0, isSending: false)
            let pipeline = self._pipeline
            self.stateLock.unlock()
            // Encoded outside the lock: this can compress a whole frame, and the capture queue takes
            // the same lock for every frame it delivers.
            let initialFrame = pipeline?.latestFrame()

            if let data = initialFrame?.data, let idx = initialFrame?.index {
                self.sendMJPEGFrameIfReady(id: id, jpegData: data, index: idx)
            }
        })
    }

    private func sendMJPEGFrameIfReady(id: UUID, jpegData: Data, index: UInt64) {
        stateLock.lock()
        guard isRunning, var client = mjpegClients[id], !client.isSending, client.lastSentIndex != index else {
            stateLock.unlock()
            return
        }
        client.isSending = true
        client.lastSentIndex = index
        mjpegClients[id] = client
        let connection = client.connection
        stateLock.unlock()

        let partHeader = Data("--frameboundary\r\nContent-Type: image/jpeg\r\nContent-Length: \(jpegData.count)\r\n\r\n".utf8)
        connection.batch {
            connection.send(content: partHeader, isComplete: false, completion: .idempotent)
            connection.send(content: jpegData, isComplete: false, completion: .idempotent)
            connection.send(content: Self.mjpegPartTrailer, isComplete: false, completion: .contentProcessed { [weak self] error in
                guard let self else { return }
                if error != nil {
                    connection.cancel()
                    self.removeConnection(id)
                    return
                }
                self.stateLock.lock()
                guard var updated = self.mjpegClients[id] else {
                    self.stateLock.unlock()
                    return
                }
                updated.isSending = false
                self.mjpegClients[id] = updated
                let pipeline = self._pipeline
                self.stateLock.unlock()
                let latest = pipeline?.latestFrame()

                if let latestData = latest?.data, let latestIdx = latest?.index, latestIdx != updated.lastSentIndex {
                    self.sendMJPEGFrameIfReady(id: id, jpegData: latestData, index: latestIdx)
                }
            })
        }
    }

    private func sendRawResponse(
        status: String,
        contentType: String,
        extraHeaders: [String] = [],
        body: Data,
        keepAlive: Bool,
        on connection: NWConnection,
        id: UUID,
        remainingBuffer: Data
    ) {
        var headerLines = [
            "HTTP/1.1 \(status)",
            "Content-Type: \(contentType)",
            "Content-Length: \(body.count)",
            "Cache-Control: no-store, no-cache, must-revalidate, max-age=0",
            // The address carries the session token; never pass it on to another site.
            "Referrer-Policy: no-referrer",
            "Connection: \(keepAlive ? "keep-alive" : "close")"
        ]
        headerLines.append(contentsOf: extraHeaders)
        headerLines.append("\r\n")

        let headerData = Data(headerLines.joined(separator: "\r\n").utf8)

        if body.isEmpty {
            connection.send(content: headerData, completion: .contentProcessed { [weak self] error in
                guard let self else { return }
                if error != nil || !keepAlive {
                    connection.cancel()
                    self.removeConnection(id)
                } else {
                    self.awaitRequest(on: connection, id: id, buffer: remainingBuffer)
                }
            })
        } else {
            // Use NWConnection.batch to send header + body without copying the JPEG Data buffer.
            connection.batch {
                connection.send(content: headerData, isComplete: false, completion: .idempotent)
                connection.send(content: body, isComplete: false, completion: .contentProcessed { [weak self] error in
                    guard let self else { return }
                    if error != nil || !keepAlive {
                        connection.cancel()
                        self.removeConnection(id)
                    } else {
                        self.awaitRequest(on: connection, id: id, buffer: remainingBuffer)
                    }
                })
            }
        }
    }
}
