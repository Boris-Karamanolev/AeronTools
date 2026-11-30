import Foundation
import Network
import Testing
@testable import AeronTools

// MARK: - Connection limits

/// A bare TCP client for the stream server.
private final class TestClient: @unchecked Sendable {
    private let connection: NWConnection
    private let queue = DispatchQueue(label: "test.client")
    private let lock = NSLock()
    private var closed = false
    private var received = Data()

    init(port: UInt16) {
        connection = NWConnection(host: "127.0.0.1", port: NWEndpoint.Port(rawValue: port)!, using: .tcp)
        connection.stateUpdateHandler = { [weak self] state in
            switch state {
            case .failed, .cancelled:
                self?.markClosed()
            default:
                break
            }
        }
        connection.start(queue: queue)
        receive()
    }

    private func receive() {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, isComplete, error in
            guard let self else { return }
            if let data {
                self.lock.withLock { self.received.append(data) }
            }
            if isComplete || error != nil {
                self.markClosed()
            } else {
                self.receive()
            }
        }
    }

    private func markClosed() {
        lock.withLock { closed = true }
    }

    /// True once the server has closed the connection.
    var isClosed: Bool {
        lock.withLock { closed }
    }

    var response: String {
        lock.withLock { String(decoding: received, as: UTF8.self) }
    }

    func send(_ text: String) {
        connection.send(content: Data(text.utf8), completion: .contentProcessed { _ in })
    }

    func cancel() {
        connection.cancel()
    }

    /// Waits for the server to close the connection, for at most `seconds`.
    func closes(within seconds: Double) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while !isClosed, Date() < deadline {
            try? await Task.sleep(for: .milliseconds(10))
        }
        return isClosed
    }

    func receives(_ text: String, within seconds: Double) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while !response.contains(text), Date() < deadline {
            try? await Task.sleep(for: .milliseconds(10))
        }
        return response.contains(text)
    }
}

@Suite("The stream server limits what an unauthenticated client can hold", .serialized)
struct StreamServerConnectionLimitTests {
    private let token = "k3yk3yk3yk3y"

    /// Starts a server on a free loopback port.
    private func startServer(maxConnections: Int, requestTimeout: TimeInterval) async throws -> (StreamingWebServer, UInt16) {
        let server = StreamingWebServer(maxConnections: maxConnections, requestTimeout: requestTimeout, loopbackOnly: true)
        var lastError: Error?
        for _ in 0..<8 {
            let port = UInt16.random(in: 20_000...60_000)
            do {
                try await server.start(
                    port: port,
                    pipeline: nil,
                    config: SharedCoreEngine.defaultPreferences.wirelessDisplay,
                    captivePortalBypass: true,
                    sessionToken: token
                )
                return (server, port)
            } catch {
                lastError = error
            }
        }
        throw lastError!
    }

    @Test("A connection that sends nothing, or never finishes its request, is dropped")
    func idleConnectionsAreDropped() async throws {
        let (server, port) = try await startServer(maxConnections: 8, requestTimeout: 0.3)
        defer { server.stop() }

        let silent = TestClient(port: port)
        let trickling = TestClient(port: port)
        trickling.send("GET /?k=\(token) HTTP/1.1\r\nHost: x\r\n")
        // More bytes of an unfinished request don't buy more time.
        try await Task.sleep(for: .milliseconds(200))
        trickling.send("X-Slow: 1\r\n")

        #expect(await silent.closes(within: 3))
        #expect(await trickling.closes(within: 3))
    }

    @Test("A connection refused for a missing token gets no longer to send its next request")
    func unauthorizedKeepAliveIsDropped() async throws {
        let (server, port) = try await startServer(maxConnections: 8, requestTimeout: 0.3)
        defer { server.stop() }

        let stranger = TestClient(port: port)
        stranger.send("GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        #expect(await stranger.receives("403 Forbidden", within: 3))
        let probe = TestClient(port: port)
        probe.send("GET /generate_204 HTTP/1.1\r\nHost: x\r\n\r\n")
        #expect(await probe.receives("204 No Content", within: 3))

        #expect(await stranger.closes(within: 3))
        #expect(await probe.closes(within: 3))
    }

    @Test("A viewer with the session token keeps its connection between requests")
    func authorizedConnectionStaysOpen() async throws {
        let (server, port) = try await startServer(maxConnections: 8, requestTimeout: 0.3)
        defer { server.stop() }

        let viewer = TestClient(port: port)
        viewer.send("GET /api/status?k=\(token) HTTP/1.1\r\nHost: x\r\n\r\n")
        #expect(await viewer.receives("\"ok\":true", within: 3))
        #expect(await viewer.closes(within: 1.2) == false)

        // And it still answers.
        viewer.send("POST /api/touch?k=\(token)&t=scroll&x=0&y=0&dy=nan HTTP/1.1\r\nHost: x\r\n\r\n")
        #expect(await viewer.receives("400 Bad Request", within: 3))
        viewer.cancel()
    }

    @Test("Connections past the cap are closed at once, and a slot frees up when one leaves")
    func connectionCap() async throws {
        let (server, port) = try await startServer(maxConnections: 2, requestTimeout: 30)
        defer { server.stop() }

        // Two viewers with the token hold both slots.
        let first = TestClient(port: port)
        let second = TestClient(port: port)
        for viewer in [first, second] {
            viewer.send("GET /api/status?k=\(token) HTTP/1.1\r\nHost: x\r\n\r\n")
            #expect(await viewer.receives("\"ok\":true", within: 3))
        }

        let extra = TestClient(port: port)
        #expect(await extra.closes(within: 3))
        #expect(!first.isClosed)
        #expect(!second.isClosed)

        first.cancel()
        // The server notices the close on its own queue; a new connection gets in once it has.
        var admitted = false
        for _ in 0..<30 where !admitted {
            try await Task.sleep(for: .milliseconds(100))
            let next = TestClient(port: port)
            next.send("GET /api/status?k=\(token) HTTP/1.1\r\nHost: x\r\n\r\n")
            admitted = await next.receives("\"ok\":true", within: 0.5)
            next.cancel()
        }
        #expect(admitted)
        second.cancel()
    }
}
