import Foundation
import CoreGraphics
import ObjectiveC.runtime

// MARK: - Dynamic Private CoreGraphics Virtual Display Bridge

/// Dynamically bridges Apple's private `CGVirtualDisplay` classes inside CoreGraphics
/// via the Objective-C runtime so no private bridging header is required.
/// Creates a single extended virtual monitor on macOS 14+ and cleanly unplugs it when deallocated.
final class VirtualDisplayManager {
    nonisolated static let virtualVendorID: UInt32 = 0x1337
    nonisolated static let virtualProductID: UInt32 = 0x51DE

    struct ActiveVirtualDisplay {
        let displayID: CGDirectDisplayID
        let backingObject: NSObject
    }

    private(set) var activeDisplay: ActiveVirtualDisplay?

    /// Returns true if the given `CGDirectDisplayID` belongs to an Aeron Tools virtual display.
    nonisolated static func isVirtualDisplay(_ displayID: CGDirectDisplayID) -> Bool {
        CGDisplayVendorNumber(displayID) == virtualVendorID
    }

    var activeDisplayID: CGDirectDisplayID? {
        activeDisplay?.displayID
    }

    /// Creates or replaces the single virtual extended display.
    /// Returns the `CGDirectDisplayID` if creation succeeds, or `nil` if unavailable.
    func createVirtualDisplay(
        name: String = "Aeron Tools Wireless",
        config: CoreWirelessDisplaySettings
    ) -> CGDirectDisplayID? {
        destroyVirtualDisplay()

        guard
            let descriptorClass = NSClassFromString("CGVirtualDisplayDescriptor") as? NSObject.Type,
            let displayClass = NSClassFromString("CGVirtualDisplay") as? NSObject.Type,
            let settingsClass = NSClassFromString("CGVirtualDisplaySettings") as? NSObject.Type,
            let modeClass = NSClassFromString("CGVirtualDisplayMode") as? NSObject.Type
        else {
            return nil
        }

        let scale = config.scale
        let refreshRate = Double(config.fps)
        let logicalW = config.logicalWidth
        let logicalH = config.logicalHeight
        let maxPixelsW = config.backingPixelWidth
        let maxPixelsH = config.backingPixelHeight

        // 1. Configure CGVirtualDisplayDescriptor
        let descriptor = descriptorClass.init()
        let descriptorValues: [(key: String, value: Any)] = [
            ("name", name),
            ("maxPixelsWide", NSNumber(value: maxPixelsW)),
            ("maxPixelsHigh", NSNumber(value: maxPixelsH)),
            ("sizeInMillimeters", CGSize(width: 380, height: 240)),
            ("vendorID", NSNumber(value: Self.virtualVendorID)),
            ("productID", NSNumber(value: Self.virtualProductID)),
            ("serialNum", NSNumber(value: 0x1001)),
            ("queue", DispatchQueue.main)
        ]
        guard Self.setPrivateValues(descriptorValues, on: descriptor) else { return nil }

        // 2. Instantiate CGVirtualDisplay with exact +1 retain semantics so dealloc unplugs the display
        let allocSel = NSSelectorFromString("alloc")
        let initDescSel = NSSelectorFromString("initWithDescriptor:")
        guard
            let allocMethod = class_getClassMethod(displayClass, allocSel),
            let initDescMethod = class_getInstanceMethod(displayClass, initDescSel)
        else {
            return nil
        }

        typealias AllocIMP = @convention(c) (AnyClass, Selector) -> UnsafeMutableRawPointer?
        typealias InitWithDescriptorIMP = @convention(c) (UnsafeMutableRawPointer, Selector, AnyObject) -> UnsafeMutableRawPointer?

        let allocFn = unsafeBitCast(method_getImplementation(allocMethod), to: AllocIMP.self)
        let initDescFn = unsafeBitCast(method_getImplementation(initDescMethod), to: InitWithDescriptorIMP.self)

        guard
            let rawAllocated = allocFn(displayClass, allocSel),
            let rawInitialized = initDescFn(rawAllocated, initDescSel, descriptor)
        else {
            return nil
        }
        let virtualDisplayObj = Unmanaged<NSObject>.fromOpaque(rawInitialized).takeRetainedValue()

        // 3. Create CGVirtualDisplayMode(s) with exact +1 retain semantics
        let initModeSel = NSSelectorFromString("initWithWidth:height:refreshRate:")
        guard
            let modeAllocMethod = class_getClassMethod(modeClass, allocSel),
            let modeInitMethod = class_getInstanceMethod(modeClass, initModeSel)
        else {
            return nil
        }

        typealias InitModeIMP = @convention(c) (UnsafeMutableRawPointer, Selector, UInt, UInt, Double) -> UnsafeMutableRawPointer?
        let modeAllocFn = unsafeBitCast(method_getImplementation(modeAllocMethod), to: AllocIMP.self)
        let modeInitFn = unsafeBitCast(method_getImplementation(modeInitMethod), to: InitModeIMP.self)

        func makeMode(w: Int, h: Int, hz: Double) -> NSObject? {
            guard
                let rawModeAlloc = modeAllocFn(modeClass, allocSel),
                let rawModeInit = modeInitFn(rawModeAlloc, initModeSel, UInt(w), UInt(h), hz)
            else {
                return nil
            }
            return Unmanaged<NSObject>.fromOpaque(rawModeInit).takeRetainedValue()
        }

        var modes: [NSObject] = []
        if let primaryMode = makeMode(w: logicalW, h: logicalH, hz: refreshRate) {
            modes.append(primaryMode)
        }
        if refreshRate != 30.0, let fallbackMode = makeMode(w: logicalW, h: logicalH, hz: 30.0) {
            modes.append(fallbackMode)
        }
        if scale.usesHiDPI {
            // The backing size is always twice the logical one.
            if let backingMode = makeMode(w: maxPixelsW, h: maxPixelsH, hz: refreshRate) {
                modes.append(backingMode)
            }
        }

        guard !modes.isEmpty else { return nil }

        // 4. Configure CGVirtualDisplaySettings & applySettings:
        let settings = settingsClass.init()
        let settingsValues: [(key: String, value: Any)] = [
            ("hiDPI", NSNumber(value: scale.usesHiDPI ? 1 : 0)),
            ("modes", modes)
        ]
        guard Self.setPrivateValues(settingsValues, on: settings) else { return nil }

        let applySelector = NSSelectorFromString("applySettings:")
        if virtualDisplayObj.responds(to: applySelector) {
            _ = virtualDisplayObj.perform(applySelector, with: settings)
        }

        // 5. Extract displayID
        guard virtualDisplayObj.responds(to: NSSelectorFromString("displayID")),
              let displayIDNumber = virtualDisplayObj.value(forKey: "displayID") as? NSNumber else {
            dlog("CGVirtualDisplay no longer has a displayID property")
            return nil
        }
        let displayID = CGDirectDisplayID(displayIDNumber.uint32Value)
        guard displayID != 0, displayID != kCGNullDirectDisplay else {
            return nil
        }

        // Ensure macOS treats the virtual display as an Extended Desktop rather than Mirroring the main display
        detachFromMirroringIfNeeded(displayID: displayID)

        activeDisplay = ActiveVirtualDisplay(
            displayID: displayID,
            backingObject: virtualDisplayObj
        )

        return displayID
    }

