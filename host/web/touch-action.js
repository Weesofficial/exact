// Intersect the contact path once: the browser fixes touch-action at pointerdown.
// Either scroll axis ends the walk; this also preserves Safari's horizontal-only
// boundary, where Chromium can still reserve vertical pan above it.
export function reorderPansY(target) {
  let allowed = 3, rootStyle;
  for (let node = target; node; node = node.parentElement) {
    const root = node.ownerDocument.documentElement;
    const cs = node === root && rootStyle ? rootStyle : getComputedStyle(node);
    const applicable = !/^(none|contents|table-row|table-row-group|table-header-group|table-footer-group|table-column|table-column-group)$/.test(cs.display)
      && (cs.display !== 'inline' || /^(img|video|audio|canvas|iframe|embed|object|input|select|textarea|svg)$/.test(node.localName));
    if (applicable) {
      const action = cs.touchAction;
      allowed &= /(?:auto|manipulation|pan-y)/.test(action) ? 3 : (action.includes('pan-up') ? 1 : 0) | (action.includes('pan-down') ? 2 : 0);
    }
    // Overflow establishes the boundary even when touch-action is inapplicable.
    if ([cs.overflowX, cs.overflowY].some(value => value === 'auto' || value === 'scroll')) {
      if (node === node.ownerDocument.body) {
        rootStyle = getComputedStyle(root);
        if (rootStyle.overflowX === 'visible' && rootStyle.overflowY === 'visible') continue;
      }
      break;
    }
  }
  return allowed !== 0;
}
