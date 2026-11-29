// @ref LLP 1094.001 D3 — the drag this page began, for a drop of it in this page. A browser hands a page's own drag its
// shipped files as links alone (drag-out.js: their bytes cannot be read inside `dragstart`), so a drop of the drag in
// the page that began it takes its files from here, as a drop inside a native app takes the files its drag offers.
// Kept apart from drag-out.js, so that a page that only takes drops does not load the drag's own code.

/** The files of the drag the page began, `{ href, name, type }` each, until it ends; null for none. */
let files = null;

/** The page began a drag that carries `list`, or one that carries no file. */
export function began(list) {
  files = list?.length ? list : null;
}

/** The page's drag ended or was cancelled. */
export function ended() {
  files = null;
}

/** The files of the page's own drag, when `dataTransfer` is that drag: it carries each of the files' links (another
 * app's drop carries none of them). Else none. */
export function ownFiles(dataTransfer) {
  if (!files) return [];
  const links = new Set((dataTransfer?.getData?.('text/uri-list') || '').split(/\r?\n/).map((line) => line.trim()));
  return files.every((file) => links.has(file.href)) ? files : [];
}
