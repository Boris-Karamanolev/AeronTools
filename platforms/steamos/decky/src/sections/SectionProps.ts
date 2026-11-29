import type { AppSnapshot } from "../../../../../ui/src/types";
import type { SendImmediate, SendThrottled } from "../useDaemonState";

/** What every panel section gets: the daemon state and the two ways to send a change. */
export interface SectionProps {
  state: AppSnapshot;
  sendImmediate: SendImmediate;
  sendThrottled: SendThrottled;
}
