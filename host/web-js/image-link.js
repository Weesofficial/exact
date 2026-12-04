// What image-pass.js reads from the runtime besides rt-link.js's own objects, put on the link by an app whose plan
// links an image module (symbols.rs `Use::link`). image-pass.js reads the link and not rt.js because it loads in
// symbols.js's chunk where symbols.js is one (image-source.js; LLP 1047.002 §3).
import { isInputClick } from './navigation.js';
import { After, Hooks, onEnd } from './rt.js';
import { rt } from './rt-link.js';
Object.assign(rt, { After, Hooks, onEnd, isInputClick });
