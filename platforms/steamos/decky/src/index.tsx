import { definePlugin } from "@decky/api";
import { ButtonItem, PanelSection, PanelSectionRow } from "@decky/ui";
import { DisplaysSection } from "./sections/DisplaysSection";
import { SystemSection } from "./sections/SystemSection";
import { MxMasterSection } from "./sections/MxMasterSection";
import { GMouseSection } from "./sections/GMouseSection";
import { KeychronSection } from "./sections/KeychronSection";
import { MxKeyboardSection } from "./sections/MxKeyboardSection";
import { GKeyboardSection } from "./sections/GKeyboardSection";
import { RazerDockSection } from "./sections/RazerDockSection";
import { SatechiHubSection } from "./sections/SatechiHubSection";
import { useDaemonState } from "./useDaemonState";

/** The Quick Access panel: one section per display and connected accessory. */
function AeronDeckyPanel() {
  const {
    state,
    error,
    lastError,
    stale,
    refreshing,
    fetchState,
    compose,
    sendImmediate,
    sendThrottled,
    handleRefreshAll,
    dismissError,
  } = useDaemonState();

  // Nothing to show until the daemon has answered once. After that the panel stays up, with a
  // notice over it when the daemon goes quiet.
  if (!state) {
    return (
      <PanelSection title="Aeron Tools">
        <PanelSectionRow>
          <div style={{ fontSize: "12px", opacity: 0.85 }}>
            {error ?? "Connecting to aeron-daemon…"}
          </div>
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem layout="below" onClick={() => fetchState(false)}>
            Retry Connection
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    );
  }

  const acc = state.accessories;
  const anyAccessoryConnected =
    acc.mxMaster.connected ||
    acc.logitechGMouse.connected ||
    acc.keychronM3Mini.connected ||
    acc.mxKeyboard.connected ||
    acc.logitechGKeyboard.connected ||
    acc.razerDock.connected ||
    acc.satechiHub.connected;
  const sectionProps = { state, compose, sendImmediate, sendThrottled };

  return (
    <>
      {/* ---------- A CHANGE THAT FAILED, OR A DAEMON THAT WENT QUIET ---------- */}
      {lastError !== null && (
        <PanelSection title="Change Not Applied">
          <PanelSectionRow>
            <div style={{ fontSize: "12px", opacity: 0.85 }}>{lastError}</div>
          </PanelSectionRow>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={dismissError}>
              Dismiss
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}
      {stale && lastError === null && (
        <PanelSection title="Not Connected">
          <PanelSectionRow>
            <div style={{ fontSize: "12px", opacity: 0.85 }}>
              Showing the last known state. {error}
            </div>
          </PanelSectionRow>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={() => fetchState(false)}>
              Retry Connection
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}

      <DisplaysSection {...sectionProps} />

      <SystemSection {...sectionProps} />

      {acc.mxMaster.connected && <MxMasterSection {...sectionProps} />}

      {acc.logitechGMouse.connected && <GMouseSection {...sectionProps} />}

      {acc.keychronM3Mini.connected && <KeychronSection {...sectionProps} />}

      {acc.mxKeyboard.connected && <MxKeyboardSection {...sectionProps} />}

      {acc.logitechGKeyboard.connected && <GKeyboardSection {...sectionProps} />}

      {acc.razerDock.connected && <RazerDockSection {...sectionProps} />}

      {acc.satechiHub.connected && <SatechiHubSection {...sectionProps} />}

      {/* ---------- FALLBACK WHEN NO PERIPHERALS CONNECTED ---------- */}
      {!anyAccessoryConnected && (
        <PanelSection title="Accessories">
          <PanelSectionRow>
            <div style={{ fontSize: "12px", opacity: 0.7 }}>
              No supported peripherals detected
            </div>
          </PanelSectionRow>
        </PanelSection>
      )}

      {/* ---------- REFRESH ---------- */}
      <PanelSection>
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={refreshing} onClick={handleRefreshAll}>
            {refreshing ? "Refreshing…" : "Refresh Devices"}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    </>
  );
}

export default definePlugin(() => ({
  name: "Aeron Tools",
  content: <AeronDeckyPanel />,
  icon: <span>AT</span>,
}));
