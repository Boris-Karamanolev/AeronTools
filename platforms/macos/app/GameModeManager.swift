import Foundation
import SwiftUI

// MARK: - Game Mode policy and state

nonisolated extension CoreGameModePolicy {
    public var title: String {
        switch self {
        case .automatic: return "Automatic"
        case .forcedOn: return "Forced On"
        case .forcedOff: return "Forced Off"
        }
    }
}

nonisolated extension CoreGameModeState {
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

    /// The engine's last answer. Nil while unknown, or when this Mac has no Game Mode.
    public private(set) var status: CoreGameModeState?
    public private(set) var isUpdating: Bool = false
    private var errorMessage: String?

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

    public func setPolicy(_ policy: CoreGameModePolicy) {
        guard !isUpdating else { return }
        isUpdating = true
        Task {
            defer { isUpdating = false }
            if let state = await SharedCoreEngine.shared.setGameMode(policy) {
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
        status = state
        errorMessage = nil
    }
}
