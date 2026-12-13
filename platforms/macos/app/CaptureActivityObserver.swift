import CoreAudio
import CoreMediaIO

/// Tells when any app starts or stops recording from the Mac's own microphone or camera: the times macOS shows its
/// privacy dot on the MacBook panel (a microphone or camera plugged in lights no dot there). CoreAudio and CoreMediaIO
/// push every change, so nothing polls.
///
/// CoreAudio reads out which apps record (`kAudioProcessPropertyIsRunningInput`) but never announces a change of it,
/// so the answer is read again whenever an app starts or stops any audio, or an audio device starts or stops. Only
/// recording from a microphone counts: capturing other apps' sound (screen sharing, through replayd) shows no dot.
@MainActor
final class CaptureActivityObserver {
    private(set) var isActive = false
    private let onChange: @MainActor (Bool) -> Void
    /// The audio clients (one per app using CoreAudio), audio devices and cameras listened to.
    private var processes = Set<AudioObjectID>()
    private var devices = Set<AudioObjectID>()
    private var cameras = Set<CMIOObjectID>()

    private static let processList = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyProcessObjectList,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let isRecording = AudioObjectPropertyAddress(
        mSelector: kAudioProcessPropertyIsRunningInput,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let inputDevices = AudioObjectPropertyAddress(
        mSelector: kAudioProcessPropertyDevices,
        mScope: kAudioObjectPropertyScopeInput, mElement: kAudioObjectPropertyElementMain)
    private static let isPlayingOrRecording = AudioObjectPropertyAddress(
        mSelector: kAudioProcessPropertyIsRunning,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let deviceList = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDevices,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let isDeviceInUse = AudioObjectPropertyAddress(
        mSelector: kAudioDevicePropertyDeviceIsRunningSomewhere,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let cameraList = CMIOObjectPropertyAddress(
        mSelector: CMIOObjectPropertySelector(kCMIOHardwarePropertyDevices),
        mScope: CMIOObjectPropertyScope(kCMIOObjectPropertyScopeGlobal),
        mElement: CMIOObjectPropertyElement(kCMIOObjectPropertyElementMain))
    private static let audioTransport = AudioObjectPropertyAddress(
        mSelector: kAudioDevicePropertyTransportType,
        mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    private static let cameraTransport = CMIOObjectPropertyAddress(
        mSelector: CMIOObjectPropertySelector(kCMIODevicePropertyTransportType),
        mScope: CMIOObjectPropertyScope(kCMIOObjectPropertyScopeGlobal),
        mElement: CMIOObjectPropertyElement(kCMIOObjectPropertyElementMain))
    private static let isCameraInUse = CMIOObjectPropertyAddress(
        mSelector: CMIOObjectPropertySelector(kCMIODevicePropertyDeviceIsRunningSomewhere),
        mScope: CMIOObjectPropertyScope(kCMIOObjectPropertyScopeGlobal),
        mElement: CMIOObjectPropertyElement(kCMIOObjectPropertyElementMain))

    /// One block for every audio object and one for every camera, so each can be removed again.
    private lazy var audioListener: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
        MainActor.assumeIsolated { self?.update() }
    }
    private lazy var cameraListener: CMIOObjectPropertyListenerBlock = { [weak self] _, _ in
        MainActor.assumeIsolated { self?.update() }
    }

    /// Calls `onChange` each time recording starts (true) or the last recording stops (false).
    init(onChange: @escaping @MainActor (Bool) -> Void) {
        self.onChange = onChange
        var processList = Self.processList
        AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &processList, .main, audioListener)
        var deviceList = Self.deviceList
        AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &deviceList, .main, audioListener)
        var cameraList = Self.cameraList
        CMIOObjectAddPropertyListenerBlock(CMIOObjectID(kCMIOObjectSystemObject), &cameraList, .main, cameraListener)
        isActive = scan()
    }

    isolated deinit {
        var processList = Self.processList
        AudioObjectRemovePropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &processList, .main, audioListener)
        var deviceList = Self.deviceList
        AudioObjectRemovePropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &deviceList, .main, audioListener)
        var cameraList = Self.cameraList
        CMIOObjectRemovePropertyListenerBlock(CMIOObjectID(kCMIOObjectSystemObject), &cameraList, .main, cameraListener)
        var isPlayingOrRecording = Self.isPlayingOrRecording
        for process in processes {
            AudioObjectRemovePropertyListenerBlock(process, &isPlayingOrRecording, .main, audioListener)
        }
        var isDeviceInUse = Self.isDeviceInUse
        for device in devices {
            AudioObjectRemovePropertyListenerBlock(device, &isDeviceInUse, .main, audioListener)
        }
        var isCameraInUse = Self.isCameraInUse
        for camera in cameras {
            CMIOObjectRemovePropertyListenerBlock(camera, &isCameraInUse, .main, cameraListener)
        }
    }

    private func update() {
        let active = scan()
        guard active != isActive else { return }
        isActive = active
        onChange(active)
    }

    /// Listens to audio clients, devices and cameras that appeared since the last look, then reads whether any
    /// app records.
    private func scan() -> Bool {
        let currentProcesses = Set(Self.audioObjects(Self.processList))
        var isPlayingOrRecording = Self.isPlayingOrRecording
        for process in currentProcesses.subtracting(processes) {
            AudioObjectAddPropertyListenerBlock(process, &isPlayingOrRecording, .main, audioListener)
        }
        // A client or device that went away took its listener with it.
        processes = currentProcesses

        let currentDevices = Set(Self.audioObjects(Self.deviceList))
        var isDeviceInUse = Self.isDeviceInUse
        for device in currentDevices.subtracting(devices) {
            AudioObjectAddPropertyListenerBlock(device, &isDeviceInUse, .main, audioListener)
        }
        devices = currentDevices

        let currentCameras = Set(Self.cameraObjects().filter {
            Self.cameraValue(Self.cameraTransport, of: $0) == kAudioDeviceTransportTypeBuiltIn
        })
        var isCameraInUse = Self.isCameraInUse
        for camera in currentCameras.subtracting(cameras) {
            CMIOObjectAddPropertyListenerBlock(camera, &isCameraInUse, .main, cameraListener)
        }
        cameras = currentCameras

        return processes.contains(where: Self.isRecordingFromBuiltInMicrophone)
            || cameras.contains { Self.cameraValue(Self.isCameraInUse, of: $0) != 0 }
    }

    // MARK: - Reading properties

    private static func isRecordingFromBuiltInMicrophone(_ process: AudioObjectID) -> Bool {
        audioValue(isRecording, of: process) != 0 && audioObjects(inputDevices, of: process).contains {
            audioValue(audioTransport, of: $0) == kAudioDeviceTransportTypeBuiltIn
        }
    }

    private static func audioObjects(
        _ address: AudioObjectPropertyAddress, of object: AudioObjectID = AudioObjectID(kAudioObjectSystemObject)
    ) -> [AudioObjectID] {
        var address = address
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(object, &address, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(object, &address, 0, nil, &size, &ids) == noErr else { return [] }
        return Array(ids.prefix(Int(size) / MemoryLayout<AudioObjectID>.size))
    }

    private static func audioValue(_ address: AudioObjectPropertyAddress, of object: AudioObjectID) -> UInt32 {
        var address = address
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr ? value : 0
    }

    private static func cameraObjects() -> [CMIOObjectID] {
        var address = cameraList
        let system = CMIOObjectID(kCMIOObjectSystemObject)
        var size: UInt32 = 0
        guard CMIOObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [CMIOObjectID](repeating: 0, count: Int(size) / MemoryLayout<CMIOObjectID>.size)
        var used: UInt32 = 0
        guard CMIOObjectGetPropertyData(system, &address, 0, nil, size, &used, &ids) == noErr else { return [] }
        return Array(ids.prefix(Int(used) / MemoryLayout<CMIOObjectID>.size))
    }

    private static func cameraValue(_ address: CMIOObjectPropertyAddress, of object: CMIOObjectID) -> UInt32 {
        var address = address
        var value: UInt32 = 0
        var used: UInt32 = 0
        let size = UInt32(MemoryLayout<UInt32>.size)
        return CMIOObjectGetPropertyData(object, &address, 0, nil, size, &used, &value) == noErr ? value : 0
    }
}
