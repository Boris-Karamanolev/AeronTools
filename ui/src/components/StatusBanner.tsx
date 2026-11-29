import { AlertTriangle, X } from "lucide-react";
import type { StoreNotice } from "../snapshotStore";

interface StatusBannerProps {
  notice: StoreNotice | null;
  onDismiss: () => void;
}

/** One line of trouble over the content: a change that didn't go through, or a backend that went quiet. */
export function StatusBanner({ notice, onDismiss }: StatusBannerProps) {
  if (!notice) return null;
  const title =
    notice.kind === "offline"
      ? "Not connected. Showing the last known state."
      : "That change didn't go through.";
  return (
    <div
      role="alert"
      className="flex items-start gap-[7px] rounded-[9px] border border-[#ff453a]/30 bg-[#ff453a]/[0.12] px-[10px] py-[7px] text-[11px] leading-[1.35]"
    >
      <AlertTriangle className="mt-[1.5px] h-[12.5px] w-[12.5px] shrink-0 text-[#ff453a]" strokeWidth={2.2} />
      <div className="min-w-0 flex-1">
        <p className="font-semibold text-[#ff453a]">{title}</p>
        <p className="break-words text-white/55">{notice.message}</p>
      </div>
      <button
        type="button"
        aria-label="Dismiss"
        onClick={onDismiss}
        className="-mr-[3px] shrink-0 rounded-[5px] p-[2px] text-white/45 transition-colors hover:bg-white/[0.08] hover:text-white/85"
      >
        <X className="h-[12px] w-[12px]" strokeWidth={2.2} />
      </button>
    </div>
  );
}
