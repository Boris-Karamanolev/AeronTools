import { defineConfig } from "vitest/config";

// Only the formatters and the state hook are tested here, with the Python bridge mocked: the
// panel's components need @decky/ui, which exists only inside Steam.
export default defineConfig({
  test: {
    environment: "jsdom",
    include: ["test/**/*.test.{ts,tsx}"],
    setupFiles: ["./test/setup.ts"],
  },
});
