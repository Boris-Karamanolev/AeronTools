import Observation
import SwiftUI

// Several accessory settings travel to the engine as one group: the engine call takes every field of
// the group, not just the one that changed. A control that fills the other fields in from the state it
// was drawn with sends stale siblings when two edits are made before the engine has answered the
// first, and the second edit undoes the first. Everything here builds the group from the latest known
// state plus the edits still on their way instead.

/// Local edits to setting groups that the engine hasn't answered yet.
@Observable
final class PendingSettingEdits {
    static let shared = PendingSettingEdits()

    /// Per setting group: the group as it will be once every edit made so far has been applied.
    private var drafts: [String: Any] = [:]
    @ObservationIgnored private var writesInFlight: [String: Int] = [:]

    /// The group to show and to build the next edit from: the pending draft if there is one,
    /// otherwise what the engine last published.
    func value<Payload>(_ key: String, engine: Payload?) -> Payload? {
        (drafts[key] as? Payload) ?? engine
    }

    /// Applies an edit on top of the pending draft, or the engine's state when nothing is pending, and
    /// returns the whole group to send. Each call is one write, to be matched by one `finish`.
    /// Nil when the accessory has no such group right now.
    func begin<Payload>(_ key: String, engine: Payload?, _ change: (inout Payload) -> Void) -> Payload? {
        guard var payload = value(key, engine: engine) else { return nil }
        change(&payload)
        drafts[key] = payload
        writesInFlight[key, default: 0] += 1
        return payload
    }

    /// The engine has answered one write of the group. Its answer has been published by then, so once
    /// no write is left the draft goes and the engine's state shows again, including when the device
    /// refused the change. An unrelated publish in between, such as a battery reading, must not drop
    /// the draft: the next edit would be built without the edits still on their way.
    func finish(_ key: String) {
        let remaining = (writesInFlight[key] ?? 0) - 1
        if remaining > 0 {
            writesInFlight[key] = remaining
        } else {
            writesInFlight[key] = nil
            drafts[key] = nil
        }
    }
}

/// One setting group: where it is in the accessories the engine publishes, and the call that writes it.
struct EngineSetting<Payload> {
    let key: String
    let read: (CoreAccessoriesSnapshot) -> Payload?
    let write: (SharedCoreEngine, Payload) async -> Void
}

// MARK: - Groups

struct MxSmartShiftSettings: Equatable {
    var wheelMode: CoreWheelMode
    var enabled: Bool
    var threshold: UInt8
}

struct MxKeyboardBacklightSettings: Equatable {
    var enabled: Bool
    var automatic: Bool
    var batterySaving: Bool
    var level: UInt8
    var durationSeconds: UInt16
    var effect: CoreBacklightEffect
}

struct GMouseOptionSettings: Equatable {
    var backButton: CoreButtonAction
    var forwardButton: CoreButtonAction
    var savesToOnboardProfile: Bool
}

struct GKeyboardLightingSettings: Equatable {
    var brightness: UInt16
    var lighting: CoreRgbLighting
}

struct KeychronSettings: Equatable {
    var activeStage: UInt8
    /// The DPI of the active stage.
    var dpi: UInt16
    var reportRateHz: UInt16
    var liftOffMm: UInt8
    var motionSync: Bool
    var angleSnapping: Bool
}

struct SideButtonSettings: Equatable {
    var backButton: CoreButtonAction
    var forwardButton: CoreButtonAction
}

enum AccessorySettings {
    static let mxMasterOptions = EngineSetting<CoreMxMasterOptions>(
        key: "mxMaster.options",
        read: { $0.mxMaster.options },
        write: { await $0.setMxMasterOptions($1) }
    )

    static let mxSmartShift = EngineSetting<MxSmartShiftSettings>(
        key: "mxMaster.smartShift",
        read: { snapshot in
            let device = snapshot.mxMaster
            return MxSmartShiftSettings(wheelMode: device.wheelMode, enabled: device.smartShiftEnabled, threshold: device.smartShiftThreshold)
        },
        write: { await $0.setMxMasterSmartShift(wheelMode: $1.wheelMode, smartShiftEnabled: $1.enabled, threshold: $1.threshold) }
    )

    static let mxKeyboardBacklight = EngineSetting<MxKeyboardBacklightSettings>(
        key: "mxKeyboard.backlight",
        read: { snapshot in
            let device = snapshot.mxKeyboard
            return MxKeyboardBacklightSettings(
                enabled: device.backlightEnabled,
                automatic: device.automaticBrightness,
                batterySaving: device.batterySaving,
                level: device.backlightLevel,
                durationSeconds: device.durationSeconds,
                effect: device.backlightEffect
            )
        },
        write: { engine, backlight in
            await engine.setMxKeyboardBacklight(
                enabled: backlight.enabled,
                autoBrightness: backlight.automatic,
                batterySaving: backlight.batterySaving,
                level: backlight.level,
                durationSeconds: backlight.durationSeconds,
                effect: backlight.effect
            )
        }
    )

