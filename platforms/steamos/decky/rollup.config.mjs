import deckyPlugin from "@decky/rollup";
import typescript from "@rollup/plugin-typescript";

// Decky Loader's own preset decides the bundle format. Steam's page has no import map, so a bare
// `import … from "react"` cannot load there: the preset turns react, react/jsx-runtime, react-dom
// and @decky/ui into reads of the globals Decky Loader sets (SP_REACT, SP_JSX, SP_REACTDOM, DFL),
// and bundles @decky/api with plugin.json inlined as its manifest.
const config = deckyPlugin({
  output: { inlineDynamicImports: true },
});

// The preset's TypeScript plugin only compiles files under this folder. The panel shares ui/src
// modules with the desktop app, so swap in one whose filter reaches the repository root.
const sharedSources = typescript({
  tsconfig: "./tsconfig.json",
  filterRoot: "../../..",
  compilerOptions: {
    noEmit: false,
    declaration: false,
    declarationMap: false,
    sourceMap: true,
    inlineSources: true,
  },
});
const presetTypescript = config.plugins.findIndex((plugin) => plugin?.name === "typescript");
if (presetTypescript < 0) {
  throw new Error("@decky/rollup no longer has a typescript plugin to replace");
}
config.plugins[presetTypescript] = sharedSources;

export default config;
