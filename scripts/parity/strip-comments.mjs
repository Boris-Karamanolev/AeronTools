// Removes `//` and `/* */` comments from TypeScript or Swift source, leaving string
// literals whole: a `//` inside "http://…" is text, not a comment.
//
// It reads strings, not the language. What it gets wrong, and which way each errs:
//   - JSX text isn't a string, so `http://host` there is saved only by the rule that a `//` right
//     after a `:` is a URL. An apostrophe in JSX text ("doesn't") opens a string that runs to the
//     end of the line, so a comment later on that same line is kept.
//   - A regex literal holding `//`, `/*` or a quote is read as code.
//   - A template literal ends at the next backtick, even one nested inside its `${ }`.
// Each of these only ever keeps or drops text on one line or one literal. Rust is read well enough
// for a block without lifetimes or char literals, whose `'` would open a string.

/** @param {string} text */
export function stripComments(text) {
  let out = "";
  let i = 0;
  const n = text.length;
  while (i < n) {
    const ch = text[i];
    const next = text[i + 1];

    if (ch === "/" && next === "*") {
      const end = text.indexOf("*/", i + 2);
      // Keep the line breaks, so what follows stays on its own line.
      out += text.slice(i, end < 0 ? n : end + 2).replace(/[^\n]/g, "");
      i = end < 0 ? n : end + 2;
      continue;
    }
    if (ch === "/" && next === "/" && text[i - 1] !== ":") {
      const end = text.indexOf("\n", i);
      i = end < 0 ? n : end;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      // Swift's multi-line strings open and close with three quotes.
      const quote = ch === '"' && text.startsWith('"""', i) ? '"""' : ch;
      const multiline = quote !== '"' && quote !== "'";
      let j = i + quote.length;
      while (j < n && !text.startsWith(quote, j)) {
        if (!multiline && text[j] === "\n") break;
        j += text[j] === "\\" ? 2 : 1;
      }
      const end = Math.min(n, text.startsWith(quote, j) ? j + quote.length : j);
      out += text.slice(i, end);
      i = end;
      continue;
    }
    out += ch;
    i++;
  }
  return out;
}
