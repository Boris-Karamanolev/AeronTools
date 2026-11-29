import Foundation
import Testing
@testable import AeronTools

// MARK: - Stream server authorization

@Suite("Wireless Display request authorization and routing")
struct StreamAuthorizationTests {
    private let token = "k3yk3yk3yk3y"

    private func request(_ method: String, _ target: String, body: String = "") -> ParsedHTTPRequest {
        let raw = "\(method) \(target) HTTP/1.1\r\nHost: 192.168.1.20:8080\r\nContent-Length: \(body.utf8.count)\r\n\r\n\(body)"
        return HTTPRequestParser.parse(from: Data(raw.utf8))!
    }

    private func route(_ method: String, _ target: String, bypass: Bool = true) -> StreamRoute {
        StreamRequestRouter.route(request(method, target), sessionToken: token, captivePortalBypass: bypass)
    }

    @Test("Every endpoint is refused without the session token")
    func refusedWithoutToken() {
        for target in ["/", "/frame.jpg?last=3&wait=1", "/stream.mjpg", "/api/status", "/favicon.ico"] {
            #expect(route("GET", target) == .forbidden, "\(target)")
        }
        #expect(route("POST", "/api/touch?t=click&x=0.5&y=0.5") == .forbidden)
        #expect(route("GET", "/api/touch?t=click&x=0.5&y=0.5") == .forbidden)
    }

    @Test("A wrong, truncated, extended or empty token is refused")
    func refusedWithWrongToken() {
        for offered in ["wrongwrongwr", "k3yk3yk3yk3", "k3yk3yk3yk3yy", "K3YK3YK3YK3Y", ""] {
            #expect(route("GET", "/frame.jpg?k=\(offered)") == .forbidden, "\(offered)")
            #expect(route("POST", "/api/touch?k=\(offered)&t=click&x=0.5&y=0.5") == .forbidden, "\(offered)")
        }
        // The token is only read from its own parameter.
        #expect(route("GET", "/frame.jpg?last=\(token)") == .forbidden)
        #expect(route("GET", "/\(token)") == .forbidden)
    }

    @Test("A server with no session token authorizes nothing")
    func emptySessionTokenMatchesNothing() {
        let frame = request("GET", "/frame.jpg?k=")
        #expect(!StreamRequestRouter.isAuthorized(frame, sessionToken: ""))
        #expect(StreamRequestRouter.route(frame, sessionToken: "", captivePortalBypass: true) == .forbidden)
        let bare = request("GET", "/")
        #expect(StreamRequestRouter.route(bare, sessionToken: "", captivePortalBypass: false) == .forbidden)
    }

    @Test("The session token opens the viewer, frames, the stream and status")
    func routesWithToken() {
        #expect(route("GET", "/?k=\(token)") == .viewer)
        #expect(route("GET", "/frame.jpg?k=\(token)&last=148&wait=1") == .frame)
        #expect(route("GET", "/frame.jpg?last=148&wait=1&k=\(token)") == .frame)
        #expect(route("GET", "/stream.mjpg?k=\(token)") == .mjpeg)
        #expect(route("GET", "/api/status?k=\(token)") == .status)
    }

    @Test("Touch is taken by POST only, even with the token")
    func touchIsPostOnly() {
        let target = "/api/touch?k=\(token)&t=click&x=0.5&y=0.25"
        #expect(route("POST", target) == .touch)
        for method in ["GET", "HEAD", "PUT", "DELETE", "OPTIONS"] {
            #expect(route(method, target) == .methodNotAllowed(allow: "POST"), "\(method)")
        }
        // A JSON body is as good as query parameters, but only on an authorized POST.
        let body = #"{"type":"click","x":0.5,"y":0.25}"#
        let withBody = request("POST", "/api/touch?k=\(token)", body: body)
        #expect(StreamRequestRouter.route(withBody, sessionToken: token, captivePortalBypass: true) == .touch)
        let withoutToken = request("POST", "/api/touch", body: body)
        #expect(StreamRequestRouter.route(withoutToken, sessionToken: token, captivePortalBypass: true) == .forbidden)
    }

    @Test("Frames and the viewer are read-only endpoints")
    func framesAreGetOnly() {
        #expect(route("POST", "/frame.jpg?k=\(token)") == .methodNotAllowed(allow: "GET"))
        #expect(route("POST", "/?k=\(token)") == .methodNotAllowed(allow: "GET"))
    }

