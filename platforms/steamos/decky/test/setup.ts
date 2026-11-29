import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// @decky/api and @decky/ui talk to Steam's injected globals. Stand in for them so a module that
// imports them can still load; tests that need behaviour mock ../src/api themselves.
vi.mock("@decky/api", () => ({
  callable: () => vi.fn(() => Promise.reject(new Error("@decky/api is not available in tests"))),
  definePlugin: (fn: unknown) => fn,
}));
vi.mock("@decky/ui", () => ({}));

afterEach(() => cleanup());