    static let gMouseOptions = EngineSetting<GMouseOptionSettings>(
        key: "logitechGMouse.options",
        read: { snapshot in
            let device = snapshot.logitechGMouse
            return GMouseOptionSettings(
                backButton: device.backButtonAction,
                forwardButton: device.forwardButtonAction,
                savesToOnboardProfile: device.savesToOnboardProfile
            )
        },
        write: { engine, options in
            await engine.setLogitechGOptions(
                backButton: options.backButton,
                forwardButton: options.forwardButton,
                savesToOnboardProfile: options.savesToOnboardProfile
            )
        }
    )

    static let gMouseTriggers = EngineSetting<CoreTriggerSettings>(
        key: "logitechGMouse.triggers",
        read: { $0.logitechGMouse.triggers },
        write: { await $0.setLogitechGTriggers($1) }
    )

    static let gKeyboardLighting = EngineSetting<GKeyboardLightingSettings>(
        key: "logitechGKeyboard.lighting",
        read: { GKeyboardLightingSettings(brightness: $0.logitechGKeyboard.brightness, lighting: $0.logitechGKeyboard.lighting) },
        write: { await $0.setGKeyboardLighting(brightness: $1.brightness, lighting: $1.lighting) }
    )

    static let keychron = EngineSetting<KeychronSettings>(
        key: "keychron.settings",
        read: { snapshot in
            let device = snapshot.keychronM3Mini
            return KeychronSettings(
                activeStage: device.activeStage,
                dpi: keychronStageDpi(device.stageDpis, stage: device.activeStage),
                reportRateHz: device.reportRateHz,
                liftOffMm: device.liftOffMm,
                motionSync: device.motionSync,
                angleSnapping: device.angleSnapping
            )
        },
        write: { engine, settings in
            await engine.setKeychronSettings(
                activeStage: settings.activeStage,
                dpi: settings.dpi,
                reportRateHz: settings.reportRateHz,
                liftOffMm: settings.liftOffMm,
                motionSync: settings.motionSync,
                angleSnapping: settings.angleSnapping
            )
        }
    )

    static let keychronSideButtons = EngineSetting<SideButtonSettings>(
        key: "keychron.sideButtons",
        read: { snapshot in
            let device = snapshot.keychronM3Mini
            return SideButtonSettings(backButton: device.backButtonAction, forwardButton: device.forwardButtonAction)
        },
        write: { await $0.setKeychronSideButtons(backButton: $1.backButton, forwardButton: $1.forwardButton) }
    )

    static let razerLighting = EngineSetting<CoreRazerLighting>(
        key: "razerDock.lighting",
        read: { $0.razerDock.lighting },
        write: { await $0.setRazerDockLighting(brightness: nil, lighting: $1) }
    )

    /// The DPI stored for a stage, or a common default when the mouse lists no such stage.
    static func keychronStageDpi(_ stageDpis: [UInt16], stage: UInt8) -> UInt16 {
        stageDpis.indices.contains(Int(stage)) ? stageDpis[Int(stage)] : 1600
    }
}

// MARK: - Controls

extension AccessoriesSettingsTabView {
    /// The group as it should be shown: the engine's state with the edits still on their way applied.
    func pending<Payload>(_ setting: EngineSetting<Payload>) -> Payload? {
        PendingSettingEdits.shared.value(setting.key, engine: engine.accessories.flatMap(setting.read))
    }

    /// Changes one or more fields of a group and sends the whole group, built from the latest known
    /// state plus pending edits at the time of the edit, never from the state a control was drawn with.
    func edit<Payload>(_ setting: EngineSetting<Payload>, _ change: (inout Payload) -> Void) {
        let edits = PendingSettingEdits.shared
        let engine = engine
        guard let payload = edits.begin(setting.key, engine: engine.accessories.flatMap(setting.read), change) else {
            return
        }
        Task {
            await setting.write(engine, payload)
            edits.finish(setting.key)
        }
    }

    /// A binding to one field of a group. `fallback` is only read while the accessory is absent.
    func engineBinding<Payload, Value>(
        _ setting: EngineSetting<Payload>,
        keyPath: WritableKeyPath<Payload, Value>,
        default fallback: Value
    ) -> Binding<Value> {
        engineBinding(setting, get: { $0[keyPath: keyPath] }, default: fallback) { $0[keyPath: keyPath] = $1 }
    }

    /// A binding whose value takes more than one field of the group, read with `get` and written with `write`.
    func engineBinding<Payload, Value>(
        _ setting: EngineSetting<Payload>,
        get: @escaping (Payload) -> Value,
        default fallback: Value,
        write: @escaping (inout Payload, Value) -> Void
    ) -> Binding<Value> {
        Binding(
            get: { pending(setting).map(get) ?? fallback },
            set: { value in edit(setting) { write(&$0, value) } }
        )
    }
}
