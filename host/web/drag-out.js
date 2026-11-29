// @ref LLP 1094.000 D6, D14 — a drag out of the page is the browser's own. A node an author made draggable carries
// HTML's `draggable` attribute (`element.rs`), and as its drag starts this listener gives the drag the node's
// admitted data, read from its `data-` attributes: `text` as `text/plain`, `url` and then each shipped file's
// absolute URL as `text/uri-list`, an image file as `text/html`, and the first file, by its admitted name, as Chrome's `DownloadURL`,
// which Chrome on macOS and Windows saves as a file where the drop lands in the Finder or Explorer; elsewhere the
// receiver reads the URL. A node that carries nothing begins no drag. The node hears the drag's start and end (D16,
// `follow`). The JS target loads it from `drag.js`; the wasm target's glue loads it when a node first turns draggable.

import { began as pageDragBegan, ended as pageDragEnded } from './page-drag.js';
import { DRAG_FIELDS, downForDrag, dragPathFrom, observeDragInput, pressedAt } from './drag-input.js';

/** Whether `el` is a drag's source by its own `draggable`, HTML's enumerated attribute, read in any case. Firefox ignores
 * it on an SVG element and begins the drag of the draggable node around it; Chromium and WebKit begin the drag at the
 * SVG element, which the listener leaves to its script as an element inside the node (Measured). */
const explicit = (el) => el.namespaceURI !== 'http://www.w3.org/2000/svg' && el.matches('[draggable="true" i]');

/** A file's type by its extension, as `expect drag` reads it (`scripts/share-target.mjs`); anything else is bytes. */
const TYPES = {
  txt: 'text/plain', text: 'text/plain', md: 'text/markdown', markdown: 'text/markdown', html: 'text/html', htm: 'text/html',
  csv: 'text/csv', tsv: 'text/tab-separated-values', json: 'application/json', pdf: 'application/pdf', zip: 'application/zip',
  png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', svg: 'image/svg+xml',
  heic: 'image/heic', heif: 'image/heif', mp4: 'video/mp4', mov: 'video/quicktime', m4a: 'audio/mp4', mp3: 'audio/mpeg',
};

export function typeOf(name) {
  const dot = name.lastIndexOf('.'), extension = name.slice(dot + 1).toLowerCase();
  return (dot > 0 && Object.hasOwn(TYPES, extension) && TYPES[extension]) || 'application/octet-stream';
}

/** What keeps a contact from the draggable node around it (LLP 1094.000 D8, rule 3): a control or a text input for
 * every pointer, a read-only Markdown field among them (`markup-editor.js`), and for a mouse also a press, a button or a
 * link, as AppKit's mouse chain keeps it. */
const KEEPS_A_MOUSE = `${DRAG_FIELDS},button,a[href],[data-exact-on~="press"]`;

/** A shipped `assets/` path made absolute against `base`, a trailing space encoded, which the URL parser would
 * otherwise strip. */
const absolute = (entry, base) => new URL(entry.replace(/ +$/, (spaces) => '%20'.repeat(spaces.length)), base).href;
const UNESCAPES = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#39;': "'" };

/** What `node`'s drag carries, `{ text, uris, html, download, files }`, or null when it carries nothing. Its files are
 * shipped `assets/` paths (the page admits nothing else), made absolute against `base`. Its `text/html` is its
 * formatted text (LLP 1094.000 D19), each picture's `src` its shipped file's URL, each colour role resolved as the
 * app shows it now and each `rem` written as `px` at 16, else an image file's `<img>`. `roles` maps an Exact role's
 * name to the CSS the page writes it with; `resolve(css)` is the colour the page computes for a CSS colour. */
