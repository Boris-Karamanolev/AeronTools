import Foundation

/// Tells when Night Shift turns on or off. corebrightnessd pushes each change of its status, so nothing polls.
@MainActor
final class NightShiftObserver {
    private typealias GetStatus = @convention(c) (AnyObject, Selector, UnsafeMutableRawPointer) -> Bool
    private typealias SetBlock = @convention(c) (AnyObject, Selector, (@convention(block) () -> Void)?) -> Void

    nonisolated private static let getStatusSelector = NSSelectorFromString("getBlueLightStatus:")
    nonisolated private static let setBlockSelector = NSSelectorFromString("setStatusNotificationBlock:")

    private let client: NSObject
    private(set) var isOn: Bool

    /// Calls `onChange` each time Night Shift turns on or off. Nil when this Mac has no Night Shift.
    init?(onChange: @escaping @MainActor (Bool) -> Void) {
        dlopen("/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness", RTLD_LAZY)
        guard let type = NSClassFromString("CBBlueLightClient") as? NSObject.Type else { return nil }
        let client = type.init()
        guard client.responds(to: Self.getStatusSelector), client.responds(to: Self.setBlockSelector),
              let isOn = Self.isNightShiftOn(client) else { return nil }
        self.client = client
        self.isOn = isOn

        // Called on a CoreBrightness queue whenever any part of the status changes.
        let changed: @convention(block) () -> Void = { [weak self] in
            Task { @MainActor in
                guard let self, let isOn = Self.isNightShiftOn(self.client), isOn != self.isOn else { return }
                self.isOn = isOn
                onChange(isOn)
            }
        }
        unsafeBitCast(client.method(for: Self.setBlockSelector), to: SetBlock.self)(client, Self.setBlockSelector, changed)
    }

    isolated deinit {
        unsafeBitCast(client.method(for: Self.setBlockSelector), to: SetBlock.self)(client, Self.setBlockSelector, nil)
    }

    /// `getBlueLightStatus:` fills in a 40-byte C struct that begins `BOOL active; BOOL enabled;`, where
    /// `enabled` means Night Shift is warming the screen now.
    private nonisolated static func isNightShiftOn(_ client: NSObject) -> Bool? {
        var status = [UInt8](repeating: 0, count: 64)
        let getStatus = unsafeBitCast(client.method(for: getStatusSelector), to: GetStatus.self)
        let filled = status.withUnsafeMutableBytes { getStatus(client, getStatusSelector, $0.baseAddress!) }
        return filled ? status[1] != 0 : nil
    }
}
