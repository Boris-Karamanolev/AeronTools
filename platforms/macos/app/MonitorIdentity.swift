import CoreGraphics

// MARK: - MonitorIdentity

/// EDID-derived identity that survives reconnects and reboots, unlike CGDirectDisplayID.
/// Two identical monitors without serial numbers share an identity; callers disambiguate by display ID order.
nonisolated struct MonitorIdentity: Hashable, Sendable {
    let vendor: UInt32
    let model: UInt32
    let serial: UInt32

    init(vendor: UInt32, model: UInt32, serial: UInt32) {
        self.vendor = vendor
        self.model = model
        self.serial = serial
    }

    init(displayID: CGDirectDisplayID) {
        self.init(vendor: CGDisplayVendorNumber(displayID),
                  model: CGDisplayModelNumber(displayID),
                  serial: CGDisplaySerialNumber(displayID))
    }

    var key: String { "\(vendor)-\(model)-\(serial)" }
}
