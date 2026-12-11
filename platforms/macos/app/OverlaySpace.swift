import AppKit

/// A window-server Space of our own, shown above the user's Spaces, for windows that must stay put while those switch.
///
/// A `.canJoinAllSpaces` window isn't enough: macOS stops drawing it for the length of the switch animation (about a
/// second) when a full-screen Space is involved. A Space of our own is never part of that animation.
@MainActor
final class OverlaySpace {
    private typealias MainConnectionFunc = @convention(c) () -> Int32
    private typealias CreateFunc = @convention(c) (Int32, Int, CFDictionary?) -> UInt64
    private typealias DestroyFunc = @convention(c) (Int32, UInt64) -> Void
    private typealias SetLevelFunc = @convention(c) (Int32, UInt64, Int) -> Void
    private typealias ShowHideFunc = @convention(c) (Int32, CFArray) -> Void
    private typealias AddWindowsFunc = @convention(c) (Int32, CFArray, CFArray) -> Void

    /// The user's desktops and full-screen Spaces are level 0. The Lock Screen's is in the hundreds, and stays above.
    private static let absoluteLevel = 1

    private let connection: Int32
    private let id: UInt64
    private let addWindows: AddWindowsFunc
    private let hideSpaces: ShowHideFunc
    private let destroySpace: DestroyFunc

    /// Nil if this macOS doesn't have SkyLight's Space calls.
    init?() {
        let handle = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY)
        guard let connectionSymbol = dlsym(handle, "SLSMainConnectionID"),
              let createSymbol = dlsym(handle, "SLSSpaceCreate"),
              let destroySymbol = dlsym(handle, "SLSSpaceDestroy"),
              let levelSymbol = dlsym(handle, "SLSSpaceSetAbsoluteLevel"),
              let showSymbol = dlsym(handle, "SLSShowSpaces"),
              let hideSymbol = dlsym(handle, "SLSHideSpaces"),
              let addSymbol = dlsym(handle, "SLSAddWindowsToSpaces") else {
            return nil
        }
        connection = unsafeBitCast(connectionSymbol, to: MainConnectionFunc.self)()
        addWindows = unsafeBitCast(addSymbol, to: AddWindowsFunc.self)
        hideSpaces = unsafeBitCast(hideSymbol, to: ShowHideFunc.self)
        destroySpace = unsafeBitCast(destroySymbol, to: DestroyFunc.self)

        id = unsafeBitCast(createSymbol, to: CreateFunc.self)(connection, 1, nil)
        guard id != 0 else { return nil }
        unsafeBitCast(levelSymbol, to: SetLevelFunc.self)(connection, id, Self.absoluteLevel)
        unsafeBitCast(showSymbol, to: ShowHideFunc.self)(connection, [NSNumber(value: id)] as CFArray)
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

    func destroy() {
        hideSpaces(connection, [NSNumber(value: id)] as CFArray)
        destroySpace(connection, id)
    }
}
