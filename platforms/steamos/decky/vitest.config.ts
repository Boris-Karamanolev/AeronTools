import { defineConfig } from "vitest/config";

// Only the pure modules are tested here: the panel's components need @decky/ui, which exists
// only inside Steam.
export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["test/**/*.test.{ts,tsx}"],
    setupFiles: ["./test/setup.ts"],
  },
});
