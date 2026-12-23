// Whether what was typed means something with a name. No Solid, DOM or Tauri imports, so Node can run the tests.

const wordsIn = (text: string) =>
  text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);

const begun = (typed: string[], text: string) => {
  const words = wordsIn(text);
  return typed.every((t) => words.some((w) => w.startsWith(t)));
};

/**
 * How well `query` fits: 0 when the name begins with it, 1 when each typed word begins a word of the
 * name, 2 when it takes the other words as well, and `null` when it does not fit. Nothing typed fits all.
 */
export function rank(query: string, name: string, more = ""): number | null {
  const typed = wordsIn(query);
  if (name.toLowerCase().startsWith(query.trim().toLowerCase())) return 0;
  if (begun(typed, name)) return 1;
  return begun(typed, `${name} ${more}`) ? 2 : null;
}
