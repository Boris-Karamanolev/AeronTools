import Foundation
import Testing
@testable import AeronTools

// MARK: - Administrator script

@Suite("Hotspot bridge script and how it is run")
struct HotspotBridgeScriptTests {
    @Test("The root command is exactly the alias, the checked redirect, the pf reference and the teardown helper")
    func commandIsPinned() {
        let command = HotspotBridge.installCommand(port: 8080, appProcessID: 4242, sentinelPath: "/tmp/marker")
        let expected = [
            "ifconfig bridge100 alias 198.18.0.1 netmask 255.255.255.0 up || exit 1",
            "echo 'rdr pass on bridge100 inet proto tcp from any to 198.18.0.1 port 80 -> 127.0.0.1 port 8080'"
                + " | pfctl -a 'com.apple/com.aeronlabs.aerontools' -f - 2>/dev/null"
                + " || { ifconfig bridge100 -alias 198.18.0.1 2>/dev/null;"
                + " echo 'the port 80 redirect could not be loaded into pf' >&2; exit 1; }",
            "T=$(pfctl -E 2>&1 | awk '/Token/ {print $NF}')",
            "(while kill -0 4242 2>/dev/null && [ -e '/tmp/marker' ]; do sleep 1; done;"
                + " pfctl -a 'com.apple/com.aeronlabs.aerontools' -F all 2>/dev/null;"
                + " [ -n \"$T\" ] && pfctl -X \"$T\" 2>/dev/null;"
                + " ifconfig bridge100 -alias 198.18.0.1 2>/dev/null) >/dev/null 2>&1 &"
        ].joined(separator: "; ")
        #expect(command == expected)
    }

    @Test("A redirect pf refuses fails the setup before pf is switched on or the helper starts")
    func redirectFailureStopsTheSetup() throws {
        let command = HotspotBridge.installCommand(port: 8080, appProcessID: 4242, sentinelPath: "/tmp/marker")
        let failure = try #require(command.range(of: "exit 1; }"))
        let enable = try #require(command.range(of: "pfctl -E"))
        let helper = try #require(command.range(of: "(while kill -0"))
        #expect(failure.upperBound <= enable.lowerBound)
        #expect(failure.upperBound <= helper.lowerBound)
    }

    @Test("The script is handed to osascript as one argument, unchanged")
    func osascriptInvocation() {
        let command = HotspotBridge.installCommand(port: 9090, appProcessID: 7, sentinelPath: "/tmp/it's \"here\"/x")
        let script = HotspotBridge.appleScript(runningAsAdministrator: command)
        #expect(script.hasPrefix("do shell script \""))
        #expect(script.hasSuffix("\" with administrator privileges"))

        let invocation = HotspotBridge.osascriptInvocation(script: script)
        #expect(invocation.executable.path == "/usr/bin/osascript")
        #expect(invocation.arguments == ["-e", script])
    }

    @Test("A script that runs reports no failure; one that fails reports its own message")
    func scriptFailureMessage() {
        #expect(HotspotBridge.scriptFailure(status: 0, errorOutput: "") == nil)
        #expect(HotspotBridge.scriptFailure(status: 0, errorOutput: "a warning\n") == nil)
        #expect(HotspotBridge.scriptFailure(status: 1, errorOutput: "0:92: execution error: User canceled. (-128)\n") == "User canceled. (-128)")
        #expect(HotspotBridge.scriptFailure(status: 1, errorOutput: "  something else\n") == "something else")
        #expect(HotspotBridge.scriptFailure(status: 9, errorOutput: "") == "the script could not be run (status 9)")
    }

    @Test("Scripts run through osascript off the main thread and report how they ended")
    func runsScripts() async {
        // No administrator rights involved: these only prove the process plumbing.
        #expect(await HotspotBridge.runAppleScript("return 1") == nil)
        #expect(await HotspotBridge.runAppleScript("error \"nope\" number 42") == "nope (42)")
    }
}