export function carried(node, base, roles = {}, resolve = computed(node)) {
  const names = (node.getAttribute('data-datatransfernames') ?? '').split('\n');
  const files = (node.getAttribute('data-datatransferfiles') ?? '').split('\n').filter(Boolean).map((entry, at) => {
    const href = absolute(entry, base);
    const own = entry.slice(entry.lastIndexOf('/') + 1);
    // The name D14 admitted, else the file's own; the type is the file's own suffix's
    return { href, name: names[at] || own, type: typeOf(own) };
  });
  const text = node.getAttribute('data-datatransfertext') || '', url = node.getAttribute('data-datatransferurl') || '';
  if (!text && !url && !files.length) return null;
  const image = files.find((f) => f.type.startsWith('image/'));
  const first = files[0], formatted = node.getAttribute('data-datatransferhtml') || '';
  const escaped = (href) => href.replace(/&/g, '&amp;').replace(/"/g, '&quot;');
  // The canonical form writes each `src` escaped and quoted (exact_plan::canonical_html)
  const unescape = (v) => v.replace(/&(?:amp|lt|gt|quot|#39);/g, (e) => UNESCAPES[e]);
  const linked = formatted.replace(/<img src="([^"]*)"/g, (_, src) => `<img src="${escaped(absolute(unescape(src), base))}"`)
    .replace(/ style="([^"]*)"/g, (_, style) => ` style="${escaped(pageStyle(unescape(style), roles, resolve))}"`);
  return {
    text,
    uris: [url, ...files.map((f) => f.href)].filter(Boolean),
    html: formatted ? linked : image ? `<img src="${escaped(image.href)}">` : '',
    download: first ? `${first.type}:${first.name}:${first.href}` : '',
    files,
  };
}

const SYSTEM = new Set(['accentcolor', 'accentcolortext', 'activetext', 'buttonborder', 'buttonface', 'buttontext', 'canvas',
  'canvastext', 'field', 'fieldtext', 'graytext', 'highlight', 'highlighttext', 'linktext', 'mark', 'marktext',
  'selecteditem', 'selecteditemtext', 'visitedtext']);
/** A canonical `style` as a page that drops it reads it (D19, "The web"): each colour role as the colour the app shows
 * now, so a dark app's text lands as its light colour, and each `rem` as `px` at 16, since a `rem` there is that page's
 * root size. A canonical `style` splits at each `;`, and only a family's name holds a quote. A role the page cannot
 * resolve leaves its declaration out, so the destination's own colour shows: the wasm target's glue passes no table of
 * roles, so there an Exact role's declaration goes, and CSS's system colours resolve. */
function pageStyle(style, roles, resolve) {
  return style.split(';').map((d) => d.trim()).filter(Boolean).flatMap((decl) => {
    const colon = decl.indexOf(':'), name = decl.slice(0, colon), value = decl.slice(colon + 2);
    if (name === 'font-family') return [`${decl};`];
    let lost = false;
    const words = value.split(' ').map((word) => {
      if (/^-?(?:\d+(?:\.\d+)?|\.\d+)rem$/.test(word)) return `${Number((parseFloat(word) * 16).toFixed(3))}px`;
      const exact = word.startsWith('-exact-');
      if (!exact && !SYSTEM.has(word.toLowerCase())) return word;
      const css = exact ? (Object.hasOwn(roles, word.slice(7)) ? roles[word.slice(7)] : null) : word;
      const colour = css == null ? null : resolve(css);
      if (colour == null) lost = true;
      return colour;
    });
    return lost ? [] : [`${name}: ${words.join(' ')};`];
  }).join(' ');
}

/** The colour `node`'s page computes for a CSS colour, in its scheme and with its custom properties, or null. */
function computed(node) {
  return (css) => {
    const doc = node?.ownerDocument, at = doc?.body ?? doc?.documentElement;
    if (!at || !css) return null;
    const probe = doc.createElement('span');
    probe.style.color = css;
    if (!probe.style.color) return null;
    at.append(probe);
    const colour = doc.defaultView.getComputedStyle(probe).color;
    probe.remove();
    return colour || null;
  };
}

/** A `dragstart` as the browser began it: decided from the event and the down it began from, then given its data. */
export function start(event, base = globalThis.document?.baseURI, owns = () => true, down = null) {
  const node = decide(event, owns, down);
  give(event, node, readPayload(event, node, base));
}

/** What the drag the browser began is, read from the event and its best matching `down` ({ target, x, y, mouse }): the
 * node whose data it carries, `CANCEL`, or nothing for a drag that is not the app's. The listener decides and gives the
 * data as the event begins, before the target's own listeners can change what it reads or stop the event.
 *
 * The browser starts a drag at the nearest draggable element around the contact, at an image or a link inside it, or
 * at selected text; Firefox may start it at a link around a draggable image. Each engine gives `dragstart` the point
 * the contact went down at (Measured), so what the contact went down on is the down's target when the drag begins at
 * its point, else the element at the point, either when it is in the browser's choice. The drag is the node's when the
 * nearest draggable around that element is one the app made (`exactDraggable`) and `owns`. Another script's draggable
 * keeps its own drag, and so do a selection, a link inside the node and what keeps the contact (rule 3): a field, and
 * for a mouse's down a press, between the element and the node keeps the node's drag from starting, and leaves the
 * keeper's own drag (a link's, a field's text) to the browser. A detached source or a node that carries nothing
 * begins no drag. */
function decide(event, owns, down, inPage, input) {
  // A script's `dragstart` is no drag, and a selection's begins at its text, not an element (Firefox). A shadow root's
  // content is its host's, as the document sees it.
  const target = event.isTrusted !== false && event.target?.nodeType === 1 ? event.target : null;
  // Another script's draggable the browser began the drag at is its own, whatever is inside it, an SVG element too where
  // the engine honors its mark.
  if (!target || (target.matches('[draggable="true" i]') && !declared(target))) return;
  const draggable = (el) => (off.has(el) && declared(el)) || explicit(el);
  const image = target.localName === 'img', keepers = down?.mouse !== false ? KEEPS_A_MOUSE : DRAG_FIELDS;
  // An earlier capture listener can take the image out of the page. The path recorded as the drag began still names its
  // card.
  if (image && inPage && !inPage(target)) {
    const ancestors = dragPathFrom(input, event);
    if (ancestors.length) {
      const node = ancestors.find(draggable);
      if (!node || !declared(node) || !owns(node)) return;
      const inside = ancestors.slice(0, ancestors.indexOf(node));
      if (inside.some((el) => el.matches(keepers))) return CANCEL;
      return inside.some((el) => el.matches('a[href]')) ? undefined : CANCEL;
    }
  }
  // The down's target outlasts a pressed look that moves it from under the point.
  const point = pressedAt(down, event, target) ?? target.ownerDocument.elementFromPoint?.(event.clientX, event.clientY);
  const at = point && target.contains(point) ? point : target;
  // The nearest draggable, or a node the app has draggable that a field's down turned off, whose field keeps the drag
  let node = at;
  while (node && !draggable(node)) node = node.parentElement;
  if (!node || !declared(node) || !owns(node)) return;
  const keeper = at.closest(keepers);
  if (keeper && keeper !== node && node.contains(keeper)) {
    // A picture in a keeper drags no more than one in any press does (LLP 1115.000 D4.14).
    return !keeper.contains(target) || image ? CANCEL : undefined;
  }
  // The browser began the drag at an element inside the node: an image is the node's drag, but for one in a link
  // there; anything else, a link's, is its own.
  const link = target.closest('a[href]');
  if (target !== node && node.contains(target) && (!image || (link !== node && node.contains(link)))) return;
  const inDocument = inPage ? inPage(node) && inPage(event.composedPath?.()[0] ?? target) : node.isConnected;
  return inDocument ? node : CANCEL;
}

/** A drag that begins nothing. */
const CANCEL = Symbol('cancel');

function readPayload(event, node, base, roles) {
  return node && node !== CANCEL && !event.defaultPrevented ? carried(node, base, roles) : null;
}

/** Does what `decide` said: gives the drag the node's data, pictured as the node when the browser began it at another
 * element, as a copy, or cancels it. A drag an earlier listener cancelled is left alone. */
function give(event, decision, data) {
  if (!decision || event.defaultPrevented) return;
  if (!data) {
    event.preventDefault();
    return;
  }
  const transfer = event.dataTransfer;
  // `clearData` leaves a file item, the picture Chromium adds for a drag begun on an image.
  transfer.items.clear();
  if (data.text) transfer.setData('text/plain', data.text);
  if (data.uris.length) transfer.setData('text/uri-list', data.uris.join('\r\n'));
  if (data.html) transfer.setData('text/html', data.html);
  if (data.download) transfer.setData('DownloadURL', data.download);
  transfer.effectAllowed = 'copy';
  if (event.target !== decision) {
    const box = decision.getBoundingClientRect();
    transfer.setDragImage(decision, event.clientX - box.left, event.clientY - box.top);
  }
}

/** Whether the app made `node` draggable: both targets write its `draggable` through `writeDraggable`, which keeps the
 * value on the node. Another script's `draggable`, on its own element or on one of the app's, is not the app's. */
const declared = (node) => node.exactDraggable === 'true';

/** The nodes whose drag a field turned off, each with whether Exact wrote its `false`; the fields that keep them off
 * (`listen`); and whether a node is still the app's (`listen`'s `owns`). */
let off = new Map(), fields = new Set(), owned = () => true;

/** Writes `node`'s `draggable` as the app says, which both targets' renderers do through here, and keeps the value on
 * the node. A node the app makes draggable around a protected field stays off until the field's protection ends. */
export function writeDraggable(node, value) {
  node.exactDraggable = value;
  if (off.has(node)) return;
  if (value === 'true' && owned(node) && [...fields].some((field) => node !== field && node.contains?.(field))) {
    write(node, 'false');
    off.set(node, true);
    return;
  }
  write(node, value);
}

const write = (node, value) => (value == null ? node.removeAttribute('draggable') : node.setAttribute('draggable', value));

/** Turns off the drag of the nodes `now`, writing `false` where it reads otherwise, and gives every other node it turned
 * off its app's `draggable`: a node the app still has draggable gets it whatever another script wrote meanwhile, and one
 * the app has since turned undraggable only while it reads a `false` written here. */
function turnOff(now, waiting) {
  const next = new Map();
  for (const node of now) {
    const writes = node.getAttribute('draggable')?.toLowerCase() !== 'false';
    if (writes) node.setAttribute('draggable', 'false');
    // A `false` the wasm wait wrote (views.js) is Exact's, as one written here is.
    const wrote = off.get(node) ?? waiting?.has(node) ?? false;
    next.set(node, writes || (wrote && node.getAttribute('draggable') === 'false'));
  }
  for (const [node, wrote] of off) {
    if (!next.has(node) && (declared(node) || (wrote && node.getAttribute('draggable') === 'false'))) write(node, node.exactDraggable);
  }
  off = next;
}

/** Listens for every drag in `root`'s document from a node the app made draggable (`owns`: whether it is still the
 * app's), and for each primary press; `signal` removes the listeners. A control or a text input that a contact holds,
 * and the one the last primary down went down in until the next, turns off the drag of every draggable node around it,
 * since Firefox selects no text by a mouse in a field inside a node it may drag. `input` and `waiting` are the wasm
 * wait's (views.js): the presses it followed, and the nodes it wrote `false`. */
export function listen(root = globalThis.document, owns = () => true, { signal, input, waiting, roles = {} } = {}) {
  owned = owns;
  signal?.addEventListener('abort', () => {
    fields.clear();
    turnOff(new Set());
    owned = () => true;
  });
  const protect = ({ field, held }, waiting) => {
    fields = new Set([...held.values()].map((press) => press.field).concat(field).filter(Boolean));
    const now = new Set();
    for (const field of fields) {
      for (let at = field.parentElement; at; at = at.parentElement) if (declared(at) && owns(at)) now.add(at);
    }
    turnOff(now, waiting);
  };
  const presses = observeDragInput(root, signal, input, protect);
  if (input) protect(input, waiting);
  // Capture gives the drag its data before the target's listeners run, while the transfer is writable. A later
  // listener may still cancel it, such as a swipe's listener on the contact.
  // A form control named `getRootNode` shadows the form's method.
  const getRootNode = (root.defaultView?.Node ?? globalThis.Node)?.prototype.getRootNode;
  const inPage = (node) => node != null && (getRootNode ?? node.getRootNode).call(node, { composed: true }) === root;
  const given = new WeakMap();
  root.addEventListener('dragstart', (event) => {
    if (event.isTrusted === false) return;
    // The browser runs one drag at a time, so a new one ends the following of any whose end never came
    if (session) end(session);
    const node = decide(event, owns, downForDrag(presses, event), inPage, presses);
    const data = readPayload(event, node, root.baseURI ?? globalThis.document?.baseURI, roles);
    give(event, node, data);
    // A drop of it in this page takes its files (page-drag.js); a drag that began nothing of the app's carries none
    pageDragBegan(data && !event.defaultPrevented ? data.files : null);
    if (!data) return;
    given.set(event, { node, data });
    // Followed from here, as a listener at the node may stop the event's propagation; a node whose target binds
    // `dragstart` or `dragend` is marked so
    const source = event.composedPath?.()[0] ?? event.target;
    if (node.exactDragEvents) follow(event, node, source, (el) => inPage(el) && owns(el));
  }, { capture: true, signal });
  // Given again where the event reaches the document, over what a listener at the node wrote: the drag carries the
  // data the node declared as it began. A listener that took the node or the browser's source out of the page, into
  // another document too (a same-origin frame's, where it still reads as connected), or the node from the app,
  // meanwhile cancels the drag, which already holds the node's data. The source is read inside an open shadow root,
  // whose host the event's target is; a closed one's is its host.
  root.addEventListener('dragstart', (event) => {
    if (event.isTrusted === false) return;
    const payload = given.get(event);
    given.delete(event);
    if (!payload) return;
    const source = event.composedPath?.()[0] ?? event.target;
    if (inPage(payload.node) && inPage(source) && owns(payload.node)) give(event, payload.node, payload.data);
    else event.preventDefault();
    if (event.defaultPrevented) pageDragEnded();
  }, { signal });
  // The page's own hover and drop of the drag come after its source's `dragstart`, so the start goes first if its timer
  // has not run: the window's capture listeners run before any in the document.
  const view = root.defaultView ?? globalThis;
  for (const type of ['dragenter', 'drop']) {
    view.addEventListener(type, (event) => { if (session && event.isTrusted !== false) begun(session); }, { capture: true, signal });
  }
  root.addEventListener('dragend', (event) => {
    if (event.isTrusted !== false) pageDragEnded();
    if (session) ended(session, event);
  }, { capture: true, signal });
}

/** The drag a node of the app began (D16), `{ node, start, source, at, live, started }`: the node, the browser's
 * `dragstart`, the element the browser began it at, the point in the node's content box it began at, whether the node is
 * still the app's and in the page, and whether it has heard its `dragstart`. */
let session = null;

/** Follows the drag `node` began at `source` from `start`. The node hears `dragstart` once the event's dispatch has
 * ended uncancelled, which a zero-delay timer reads after every listener ran, or sooner, before the drag's first event
 * in the page; then its `dragend` with the browser's `dropEffect`, once that event's dispatch is over. Neither changes
 * what the drag carries. The page's own drop of the drag is delivered within its event, before the browser's
 * `dragend`: the drag carries no file item, the one kind a drop waits for (drag-in.js `receive`). */
function follow(start, node, source, live) {
  const s = session = { node, start, source, at: offset(node, start), client: [start.clientX, start.clientY], live, started: false };
  setTimeout(() => begun(s));
  // WebKit sends a source removed during the drag its `dragend` alone
  s.onEnd = (event) => ended(s, event);
  source.addEventListener('dragend', s.onEnd, true);
}

/** The node hears `dragstart` once, if the browser began the drag: no listener cancelled its start. */
function begun(s) {
  if (s.started || session !== s) return;
  if (s.start.defaultPrevented) return end(s);
  s.started = true;
  tell(s, 'dragstart', 'none', s.start);
}

function ended(s, event) {
  if (session !== s || event.isTrusted === false) return;
  begun(s);
  if (session !== s) return;
  end(s);
  // What the drag did and the keys held are read now, and told once the browser's dispatch is over
  const effect = event.dataTransfer?.dropEffect === 'copy' ? 'copy' : 'none';
  const keys = { shiftKey: event.shiftKey, ctrlKey: event.ctrlKey, altKey: event.altKey, metaKey: event.metaKey };
  setTimeout(() => tell(s, 'dragend', effect, keys));
}

function end(s) {
  if (session === s) session = null;
  s.source.removeEventListener('dragend', s.onEnd, true);
}

/** Tells the node the drag's `kind`, unless it is gone from the page or the app. */
function tell(s, kind, effect, event) {
  if (!s.live(s.node)) return;
  const detail = { x: s.at[0], y: s.at[1], cx: s.client[0], cy: s.client[1], effect, shift: event.shiftKey, ctrl: event.ctrlKey, alt: event.altKey, meta: event.metaKey };
  s.node.dispatchEvent(new CustomEvent(`exact${kind}`, { detail }));
}

/** `event`'s point from `el`'s content box, in its own CSS px with a scale undone, as a pointer's record reads it. */
function offset(el, event) {
  const r = el.getBoundingClientRect(), cs = getComputedStyle(el);
  const sx = el.offsetWidth ? r.width / el.offsetWidth : 1, sy = el.offsetHeight ? r.height / el.offsetHeight : 1;
  return [
    (event.clientX - r.left) / (sx || 1) - parseFloat(cs.borderLeftWidth) - parseFloat(cs.paddingLeft),
    (event.clientY - r.top) / (sy || 1) - parseFloat(cs.borderTopWidth) - parseFloat(cs.paddingTop),
  ];
}

// Loaded as a page script by the wasm target's glue (`loadAfterPaint`), which reads what it registers.
if (globalThis.exact) Object.assign(globalThis.exact, { listenDragOut: listen, writeDraggable });
