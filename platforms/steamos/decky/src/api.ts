import { callable } from "@decky/api";
import type { AppSnapshot } from "../../../../ui/src/types";
import type { BodyFor } from "./routes";

/** The Python side of the plugin relays these to aeron-daemon's local HTTP API. */
export const getState = callable<[], AppSnapshot>("get_state");

const post = callable<[path: string, payload: object], AppSnapshot>("post_action");

/** Posts to one of the daemon's routes. The path picks the body's type, and an unknown path takes none. */
export function postAction<P extends string>(path: P, payload: BodyFor<P>): Promise<AppSnapshot> {
  return post(path, payload);
}