    @Test("Captive-portal probes are answered without a token and reach nothing else")
    func captivePortalProbes() {
        #expect(route("GET", "/generate_204") == .captiveProbe(noContent: true))
        #expect(route("GET", "/gen_204") == .captiveProbe(noContent: true))
        for path in ["/hotspot-detect.html", "/library/test/success.html", "/ncsi.txt", "/connecttest.txt"] {
            #expect(route("GET", path) == .captiveProbe(noContent: false), "\(path)")
        }
        // With the bypass off a probe is an ordinary request: no token, no answer.
        #expect(route("GET", "/generate_204", bypass: false) == .forbidden)
        #expect(route("GET", "/hotspot-detect.html", bypass: false) == .forbidden)
        // A probe address never stands in for a frame or touch address.
        #expect(route("GET", "/generate_204/../frame.jpg") == .forbidden)
        #expect(route("POST", "/hotspot-detect.html/api/touch?t=click&x=0.5&y=0.5") == .forbidden)
    }

    @Test("Session tokens are random, typeable and the length the router expects")
    func sessionTokens() {
        let tokens = (0..<200).map { _ in StreamRequestRouter.makeSessionToken() }
        #expect(Set(tokens).count == tokens.count)
        let allowed = Set("abcdefghjkmnpqrstuvwxyz23456789")
        for made in tokens {
            #expect(made.count == 12)
            #expect(made.allSatisfy(allowed.contains))
        }
        let made = tokens[0]
        let frame = request("GET", "/frame.jpg?k=\(made)")
        #expect(StreamRequestRouter.route(frame, sessionToken: made, captivePortalBypass: false) == .frame)
    }

    @Test("The address shown to the user carries the token only while a session runs")
    func streamURL() {
        #expect(WirelessDisplayManager.streamURL(host: "192.168.1.20", port: 8080, sessionToken: nil) == "http://192.168.1.20:8080")
        #expect(WirelessDisplayManager.streamURL(host: "192.168.1.20", port: 8080, sessionToken: "") == "http://192.168.1.20:8080")
        let url = WirelessDisplayManager.streamURL(host: "198.18.0.1", port: 9090, sessionToken: token)
        #expect(url == "http://198.18.0.1:9090/?k=\(token)")

        // The address parses back into a request the router accepts.
        let target = String(url.dropFirst("http://198.18.0.1:9090".count))
        #expect(route("GET", target) == .viewer)
    }

    @Test("The viewer page sends the session key with every frame and touch request")
    func viewerSendsKey() {
        let html = WebClientHTML.render(config: SharedCoreEngine.defaultPreferences.wirelessDisplay, touchEnabled: true)
        #expect(html.contains("/frame.jpg?k=${sessionKey}&"))
        #expect(html.contains("/api/touch?k=${sessionKey}&"))
        #expect(html.contains("method: 'POST'"))
    }
}

// MARK: - Hotspot bridge

@Suite("Hotspot bridge setup command")
struct HotspotBridgeTests {
    private let command = HotspotBridge.installCommand(
        port: 8080,
        appProcessID: 4242,
        sentinelPath: "/var/folders/ab/T/aerontools-hotspot-bridge-1"
    )

    @Test("The redirect goes into the app's own anchor and never replaces the main ruleset")
    func usesAnchor() {
        #expect(command.contains("pfctl -a 'com.apple/com.aeronlabs.aerontools' -f -"))
        #expect(command.contains("to 198.18.0.1 port 80 -> 127.0.0.1 port 8080"))
        #expect(!command.contains("pfctl -ef"))
        #expect(!command.contains("pfctl -f"))
        #expect(!command.contains("pfctl -e "))
    }

    @Test("The helper undoes the anchor, the pf reference and the alias when the app or its marker goes")
    func tearsDown() {
        #expect(command.contains("while kill -0 4242 2>/dev/null && [ -e '/var/folders/ab/T/aerontools-hotspot-bridge-1' ]"))
        #expect(command.contains("pfctl -a 'com.apple/com.aeronlabs.aerontools' -F all"))
        #expect(command.contains("T=$(pfctl -E 2>&1"))
        #expect(command.contains("pfctl -X \"$T\""))
        #expect(command.contains("ifconfig bridge100 -alias 198.18.0.1"))
        // Backgrounded with its output closed, so the administrator prompt's script returns at once.
        #expect(command.hasSuffix(">/dev/null 2>&1 &"))
    }

    @Test("Paths with quotes stay one shell word, and the AppleScript literal is escaped")
    func quoting() {
        let odd = HotspotBridge.installCommand(port: 8080, appProcessID: 1, sentinelPath: "/tmp/it's here/x")
        #expect(odd.contains(#"[ -e '/tmp/it'\''s here/x' ]"#))

        let script = HotspotBridge.appleScript(runningAsAdministrator: #"echo "a\b""#)
        #expect(script == #"do shell script "echo \"a\\b\"" with administrator privileges"#)
    }
}
