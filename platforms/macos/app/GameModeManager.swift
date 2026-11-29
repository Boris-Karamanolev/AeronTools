import Foundation
import SwiftUI

// MARK: - GameModePolicy & Status

nonisolated public enum GameModePolicy: String, CaseIterable, Identifiable, Equatable, Sendable {
    case automatic = "auto"
    case forcedOn = "on"
    case forcedOff = "off"

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .automatic: return "Automatic"
        case .forcedOn: return "Forced On"
        case .forcedOff: return "Forced Off"
        }
    }
}

nonisolated public struct GameModeStatus: Equatable, Sendable {
    public let isActive: Bool
    public let policy: GameModePolicy

    public var isForcedOn: Bool {
        policy == .forcedOn
    }

    public var displayText: String {
        let state = isActive ? "On" : "Off"
        return "\(state) · \(policy.title)"
    }
}

// MARK: - GameModeManager

@Observable
@MainActor
public final class GameModeManager {
    public static let shared = GameModeManager()

    public private(set) var status: GameModeStatus?
    public private(set) var isUpdating: Bool = false
    public private(set) var errorMessage: String?

    public var isGameModeActive: Bool {
        status?.isActive == true
    }

    public var isForcedOn: Bool {
        status?.isForcedOn == true
    }

    public var statusText: String {
        if let status {
            return status.displayText
        }
        if let errorMessage {
            return errorMessage
        }
        return "Checking…"
    }

    private init() {
        guard !AppDelegate.isRunningTests else { return }
        Task {
            await refreshStatus()
        }
    }

    /// Reads Game Mode through the engine, which runs Apple's `gamepolicyctl`.
    public func refreshStatus() async {
        apply(await SharedCoreEngine.shared.gameMode(refresh: true))
    }

    public func forceGameModeOn() {
        setPolicy(.forcedOn)
    }

    public func toggleForcedOn() {
        setPolicy(isForcedOn ? .automatic : .forcedOn)
    }

    public func setPolicy(_ policy: GameModePolicy) {
        guard !isUpdating else { return }
        isUpdating = true
        Task {
            defer { isUpdating = false }
            if let state = await SharedCoreEngine.shared.setGameMode(CoreGameModePolicy(policy)) {
                apply(state)
            } else {
                errorMessage = "Unable to set Game Mode"
                await refreshStatus()
            }
        }
    }

    private func apply(_ state: CoreGameModeState?) {
        guard let state, state.supported else {
            status = nil
            errorMessage = "Unavailable"
            return
        }
        status = GameModeStatus(isActive: state.isActive, policy: GameModePolicy(state.policy))
        errorMessage = nil
    }
}

private extension GameModePolicy {
    init(_ policy: CoreGameModePolicy) {
        switch policy {
        case .automatic: self = .automatic
        case .forcedOn: self = .forcedOn
        case .forcedOff: self = .forcedOff
        }
    }
}

private extension CoreGameModePolicy {
    init(_ policy: GameModePolicy) {
        switch policy {
        case .automatic: self = .automatic
        case .forcedOn: self = .forcedOn
        case .forcedOff: self = .forcedOff
        }
    }
}
