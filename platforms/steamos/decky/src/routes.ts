import type { Action, ActionFields } from "../../../../ui/src/types";

/** What a route's body carries: the action's fields, less the display, which its path names. */
type Body<K extends Action["type"]> = Omit<ActionFields<K>, "displayId">;

/**
 * The daemon's routes the panel posts to, and the body each one takes. Every row but the first
 * mirrors a row of `ROUTES` in core/daemon/src/lib.rs, and scripts/parity/check-types.mjs fails CI
 * when the two drift. `/api/refresh` is registered on its own there and takes no body.
 */
export interface RouteBodies {
  "/api/refresh": Record<string, never>;
  "/api/displays/:id/brightness": Body<"setDisplayBrightness">;
  "/api/displays/:id/volume": Body<"setDisplayVolume">;
  "/api/displays/:id/mute": Body<"setDisplayMuted">;
  "/api/displays/:id/input": Body<"setDisplayInput">;
  "/api/caffeine": Body<"setCaffeine">;
  "/api/preferences": Body<"updatePreferences">;
  "/api/accessories/mx-master/dpi": Body<"setMxMasterDpi">;
  "/api/accessories/mx-master/smart-shift": Body<"setMxMasterSmartShift">;
  "/api/accessories/logitech-g/dpi": Body<"setLogitechGDpi">;
  "/api/accessories/logitech-g/report-rate": Body<"setLogitechGReportRate">;
  "/api/accessories/logitech-g/triggers": Body<"setLogitechGTriggers">;
  "/api/accessories/mx-keyboard/backlight": Body<"setMxKeyboardBacklight">;
  "/api/accessories/mx-keyboard/fn-inversion": Body<"setMxKeyboardFnInversion">;
  "/api/accessories/g-keyboard/lighting": Body<"setGKeyboardLighting">;
  "/api/accessories/keychron": Body<"setKeychronSettings">;
  "/api/accessories/razer-dock": Body<"setRazerDockLighting">;
}

export type Route = keyof RouteBodies;

/** A route as it is posted: `:id` stands for any display id. */
type Posted<R extends string> = R extends `${infer Head}:id${infer Tail}` ? `${Head}${string}${Tail}` : R;

/** The body the path `P` takes, or `never` when no route matches it. */
export type BodyFor<P extends string> = {
  [R in Route]: P extends Posted<R> ? RouteBodies[R] : never;
}[Route];

type DisplaySetting = "brightness" | "volume" | "mute" | "input";

/** The path of one display's setting. */
export function displayPath<S extends DisplaySetting>(displayId: string, setting: S) {
  return `/api/displays/${encodeURIComponent(displayId)}/${setting}` as const;
}
