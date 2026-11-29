import type { AppSnapshot } from "../../../../../ui/src/types";
import type { Compose, SendImmediate, SendThrottled } from "../useDaemonState";

/** What every panel section gets: the daemon state, the two ways to send a change, and
 * `compose` for the body of a route that takes several fields at once. */
export interface SectionProps {
  state: AppSnapshot;
  compose: Compose;
  sendImmediate: SendImmediate;
  sendThrottled: SendThrottled;
}
