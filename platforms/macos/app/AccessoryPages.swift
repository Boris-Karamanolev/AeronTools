import SwiftUI

// MARK: - Pages

struct AccessoryPage: Identifiable {
    let id: String
    let title: String
    let systemImage: String
    let name: String
    let connected: Bool
    let status: String
    let batteryPercent: Int?
    let isCharging: Bool
    let hasBattery: Bool
}

func accessoryPages(from accessories: CoreAccessoriesSnapshot?) -> [AccessoryPage] {
    let mx = accessories?.mxMaster
    let keys = accessories?.mxKeyboard
    let gMouse = accessories?.logitechGMouse
    let gKeys = accessories?.logitechGKeyboard
    let keychron = accessories?.keychronM3Mini
    let razer = accessories?.razerDock
    let satechi = accessories?.satechiHub
    return [
        page("mx-master", "MX Master", "computermouse", mx?.name, mx?.connected, mx?.connection, mx?.batteryPercent, mx?.isCharging, true),
        page("mx-keyboard", "MX Keyboard", "keyboard", keys?.name, keys?.connected, keys?.connection, keys?.batteryPercent, keys?.isCharging, true),
        page("logitech-g-mouse", "G Mouse", "computermouse", gMouse?.name, gMouse?.connected, gMouse?.connection, gMouse?.batteryPercent, gMouse?.isCharging, true),
        page("logitech-g-keyboard", "G Keyboard", "keyboard", gKeys?.name, gKeys?.connected, gKeys?.connection, gKeys?.batteryPercent, gKeys?.isCharging, true),
        page("keychron", "Keychron", "computermouse", keychron?.name, keychron?.connected, keychron?.connection, keychron?.batteryPercent, keychron?.isCharging, true),
        page("razer-dock", "Razer Dock", "cable.connector", razer?.name, razer?.connected, nil, nil, false, false),
        page("satechi", "Satechi", "cable.connector", satechi?.name, satechi?.connected, nil, nil, false, false),
    ]
}

func page(
    _ id: String,
    _ title: String,
    _ symbol: String,
    _ name: String?,
    _ connected: Bool?,
    _ connection: CoreAccessoryConnection?,
    _ battery: UInt8?,
    _ charging: Bool?,
    _ hasBattery: Bool
) -> AccessoryPage {
    let isConnected = connected ?? false
    return AccessoryPage(
        id: id,
        title: title,
        systemImage: symbol,
        name: (name?.isEmpty == false ? name : nil) ?? title,
        connected: isConnected,
        status: isConnected ? (connection?.title ?? "Connected") : "Not connected",
        batteryPercent: battery.map(Int.init),
        isCharging: charging ?? false,
        hasBattery: hasBattery
    )
}

extension CoreAccessoryConnection {
    var title: String {
        switch self {
        case .bluetoothLe: return "Bluetooth"
        case .logiBolt: return "Logi Bolt"
        case .unifying: return "Unifying Receiver"
        case .lightspeed: return "LIGHTSPEED"
        case .usbWired: return "USB"
        case .thunderbolt: return "Thunderbolt"
        case .wireless4k: return "2.4 GHz"
        }
    }
}

extension CoreButtonAction {
    var swiftAction: AccessoryButtonAction {
        switch self {
        case .systemDefault: return .systemDefault
        case .missionControl: return .missionControl
        case .appExpose: return .appExpose
        case .showDesktop: return .showDesktop
        case .launchpad: return .launchpad
        case .spaceLeft: return .spaceLeft
        case .spaceRight: return .spaceRight
        case .navigateBack: return .navigateBack
        case .navigateForward: return .navigateForward
        case .playPause: return .playPause
        case .mutePointerDisplay: return .mutePointerDisplay
        case .toggleBuiltinScreen: return .toggleMacBookScreen
        case .toggleCaffeine: return .toggleCaffeine
        case .toggleWheelMode: return .toggleWheelMode
        case .copy: return .copy
        case .paste: return .paste
        }
    }

    init(swift action: AccessoryButtonAction) {
        switch action {
        case .systemDefault: self = .systemDefault
        case .missionControl: self = .missionControl
        case .appExpose: self = .appExpose
        case .showDesktop: self = .showDesktop
        case .launchpad: self = .launchpad
        case .spaceLeft: self = .spaceLeft
        case .spaceRight: self = .spaceRight
        case .navigateBack: self = .navigateBack
        case .navigateForward: self = .navigateForward
        case .playPause: self = .playPause
        case .mutePointerDisplay: self = .mutePointerDisplay
        case .toggleMacBookScreen: self = .toggleBuiltinScreen
        case .toggleCaffeine: self = .toggleCaffeine
        case .toggleWheelMode: self = .toggleWheelMode
        case .copy: self = .copy
        case .paste: self = .paste
        }
    }
}

extension CoreMxMasterState {
    func options() -> CoreMxMasterOptions {
        CoreMxMasterOptions(
            standardVerticalScroll: standardVerticalScroll,
            smoothScrolling: smoothScrolling,
            scrollSpeedMultiplier: scrollSpeedMultiplier,
            thumbwheelAction: thumbwheelAction,
            invertThumbwheel: invertThumbwheel,
            middleButtonAction: middleButtonAction,
            backButtonAction: backButtonAction,
            forwardButtonAction: forwardButtonAction,
            gestureButtonAction: gestureButtonAction,
            modeShiftButtonAction: modeShiftButtonAction,
            hapticPanelButtonAction: hapticPanelButtonAction,
            gesturesEnabled: gesturesEnabled,
            gestureUpAction: gestureUpAction,
            gestureDownAction: gestureDownAction,
            gestureLeftAction: gestureLeftAction,
            gestureRightAction: gestureRightAction,
            savesToMouse: savesToMouse
        )
    }
}


// MARK: - Cards

struct AccessoryCardsView: View {
    private var engine: SharedCoreEngine { .shared }

    var body: some View {
        ForEach(accessoryPages(from: engine.snapshot?.accessories).filter(\.connected)) { page in
            AccessoryCardHeader(
                systemImage: page.systemImage,
                name: page.name,
                status: page.status,
                isOnline: page.connected,
                batteryPercent: page.batteryPercent,
                isCharging: page.isCharging
            )
            .accessoryCardStyle()
        }
    }
}
