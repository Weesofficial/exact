// @ref LLP 1127 D17 — a split's column bars are level on the web. Each column's bar is its top route's own header,
// and the list's and the shown detail's are each as tall as the taller of the two, so their lower edges meet across
// the split, as UIKit's columns' bars are one height. Each is measured at its own height, and both take the taller as
// their least (`--exact-split-bar`, which neutral.css applies), again whenever either changes size of its own (a title
// that wraps, a larger text size). A height written on the header itself is the author's and wins.

/** The level pair of each split, by its list route: `{ list, detail, listBar, detailBar }`. */
const pairs = new Map();
const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(() => { for (const pair of pairs.values()) level(pair); }) : null;

/** Levels the bars of the split whose columns are `list` and `detail` (routes), found by `headerOf`; with either
 * missing or barless, the split's bars keep their own heights. */
export function levelBars(list, detail, headerOf) {
  if (!list) return;
  const was = pairs.get(list), listBar = detail ? headerOf(list) : null, detailBar = listBar ? headerOf(detail) : null;
  const same = was && was.detail === detail && was.listBar === listBar && was.detailBar === detailBar;
  // A pair already level stays so: its bars' own changes of size are the observer's to answer
  if (same) return;
  if (was) release(was);
  if (!listBar || !detailBar) {
    pairs.delete(list);
    return;
  }
  const pair = { list, detail, listBar, detailBar };
  pairs.set(list, pair);
  observer?.observe(listBar);
  observer?.observe(detailBar);
  level(pair);
}

/** Both bars at the taller one's height: each is read at its own height first, with no least height applied. */
function level({ list, detail, listBar, detailBar }) {
  if (!list.isConnected || !detail.isConnected) return;
  for (const bar of [listBar, detailBar]) bar.removeAttribute('data-exact-split-bar');
  const tallest = Math.max(listBar.getBoundingClientRect().height, detailBar.getBoundingClientRect().height);
  for (const [route, bar] of [[list, listBar], [detail, detailBar]]) {
    // `min-height` sizes the content box of a bar in `content-box`: its padding and border are taken off the height
    const style = getComputedStyle(bar), height = bar.getBoundingClientRect().height;
    const outside = style.boxSizing === 'border-box' ? 0 : height - parseFloat(style.height);
    route.style.setProperty('--exact-split-bar', `${tallest - outside}px`);
    bar.setAttribute('data-exact-split-bar', '');
  }
}

function release({ list, detail, listBar, detailBar }) {
  for (const bar of [listBar, detailBar]) {
    observer?.unobserve(bar);
    bar.removeAttribute('data-exact-split-bar');
  }
  for (const route of [list, detail]) route.style.removeProperty('--exact-split-bar');
}
