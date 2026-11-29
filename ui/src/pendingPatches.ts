// Some settings reach the device as one write of several fields: the preferences, a mouse's
// sensor settings, a keyboard's backlight. A frontend changes one field at a time, and fills in
// the rest from the last state it was given. A second change made before the first is answered
// would fill in the first field's old value and so undo it.
//
// So every such write goes through here. The fields the user changed are kept, per setting, until
// their write is answered, and each write is built from the given state plus all of them.

/** A composite write to send, and what to call once it has been answered or has failed. */
export interface PendingWrite<T> {
  /** The state it was built on, with every change still on its way applied over it. */
  value: T;
  /** Forgets this write's change. Call it when the write settles, either way. */
  settle: () => void;
}

export interface PendingPatches {
  /**
   * Records `patch` as on its way for the setting `key`, and returns the whole value to send:
   * `base` with every unsettled patch for the key applied in the order it was made.
   */
  compose<T extends object>(key: string, base: T, patch: Partial<T>): PendingWrite<T>;
  /** `base` as the user last left it: with the key's unsettled patches applied. */
  overlay<T extends object>(key: string, base: T): T;
  /**
   * Forgets the key's oldest patches that `reported` already shows, since those have landed. Only
   * for a state the device reported: one a frontend has patched ahead of the answer shows every
   * change at once and proves nothing.
   */
  reconcile(key: string, reported: object): void;
  /** The number of patches still on their way for the key. */
  count(key: string): number;
}

function sameValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const keys = Object.keys(a);
  return (
    keys.length === Object.keys(b).length &&
    keys.every((k) => sameValue((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]))
  );
}

/** Every field the patch sets already has that value in `base`. */
function reflectedIn(base: object, patch: object): boolean {
  return Object.entries(patch).every(([field, value]) =>
    sameValue((base as Record<string, unknown>)[field], value)
  );
}

export function createPendingPatches(): PendingPatches {
  const pending = new Map<string, object[]>();

  const keep = (key: string, patches: object[]) => {
    if (patches.length > 0) pending.set(key, patches);
    else pending.delete(key);
  };

  return {
    compose<T extends object>(key: string, base: T, patch: Partial<T>): PendingWrite<T> {
      const patches = [...(pending.get(key) ?? []), patch];
      pending.set(key, patches);
      return {
        value: Object.assign({}, base, ...patches) as T,
        settle: () => keep(key, (pending.get(key) ?? []).filter((other) => other !== patch)),
      };
    },

    overlay<T extends object>(key: string, base: T): T {
      const patches = pending.get(key);
      return patches ? (Object.assign({}, base, ...patches) as T) : base;
    },

    reconcile(key, reported) {
      // Oldest first, and no further than the first one still missing: dropping a patch from
      // under a later one would let an older change to the same field show through.
      const patches = pending.get(key) ?? [];
      const landed = patches.findIndex((patch) => !reflectedIn(reported, patch));
      keep(key, landed < 0 ? [] : patches.slice(landed));
    },

    count: (key) => pending.get(key)?.length ?? 0,
  };
}
