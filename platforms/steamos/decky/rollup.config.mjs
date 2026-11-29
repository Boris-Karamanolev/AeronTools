import typescript from "@rollup/plugin-typescript";

export default {
  input: "src/index.tsx",
  output: {
    file: "dist/index.js",
    format: "es",
    inlineDynamicImports: true,
  },
  external: [
    "react",
    "react-dom",
    "react/jsx-runtime",
    "react/jsx-dev-runtime",
    "@decky/ui",
    "@decky/api",
  ],
  plugins: [
    typescript({
      tsconfig: "./tsconfig.json",
      // The panel shares ui/src modules with the desktop app, which live outside this folder.
      filterRoot: "../../..",
      compilerOptions: {
        noEmit: false,
        declaration: false,
        declarationMap: false,
        sourceMap: false,
      },
    }),
  ],
};
