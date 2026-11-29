// @ref LLP 1094.001 D1–D3 — a drag into the page, on both web targets: what a node with `drop` takes, asked while the
// browser's `dragover` waits for an answer, and what its drop carries, read while the drop event lasts (HTML keeps a
// drag's data from the page until then). The JS target's files.js and the wasm target's binding (`dragEvent`) take the
// drop; documents-glue.js tracks the nodes a drag is over.

import { ownFiles } from './page-drag.js';

/** A field that inserts a drop's text itself while it can be edited: a text input, a textarea or an editable element.
 * The agent's Chrome drop asks it too (scripts/agent-drag.mjs). */
export const FIELDS = ':is(input:is(:not([type]), [type=text i], [type=search i], [type=url i], [type=tel i], [type=email i], [type=password i], [type=number i]), textarea, [contenteditable]:not([contenteditable="false" i])):not(:disabled, [readonly])';

/** Whether a drag carries what a node with `drop` takes: files, plain text or a link. */
export const carries = (dataTransfer) => ['Files', 'text/plain', 'text/uri-list'].some((type) => dataTransfer?.types?.includes(type));

/** Whether `node`, which declares `drop`, takes the drag of `event`: one that carries what it takes, unless it is a drag
 * of plain text and no files over a field inside the node, which inserts it (D2), as HTML inserts a drop's `text/plain`.
 * The browser drops it only when its source allows the copy this answers (HTML's drag-and-drop processing model), so
 * the source's `effectAllowed` is not asked. */
export function takes(node, event) {
  const dataTransfer = event.dataTransfer;
  if (!carries(dataTransfer)) return false;
  if (dataTransfer.types.includes('Files') || !dataTransfer.types.includes('text/plain')) return true;
  const field = event.target?.closest?.(FIELDS);
  return !field || field === node || !node.contains(field);
}

/** A drop's plain text and its first link that is not a file (D1): `text/uri-list`'s first line that is neither a
 * comment nor a `file:` URL, nor one of `files`, the links of the files it delivers. A lone UTF-16 surrogate becomes
 * U+FFFD, since the runner reads Unicode text. */
export function words(dataTransfer, files = new Set()) {
  const url = (dataTransfer.getData('text/uri-list') || '').split(/\r?\n/).map((line) => line.trim())
    .find((line) => line && !line.startsWith('#') && !/^file:/i.test(line) && !files.has(line)) ?? '';
  const whole = (text) => text.toWellFormed?.() ?? text;
  return { text: whole(dataTransfer.getData('text/plain')), url: whole(url) };
}

/** Read the drop of `event` while it lasts and hand `deliver(files, text, url)` what arrived: its text and link at once,
 * its files once `glue()` (documents-glue.js) has minted them, a file that cannot be read left out. A drop of the drag
 * this page began carries its files as links alone, and takes the files themselves from the page's origin
 * (page-drag.js), as a drop inside a native app takes those its drag offers. `deliver` answers
 * false when its node is gone. A drop that delivered nothing is a leave at the nodes the drag was over (`exactLeave`),
 * and a drop that waits for its files holds a newer drag's enters there until it lands (`exactWaits`, `exactLands`),
 * all documents-glue.js's. Returns the pending work, for the agent's `clock settle` to wait on. */
export function receive(event, glue, deliver, say) {
  const dataTransfer = event.dataTransfer;
  // Handles are asked for while the event lasts, as the browser hands them over only then
  const items = [...dataTransfer.items].filter((item) => item.kind === 'file'), own = items.length ? [] : ownFiles(dataTransfer);
  const { text, url } = words(dataTransfer, new Set(own.map((file) => file.href)));
  const handles = items.map((item) => item.getAsFileSystemHandle?.().catch(() => null) ?? null), entries = items.map((item) => item.webkitGetAsEntry?.() ?? null);
  const files = [...dataTransfer.files];
  const settle = (found) => {
    const any = found.length || text || url;
    if (any && deliver(found, text, url) !== false) return;
    event.exactLeave?.();
    say(any ? 'drop: refused: the node it dropped on is gone' : 'drop: refused: nothing it carried arrived');
  };
  if (!items.length && !own.length) return Promise.resolve(settle([]));
  event.exactWaits?.();
  return Promise.resolve(glue?.()).then(async (m) => m ? m.dropped(await Promise.all(handles), own.length ? await Promise.all(own.map(fetched)) : files, entries) : [])
    .catch((e) => { say(`drop: its files could not be read: ${e?.message ?? e}`); return []; })
    .then((found) => { if (!found.length) say('drop: the browser handed over no file'); settle(found); })
    .finally(() => event.exactLands?.());
}

/** A file of the page's own drag, read from the page's origin under the name and type the drag offers it as. */
async function fetched({ href, name, type }) {
  const response = await fetch(href);
  if (!response.ok) throw new Error(`${name}: ${response.status}`);
  return new File([await response.blob()], name, { type });
}

/** A drag's event at `el`, a node of the wasm target (input-glue.js `mouse`), which `fire(kind, line)` dispatches: the
 * browser asks whether `el` takes the drag (`ask`) at the `dragenter` that reaches it and at each `dragover`, as files.js
 * says for the JS target; `dragenter` (55), `dragleave` (56) and the hover's `dragover` at a display frame with the
 * host's answer for the node (71, LLP 1094.000 D18) carry the record documents-glue.js took before any handler of their
 * step ran (`exactLine`), else `line(el, e)`; `drop` (38) goes only to the target the tracker found at the release,
 * before any crossing ran (`exactDropAt`), and delivers what it carries while `live()`. Whether `kind` is a drag's. */
export function dragEvent(kind, el, e, { fire, line, live, track, glue, say }) {
  if (kind === 'ask') {
    if (takes(el, e)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; }
  } else if (kind === 'dragenter' || kind === 'dragleave') fire(kind === 'dragenter' ? 55 : 56, e.exactLine ?? line(el, e));
  else if (kind === 'dragover-heard') fire(71, `${e.exactLine ?? line(el, e)}\n${e.exactAnswer}`);
  else if (kind !== 'drop') return false;
  else if (e.exactDropAt ? e.exactDropAt.el === el : takes(el, e)) {
    e.preventDefault(); e.stopPropagation(); e.exactTaken = true;
    const at = e.exactDropAt?.line ?? line(el, e);
    track(receive(e, glue, (found, text, url) => live() && (fire(38, `${at}\n${JSON.stringify([found, text, url])}`), true), say));
  }
  return true;
}
