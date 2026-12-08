import AppKit
import ApplicationServices
import os

/// Debug-level only: kept in memory while streamed (`log stream --level debug`), never written to disk.
private let quitLog = Logger(subsystem: Bundle.main.bundleIdentifier ?? "AeronTools", category: "LastWindowQuit")

/// Automatically terminates regular macOS applications when their last standard window closes.
/// Event-driven via `NSWorkspace` application notifications and per-app `AXObserver` callbacks.
@MainActor
final class LastWindowQuitController {
    static let shared = LastWindowQuitController()

    /// Bundle identifiers that should never be auto-terminated when their last window closes.
    nonisolated static let excludedBundleIdentifiers: Set<String> = [
        "com.apple.finder"
    ]

    /// Window subroles that count as open user windows keeping an application alive.
    nonisolated static let qualifyingWindowSubroles: Set<String> = [
        kAXStandardWindowSubrole as String,
        kAXDialogSubrole as String
    ]

    nonisolated static func shouldTrackApplication(
        bundleIdentifier: String?,
        activationPolicy: NSApplication.ActivationPolicy,
        isTerminated: Bool,
        isCurrentProcess: Bool
    ) -> Bool {
        guard !isCurrentProcess, !isTerminated, activationPolicy == .regular else {
            return false
        }
        if let bundleIdentifier, excludedBundleIdentifiers.contains(bundleIdentifier) {
            return false
        }
        return true
    }

    nonisolated static func isQualifyingWindow(role: String?, subrole: String?) -> Bool {
        guard role == (kAXWindowRole as String), let subrole else {
            return false
        }
        return qualifyingWindowSubroles.contains(subrole)
    }

    /// Smallest size of a window that counts as the app's own window in the space check: skips the toolbar strip and
    /// title-bar helpers macOS gives a full-screen window, and other small utility windows.
    nonisolated static let minimumSpaceWindowSide: Double = 100

    /// Whether `pid` still has an open window the window server lists (`windows`, from `CGWindowListCopyWindowInfo`)
    /// that Accessibility can miss: one on screen, or one in a Space no display is showing (`currentSpaces` are the
    /// ones shown), such as a full-screen window or one on another desktop. Accessibility only reports the windows
    /// of the current Space. A closed window an app keeps in memory stays in its Space but off screen, so one in a
    /// shown Space and off screen doesn't count. `spaces` gives the Spaces a window ID is in.
    nonisolated static func hasWindowInAnySpace(
        pid: pid_t,
        windows: [[String: Any]],
        currentSpaces: Set<Int>,
        spaces: (Int) -> [Int]
    ) -> Bool {
        windows.contains { window in
            guard (window[kCGWindowOwnerPID as String] as? Int).map(pid_t.init) == pid,
                  (window[kCGWindowLayer as String] as? Int) == 0,
                  (window[kCGWindowAlpha as String] as? Double ?? 1) > 0,
                  let bounds = window[kCGWindowBounds as String] as? [String: Double],
                  (bounds["Width"] ?? 0) >= minimumSpaceWindowSide,
                  (bounds["Height"] ?? 0) >= minimumSpaceWindowSide,
                  let id = window[kCGWindowNumber as String] as? Int else {
                return false
            }
            if (window[kCGWindowIsOnscreen as String] as? Bool) == true {
                return true
            }
            let windowSpaces = Set(spaces(id))
            return !windowSpaces.isEmpty && windowSpaces.isDisjoint(with: currentSpaces)
        }
    }

    private typealias MainConnectionFunc = @convention(c) () -> Int32
    private typealias CopySpacesForWindowsFunc = @convention(c) (Int32, Int32, CFArray) -> Unmanaged<CFArray>?
    private typealias CopyManagedDisplaySpacesFunc = @convention(c) (Int32) -> Unmanaged<CFArray>?