    /// Sets private properties by name, but only when the object still has a setter for every one of them.
    /// `setValue(_:forKey:)` on a property a later macOS renamed or removed raises an Objective-C
    /// exception, which Swift can't catch and which would take the app down; without the setter the
    /// virtual display is reported unavailable and the caller mirrors the main screen instead.
    private static func setPrivateValues(_ values: [(key: String, value: Any)], on object: NSObject) -> Bool {
        for (key, _) in values {
            let setter = NSSelectorFromString("set" + key.prefix(1).uppercased() + key.dropFirst() + ":")
            guard object.responds(to: setter) else {
                dlog("\(type(of: object)) no longer has a '\(key)' property; virtual display unavailable")
                return false
            }
        }
        for (key, value) in values {
            object.setValue(value, forKey: key)
        }
        return true
    }

    /// Ensures the virtual display is configured as a separate extended space instead of mirroring the main display.
    private func detachFromMirroringIfNeeded(displayID: CGDirectDisplayID) {
        if CGDisplayIsInMirrorSet(displayID) != 0 {
            var configRef: CGDisplayConfigRef?
            if CGBeginDisplayConfiguration(&configRef) == .success, let config = configRef {
                CGConfigureDisplayMirrorOfDisplay(config, displayID, kCGNullDirectDisplay)
                CGCompleteDisplayConfiguration(config, .forSession)
            }
        }
    }

    func destroyVirtualDisplay() {
        activeDisplay = nil
    }
}
