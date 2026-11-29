import { callable } from "@decky/api";
import type { AppSnapshot } from "../../../../ui/src/types";

/** The Python side of the plugin relays these to aeron-daemon's local HTTP API. */
export const getState = callable<[], AppSnapshot>("get_state");
export const postAction = callable<[path: string, payload: Record<string, unknown>], AppSnapshot>(
  "post_action"
);