    /// SkyLight's Space lookups, loaded once: the Spaces a window is in, and the Space each display shows. Nil if this
    /// macOS doesn't have them.
    private static let spaceLookup: (windowSpaces: (Int) -> [Int], currentSpaces: () -> Set<Int>)? = {
        let handle = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY)
        guard let connectionSymbol = dlsym(handle, "SLSMainConnectionID"),
              let spacesSymbol = dlsym(handle, "SLSCopySpacesForWindows"),
              let displaysSymbol = dlsym(handle, "SLSCopyManagedDisplaySpaces") else {
            return nil
        }
        let connection = unsafeBitCast(connectionSymbol, to: MainConnectionFunc.self)()
        let copySpaces = unsafeBitCast(spacesSymbol, to: CopySpacesForWindowsFunc.self)
        let copyDisplays = unsafeBitCast(displaysSymbol, to: CopyManagedDisplaySpacesFunc.self)
        return (
            windowSpaces: { windowID in
                // 0x7: the window's Spaces of every kind (desktop, full-screen, and so on).
                copySpaces(connection, 0x7, [windowID] as CFArray)?.takeRetainedValue() as? [Int] ?? []
            },
            currentSpaces: {
                let displays = copyDisplays(connection)?.takeRetainedValue() as? [[String: Any]] ?? []
                return Set(displays.compactMap { ($0["Current Space"] as? [String: Any])?["id64"] as? Int })
            }
        )
    }()

    /// Whether `pid` still has a window in some Space, the current one or not. Asked only right before quitting an
    /// app, so it costs one window-list read per quit. Without SkyLight's lookup, any window the window server
    /// lists on screen counts.
    private static func hasWindowInAnySpace(pid: pid_t) -> Bool {
        guard let windows = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]] else {
            return true
        }
        // Without the lookups, or the shown Spaces, only windows on screen count.
        guard let spaceLookup, case let current = spaceLookup.currentSpaces(), !current.isEmpty else {
            return hasWindowInAnySpace(pid: pid, windows: windows, currentSpaces: [], spaces: { _ in [] })
        }
        return hasWindowInAnySpace(pid: pid, windows: windows, currentSpaces: current, spaces: spaceLookup.windowSpaces)
    }

    private struct ObservedApp {
        let pid: pid_t
        let appElement: AXUIElement
        let observer: AXObserver
        var hasHadStandardWindow: Bool = false
        /// The app's own notifications are all in place (`subscribeIfNeeded`).
        var isSubscribed: Bool = false
        var checkTask: Task<Void, Never>?
        var launchSyncTask: Task<Void, Never>?
    }

    private var isEnabled = false
    private var isRunning = false
    private var workspaceObservers: [NSObjectProtocol] = []
    private var observedApps: [pid_t: ObservedApp] = [:]

    private init() {
        AccessibilityPermission.shared.onChange { [weak self] in
            guard let self, self.isEnabled else { return }
            AccessibilityPermission.shared.isGranted ? self.start() : self.stop()
        }
    }

    func setEnabled(_ enabled: Bool) {
        isEnabled = enabled
        enabled ? start() : stop()
    }

    private func start() {
        guard !isRunning else { return }

        let permission = AccessibilityPermission.shared
        permission.request()
        // Started again from the permission change handler once the user grants access.
        guard permission.isGranted else { return }

        isRunning = true

        // Every Accessibility read below is synchronous and runs on the main thread; the default
        // timeout is several seconds, long enough for one hung app to freeze the menu bar. The timeout
        // is otherwise kept per element, and a window is its own element, so it is set on the
        // system-wide element, which makes it this process's default for all of them. A call that
        // times out reads as "unknown", which never quits an app.
        AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), Self.axMessagingTimeout)

        let center = NSWorkspace.shared.notificationCenter
        workspaceObservers = [
            center.addObserver(
                forName: NSWorkspace.didLaunchApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.handleAppLaunched(app)
                }
            },
            center.addObserver(
                forName: NSWorkspace.didActivateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.observeIfEligible(app)
                    _ = self.syncWindows(for: app.processIdentifier)
                }
            },
            center.addObserver(
                forName: NSWorkspace.didTerminateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                MainActor.assumeIsolated {
                    guard let self, let app else { return }
                    self.stopObserving(pid: app.processIdentifier)
                }
            }
        ]

        for app in NSWorkspace.shared.runningApplications {
            observeIfEligible(app)
        }
    }

    private func stop() {
        guard isRunning else { return }
        isRunning = false

        let center = NSWorkspace.shared.notificationCenter
        for token in workspaceObservers {
            center.removeObserver(token)
        }
        workspaceObservers.removeAll()

        let pids = Array(observedApps.keys)
        for pid in pids {
            stopObserving(pid: pid)
        }
    }

    private func shouldManage(_ app: NSRunningApplication) -> Bool {
        let currentPID = ProcessInfo.processInfo.processIdentifier
        return Self.shouldTrackApplication(
            bundleIdentifier: app.bundleIdentifier,
            activationPolicy: app.activationPolicy,
            isTerminated: app.isTerminated,
            isCurrentProcess: app.processIdentifier == currentPID
        )
    }

    private func handleAppLaunched(_ app: NSRunningApplication) {
        observeIfEligible(app)
        let pid = app.processIdentifier
        guard observedApps[pid] != nil else { return }

        // Apps often create their initial window shortly after launching or switching activation policy.
        observedApps[pid]?.launchSyncTask?.cancel()
        observedApps[pid]?.launchSyncTask = Task { @MainActor [weak self] in
            for delayMs in [400, 1200] {
                try? await Task.sleep(for: .milliseconds(delayMs))
                guard !Task.isCancelled, let self, self.isRunning else { return }
                if let runningApp = NSRunningApplication(processIdentifier: pid) {
                    self.observeIfEligible(runningApp)
                }
                _ = self.syncWindows(for: pid)
            }
        }
    }

    private static let axMessagingTimeout: Float = 0.25

    private func observeIfEligible(_ app: NSRunningApplication) {
        guard shouldManage(app) else { return }
        let pid = app.processIdentifier
        guard observedApps[pid] == nil else { return }
        quitLog.debug("\(pid, privacy: .public): observing \(app.bundleIdentifier ?? "?", privacy: .public)")

        var observer: AXObserver?
        guard AXObserverCreate(pid, lastWindowAXObserverCallback, &observer) == .success,
              let observer else {
            return
        }

        let appElement = AXUIElementCreateApplication(pid)
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))


        CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .commonModes)

        observedApps[pid] = ObservedApp(
            pid: pid,
            appElement: appElement,
            observer: observer
        )
        subscribeIfNeeded(pid: pid)

        _ = syncWindows(for: pid)
    }

    /// The app's own notifications. An app that has only just launched often can't take them yet (it answers
    /// "cannot complete"), so they are asked for again on its next window check until they are all in place.
    private static let appNotifications: [String] = [
        kAXWindowCreatedNotification as String,
        kAXMainWindowChangedNotification as String,
        kAXFocusedWindowChangedNotification as String,
    ]

    private func subscribeIfNeeded(pid: pid_t) {
        guard let entry = observedApps[pid], !entry.isSubscribed else { return }
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))
        let results = Self.appNotifications.map {
            AXObserverAddNotification(entry.observer, entry.appElement, $0 as CFString, refcon)
        }
        let subscribed = results.allSatisfy { $0 == .success || $0 == .notificationAlreadyRegistered }
        observedApps[pid]?.isSubscribed = subscribed
        if !subscribed {
            quitLog.debug("\(pid, privacy: .public): not subscribed yet \(results.map(\.rawValue), privacy: .public)")
        }
    }

    private func stopObserving(pid: pid_t) {
        guard let entry = observedApps.removeValue(forKey: pid) else { return }
        entry.checkTask?.cancel()
        entry.launchSyncTask?.cancel()
        CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(entry.observer), .commonModes)
    }

    fileprivate func handleAXNotification(pid: pid_t, element: AXUIElement, notification: String) {
        guard isRunning, observedApps[pid] != nil else { return }
        quitLog.debug("\(pid, privacy: .public): \(notification, privacy: .public)")

        if notification == (kAXWindowCreatedNotification as String) {
            registerDestroyNotificationIfQualifying(window: element, pid: pid)
            if let count = syncWindows(for: pid), count > 0 {
                observedApps[pid]?.checkTask?.cancel()
                observedApps[pid]?.checkTask = nil
            }
            return
        }

        if notification == (kAXUIElementDestroyedNotification as String) {
            if observedApps[pid]?.hasHadStandardWindow == true {
                scheduleTerminationCheck(for: pid)
            }
            return
        }

        if notification == (kAXMainWindowChangedNotification as String)
            || notification == (kAXFocusedWindowChangedNotification as String) {
            if let count = syncWindows(for: pid) {
                if count > 0 {
                    observedApps[pid]?.checkTask?.cancel()
                    observedApps[pid]?.checkTask = nil
                } else if observedApps[pid]?.hasHadStandardWindow == true {
                    scheduleTerminationCheck(for: pid)
                }
            }
        }
    }

    /// How long after a window closes the app is checked for remaining windows, in milliseconds from the close. A
    /// closed window fades out for about 400 ms and counts as on screen until it has; brief window-to-window
    /// transitions (a welcome screen giving way to a document) settle in that time too.
    private static let terminationCheckDelaysMs: [Int] = [200, 600, 1200]

    private func scheduleTerminationCheck(for pid: pid_t) {
        guard observedApps[pid] != nil else { return }
        observedApps[pid]?.checkTask?.cancel()
        observedApps[pid]?.checkTask = Task { @MainActor [weak self] in
            var waited = 0
            for delay in Self.terminationCheckDelaysMs {
                try? await Task.sleep(for: .milliseconds(delay - waited))
                waited = delay
                guard !Task.isCancelled, let self, self.isRunning else { return }
                guard let entry = self.observedApps[pid], entry.hasHadStandardWindow else { return }
                guard let app = NSRunningApplication(processIdentifier: pid),
                      self.shouldManage(app),
                      !app.isHidden else {
                    return
                }
                // A window Accessibility sees: the app is in use, nothing more to check.
                let remaining = self.syncWindows(for: pid)
                quitLog.debug("\(pid, privacy: .public): check at \(delay, privacy: .public) ms, windows \(String(describing: remaining), privacy: .public)")
                // No answer: the app is busy closing the window. Ask again at the next check.
                guard let remaining else { continue }
                guard remaining == 0 else { return }
                // Accessibility sees only the current Space: a full-screen window, or one on another desktop, still
                // keeps the app open, and so does one still fading out, until it has.
                if Self.hasWindowInAnySpace(pid: pid) {
                    quitLog.debug("\(pid, privacy: .public): a window is still open in another Space or fading out")
                    continue
                }
                self.observedApps[pid]?.hasHadStandardWindow = false
                app.terminate()
                return
            }
        }
    }

    /// Queries the app's current accessible windows, registers destroy notifications on each qualifying window,
    /// and returns the number of qualifying open windows (or `nil` if the AX query could not complete).
    private func syncWindows(for pid: pid_t) -> Int? {
        subscribeIfNeeded(pid: pid)
        guard let entry = observedApps[pid] else { return nil }

        var rawWindows: CFTypeRef?
        let result = AXUIElementCopyAttributeValue(entry.appElement, kAXWindowsAttribute as CFString, &rawWindows)
        let windows: [AXUIElement]
        switch result {
        case .success:
            windows = (rawWindows as? [AXUIElement]) ?? []
        case .noValue, .attributeUnsupported:
            windows = []
        default:
            return nil
        }

        var qualifyingCount = 0
        var sawStandardWindow = false
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))

        for window in windows {
            let role = Self.stringAttribute(kAXRoleAttribute as CFString, of: window)
            let subrole = Self.stringAttribute(kAXSubroleAttribute as CFString, of: window)
            guard Self.isQualifyingWindow(role: role, subrole: subrole) else { continue }

            qualifyingCount += 1
            if subrole == (kAXStandardWindowSubrole as String) {
                sawStandardWindow = true
            }
            AXObserverAddNotification(entry.observer, window, kAXUIElementDestroyedNotification as CFString, refcon)
        }

        if sawStandardWindow {
            observedApps[pid]?.hasHadStandardWindow = true
        }

        return qualifyingCount
    }

    private func registerDestroyNotificationIfQualifying(window: AXUIElement, pid: pid_t) {
        guard let entry = observedApps[pid] else { return }
        let role = Self.stringAttribute(kAXRoleAttribute as CFString, of: window)
        let subrole = Self.stringAttribute(kAXSubroleAttribute as CFString, of: window)
        guard Self.isQualifyingWindow(role: role, subrole: subrole) else { return }

        if subrole == (kAXStandardWindowSubrole as String) {
            observedApps[pid]?.hasHadStandardWindow = true
        }
        let refcon = UnsafeMutableRawPointer(bitPattern: Int(pid))
        AXObserverAddNotification(entry.observer, window, kAXUIElementDestroyedNotification as CFString, refcon)
    }

    private static func stringAttribute(_ attribute: CFString, of element: AXUIElement) -> String? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute, &value) == .success else {
            return nil
        }
        return value as? String
    }
}

private nonisolated func lastWindowAXObserverCallback(
    observer: AXObserver,
    element: AXUIElement,
    notification: CFString,
    refcon: UnsafeMutableRawPointer?
) {
    guard let refcon else { return }
    let pid = pid_t(Int(bitPattern: refcon))
    let name = notification as String
    MainActor.assumeIsolated {
        LastWindowQuitController.shared.handleAXNotification(pid: pid, element: element, notification: name)
    }
}
