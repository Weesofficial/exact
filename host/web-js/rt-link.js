// The runtime's own clock, timers, commits and journal, for a chunk loaded lazily (motion's drags, a TypeScript
// stream) to use without importing rt.js: a chunk that imports the module that loads it is shared code a single-file
// bundle can't make (the paint harness's, fa737ea8ca), and dynamic-chunks.test.js guards it. rt.js fills it at load;
// ts-link.js, image-link.js and symbols-link.js add what only their own modules read. A module reads a name where it
// uses it, not as it loads: a bundler may give it a chunk that runs before the one that fills the link
// (rt-link.test.js, which says why symbols.js may).
export const rt = {};
