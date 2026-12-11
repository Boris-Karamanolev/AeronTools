import AppKit

// MARK: - SkyLight

/// The window server's private calls, looked up by name so that a macOS without one loses only what needs it.
enum SkyLight {
    private static let handle = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY)

    /// This app's connection to the window server.
    static let connection = function("SLSMainConnectionID", as: (@convention(c) () -> Int32).self)?()

    static func function<Function>(_ name: String, as type: Function.Type) -> Function? {
        dlsym(handle, name).map { unsafeBitCast($0, to: type) }
    }
}

// MARK: - OverlaySpace

/// A window-server Space of our own, shown above the user's Spaces, for windows that must stay put while those switch.
///
/// A `.canJoinAllSpaces` window isn't enough: macOS stops drawing it for the length of the switch animation (about a
/// second) when a full-screen Space is involved. A Space of our own is never part of that animation, and the window
/// server removes it when the app quits.
@MainActor
struct OverlaySpace {
    private typealias CreateFunc = @convention(c) (Int32, Int, CFDictionary?) -> UInt64
    private typealias SetLevelFunc = @convention(c) (Int32, UInt64, Int) -> Void
    private typealias ShowFunc = @convention(c) (Int32, CFArray) -> Void
    private typealias AddWindowsFunc = @convention(c) (Int32, CFArray, CFArray) -> Void

    /// The user's desktops and full-screen Spaces are level 0. The Lock Screen's is in the hundreds, and stays above.
    private static let absoluteLevel = 1

    private let connection: Int32
    private let id: UInt64
    private let addWindows: AddWindowsFunc

    /// Nil if this macOS doesn't have SkyLight's Space calls.
    init?() {
        guard let connection = SkyLight.connection,
              let create = SkyLight.function("SLSSpaceCreate", as: CreateFunc.self),
              let setLevel = SkyLight.function("SLSSpaceSetAbsoluteLevel", as: SetLevelFunc.self),
              let show = SkyLight.function("SLSShowSpaces", as: ShowFunc.self),
              let addWindows = SkyLight.function("SLSAddWindowsToSpaces", as: AddWindowsFunc.self) else {
            return nil
        }
        let id = create(connection, 1, nil)
        guard id != 0 else { return nil }
        setLevel(connection, id, Self.absoluteLevel)
        show(connection, [NSNumber(value: id)] as CFArray)
        self.connection = connection
        self.id = id
        self.addWindows = addWindows
    }

    /// Moves a window in. Call it after the window is ordered in, since it has no window-server window before that.
    func add(_ window: NSWindow) {
        guard window.windowNumber > 0 else { return }
        addWindows(
            connection,
            [NSNumber(value: window.windowNumber)] as CFArray,
            [NSNumber(value: id)] as CFArray
        )
    }
}

// MARK: - Screenshot window picker

extension NSWindow {
    private typealias SetPropertyFunc = @convention(c) (Int32, UInt32, CFString, CFTypeRef) -> Int32

    /// Makes the screenshot tool's window picker look past this window to the one under it. Call it after the window is
    /// ordered in. `sharingType = .none` isn't enough: the picker still selects the window, then fails to capture it.
    func ignoreInScreenshotPicker() {
        guard windowNumber > 0,
              let connection = SkyLight.connection,
              let setProperty = SkyLight.function("SLSSetWindowProperty", as: SetPropertyFunc.self) else { return }
        // The name `/usr/sbin/screencapture` reads.
        _ = setProperty(
            connection,
            UInt32(windowNumber),
            "IgnoreForScreencaptureWindowSelection" as CFString,
            kCFBooleanTrue
        )
    }
}
