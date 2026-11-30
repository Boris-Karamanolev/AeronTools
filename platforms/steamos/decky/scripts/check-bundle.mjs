// Fails when the built panel could not load inside Steam.
//
// Decky Loader imports dist/index.js as an ES module from a page with no import map, so the
// bundle must not import anything by a bare name: React and @decky/ui come from the globals the
// loader sets (SP_REACT, SP_JSX, SP_REACTDOM, DFL). It also picks the ES-module loader only when
// the package.json beside plugin.json says `"type": "module"`; otherwise it evals the file as a
// legacy script, where the bundle's `export` is a syntax error.
import { readFileSync } from "node:fs";

const root = new URL("../", import.meta.url);
const bundle = readFileSync(new URL("dist/index.js", root), "utf8");
const pkg = JSON.parse(readFileSync(new URL("package.json", root), "utf8"));
const problems = [];

// Any `import … from "x"`, `import "x"`, `export … from "x"` or `import("x")`.
const specifiers = [
  ...bundle.matchAll(/^\s*(?:import|export)\b[^;'"`]*?\bfrom\s*["']([^"']+)["']/gm),
  ...bundle.matchAll(/^\s*import\s*["']([^"']+)["']/gm),
  ...bundle.matchAll(/\bimport\s*\(\s*["']([^"']+)["']\s*\)/g),
].map((match) => match[1]);
for (const specifier of new Set(specifiers)) {
  problems.push(`dist/index.js imports "${specifier}", which Steam's page cannot resolve`);
}
if (/\brequire\s*\(\s*["'](?:react|react-dom|@decky\/[a-z]+)["']\s*\)/.test(bundle)) {
  problems.push("dist/index.js calls require() for a module Decky Loader provides as a global");
}
if (
  !/^export\s*\{[^}]*\bas\s+default\b[^}]*\}/m.test(bundle) &&
  !/^export\s+default\b/m.test(bundle)
) {
  problems.push("dist/index.js has no default export for Decky Loader to call");
}
for (const global of ["SP_JSX", "DFL"]) {
  if (!new RegExp(`\\b${global}\\.`).test(bundle)) {
    problems.push(`dist/index.js never reads the ${global} global`);
  }
}
if (pkg.type !== "module") {
  problems.push(
    'package.json must say "type": "module", or Decky Loader evals the bundle as a script',
  );
}
if (typeof pkg.version !== "string") {
  problems.push("package.json has no version for Decky Loader to show");
}

if (problems.length > 0) {
  for (const problem of problems) console.error(`check-bundle: ${problem}`);
  process.exit(1);
}
console.log(
  "check-bundle: dist/index.js has no bare imports and reads React and @decky/ui from Decky Loader's globals.",
);
