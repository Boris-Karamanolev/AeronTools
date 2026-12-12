import Foundation
import Observation

/// The lit Apple logo on the back of MacBook Pro models with a PROLED XDR display: four LEDs on their own PWM
/// channel, driven by corebrightnessd, which follows the screen's brightness and the room's light. This turns it
/// on and off through CoreBrightness. corebrightnessd keeps the setting itself, for every account and across
/// restarts, so the app stores nothing and runs nothing in between.
@Observable
@MainActor
final class AppleLogoLightController {
    static let shared = AppleLogoLightController()

    private enum Key {
        static let state = "LEPWMState"
        static let mode = "LEBacklightMode"
    }

    /// `Key.mode` values: 0 is off; 1 and 2 both light the logo, 2 being the factory value.
    private enum Raw {
        static let off = 0
        static let on = 2
        static let lit: Set<Int> = [1, 2]
    }

    /// Whether this Mac has the light.
    private(set) var isAvailable = false

    private var storedIsOn = true

    var isOn: Bool {
        get { storedIsOn }
        set {
            guard newValue != storedIsOn, isAvailable else { return }
            storedIsOn = newValue
            set(newValue ? Raw.on : Raw.off, Key.mode)
        }
    }

    @ObservationIgnored private lazy var client: NSObject? = {
        dlopen("/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness", RTLD_LAZY)
        return (NSClassFromString("BrightnessSystemClient") as? NSObject.Type)?.init()
    }()

    private init() {
        guard !AppDelegate.isRunningTests else { return }
        isAvailable = copy(Key.state) is [String: Any]
        storedIsOn = Raw.lit.contains((copy(Key.mode) as? NSNumber)?.intValue ?? Raw.on)
    }

    // MARK: - CoreBrightness

    private func copy(_ key: String) -> Any? {
        let selector = NSSelectorFromString("copyPropertyForKey:")
        guard let client, client.responds(to: selector) else { return nil }
        return client.perform(selector, with: key)?.takeRetainedValue()
    }

    private func set(_ value: Int, _ key: String) {
        let selector = NSSelectorFromString("setProperty:forKey:")
        guard let client, client.responds(to: selector) else { return }
        typealias SetProperty = @convention(c) (AnyObject, Selector, AnyObject, NSString) -> Bool
        let setProperty = unsafeBitCast(client.method(for: selector), to: SetProperty.self)
        if !setProperty(client, selector, value as NSNumber, key as NSString) {
            dlog("Apple logo light: CoreBrightness refused \(key)")
        }
    }
}
