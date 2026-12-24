import {createHash} from 'node:crypto';
import {mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {tool} from '../../../tools/browser/paths.mjs';
import {documentFor} from '../routes-publication.mjs';
import {routeScripts} from '../support/route-scripts.mjs';

const request = readFileSync(join(import.meta.dir, 'request.contract'), 'utf8');
const read = 'source read(id: number) -> number[]:\n  url "https://rows.example/list/{id}"\n\n';
const plain = request.slice(request.indexOf('component App:'), request.indexOf('  action follow')) +
  '  view:\n    column:\n' + request.slice(request.indexOf('      button press=revise'), request.indexOf('      if top(nav)'));
// Every reader only stores its argument and no press assigns the route, so each of these
// documents is admitted to ordered early input.
const routed = request.replaceAll(' render=request', '');
// The routed document with its third field read only by `change`. That field keeps it
// outside admission, where it is the reference publisher's page.
export const changeRead = routed.replace(' input=editDelayed change=editDelayed', ' change=editDelayed');
const deferred = request.replace('  tab start "/" render=request', '  tab start "/" render=build');
const retained = routed.replace('button press=revise testId','button press=revise retainFocus=true testId');
// Each press records the value it read, so the calls show where an edit fell among them.
const ordered = routed.replace('  state limit','  state calls = ""\n  state limit')
  .replace('    presses = presses + 1','    presses = presses + 1\n    calls = calls + `p${bound};`')
  .replace('      text delayed','      text calls testId="calls"\n      text delayed');
const viewport = routed.replace('component App:', 'type Window = { width: number }\ncomponent App:')
  .replace('  state limit', '  resource viewport = exactViewport() as shape Window\n  state limit')
  .replace('      text delayed', '      text `${viewport.width >= 5}` testId="width"\n      text delayed');
const resource = routed.replace('component App:', read + 'component App:')
  .replace('  state limit', '  resource rows = read(0) as shape number[] else empty()\n  state limit')
  .replace('      text delayed', '      text `${rows.length}` testId="rows"\n      text delayed');
// The route gate keeps the launch separate. Request rendering keeps activation inline in both modes.
const gated = resource.replace('tab start "/"', 'tab start "/" render=request')
  .replace('read(0) as shape', 'read(0) when top(nav).name == "start" as shape');
export const kinds = {plain, routed, split: request, deferred, resource};

export function publications(shapes, referencePublisher) {
  const work = mkdtempSync(join(tmpdir(), 'web-adoption-'));
  const publisher = referencePublisher ?? tool(resolve(import.meta.dir, '../../..'), 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  const dirs = new Map();
  try {
    const members = readFileSync(join(import.meta.dir,'../fixtures/covered-request.contract'),'utf8');
    const group = members.replace('                if visit.name == "detail":', '                if copy == 0:');
    const feed = readFileSync(join(import.meta.dir,'../../../apps/web-fixture/feed/app.contract'),'utf8')
      .replaceAll('https://feed.example/{kind}','https://rows.example/list/{kind}');
    const unread = request.split('\n').filter(line => !line.startsWith('      input value=other') && !line.startsWith('      input value=delayed')).join('\n')
      .replace('input value=bound input=editBound','input value=bound readonly=false')
      .replace('              if visit.name == "home":', '              input value=bound input=editBound aria-label="Destination draft"\n              button press=editBound("written") testId="write":\n                text "Write"\n              if visit.name == "home":');
    const literalMode = `component App:
  action roomy:
    setMode("density", "roomy")
  view:
    column gap="space":
      button "Roomy" press=roomy testId="roomy"
`;
    // The smaller script of a page without regions takes neither two values nor a branch.
    const picks = `component App:
  state picked = "none"
  action pick(row: number, name: string):
    if row < 3:
      picked = \`\${row} \${name}\`
  view:
    column:
      for row in [1, 2, 3] key=row:
        button \`Pick \${row}\` press=pick(row, "row")
      text picked testId="picked"
`;
    const below = picks.replace('      text picked', `      input aria-label="Below"
      button "Pick below" press=pick(1, "below")
      text picked`);
    const restored = `component App:
  state rows = [1, 2, 3] persist
  action turn(first: number, last: number):
    rows = [first, 2, last]
  view:
    column:
      for row in rows key=row:
        column:
          input aria-label=\`Note \${row}\`
      button "Turn" press=turn(3, 1)
`;
    const notes = picks.replace('        button ', `        column:
          input aria-label=\`Note \${row}\`
          input type="datetime-local" value="2026-12-23T09:00" aria-label=\`Time \${row}\`
          input type="number" aria-label=\`Count \${row}\`
          input type="range" aria-label=\`Slider \${row}\`
          select value="b" aria-label=\`Choice \${row}\`:
            option "Alpha" value="a"
            option "Beta" value="b"
            option "Gamma" value="c"
          button `);
    // The scripts of a hint, a press haptic, a shortcut and a filled slider start among the
    // root's elements.
    const helped = notes.replace('      text picked', `      button "Help" interestfor="tip" aria-keyshortcuts="Control+K" press=pick(1, "help") -exact-press-haptic="selection"
      text "Tip" id="tip" role="tooltip" popover="hint"
      input type="range" aria-label="Level":
        ::slider-fill:
          background-color="#336699"
      text picked`);
    const pictures = picks
      .replace('  action pick(', '  state failed = 0\n  action fail(message: string):\n    failed = failed + 1\n  action pick(')
      .replace('        button ', '        column:\n          image "/missing.png" error=fail alt=""\n          button ')
      .replace('      text picked', '      text `${failed}` testId="failed"\n      text picked');
    const buttons = Object.fromEntries(Object.entries(kinds).map(([kind,source]) =>
      [kind+"-buttons",source.split("\n").filter(line=>!line.trimStart().startsWith("input ")).join("\n")]));
    const pressAndFocus = source => source.replace('button press=revise testId', 'button press=revise focus=reject testId');
    const listeners = {buttonListeners:pressAndFocus(buttons['routed-buttons']), mixedListeners:pressAndFocus(routed)};
    for (const [kind, source] of Object.entries(shapes ?? {...kinds, ...buttons, ...listeners, gated, literalMode, picks, below, restored, notes, helped, pictures, feed, members, group, unread, viewport, ordered, retained})) {
      const app = join(work, kind);
      mkdirSync(app);
      writeFileSync(join(app, 'app.json'), JSON.stringify({
        name: 'Early controls', app: {name: 'Early controls', id: 'dev.exact.early'},
        ...(kind === 'helped' && {web_shortcuts: {}}),
      }));
      writeFileSync(join(app, 'app.contract'), source);
      if (kind === 'literalMode') writeFileSync(join(app, 'app.forma'),
        'forma pins\n\naxes\n  density = compact | roomy\n\ntheme\n  space = 4px\n    when density=roomy: 8px\n');
      for (const mode of ['release', 'development']) {
        const dir = join(app, mode), args = ['--static-web', 'build', app, '--out', dir];
        if (mode === 'development') args.push('--dev');
        if(shapes)args.push('--json');
        const built = Bun.spawnSync([publisher, ...args]);
        if (built.exitCode) throw Error(kind + '/' + mode + ': ' + built.stdout + built.stderr);
        if(shapes){
          const result=JSON.parse(built.stdout).result,needs=result.control_needs?.['index.html'];
          // A publisher built without the admitted writer heads its result with that; only
          // the reference publisher may be one, and it must be.
          if(!!result.admitted_control_writer!==!!referencePublisher)
            throw Error((referencePublisher?'The reference publisher admits documents':'This publisher was built without the admitted control writer')+': '+publisher);
          writeFileSync(join(dir,'early-control.json'),JSON.stringify(needs?.early_input??null));
        }
        dirs.set(kind + '/' + mode, dir);
      }
    }
  } catch (error) { rmSync(work, {recursive:true}); throw error; }
  return {dirs, publisher, close: () => rmSync(work, {recursive:true})};
}

export function regionScripts(dir, mutate) {
  // Each chunk body is edited once; the import map names the digest of the body sent.
  const bodies = new Map();
  const chunk = path => bodies.get(path) ?? bodies.set(path, mutate(readFileSync(join(dir, path), 'utf8'))).get(path);
  const seal = html => html.replace(/<script type="importmap">([^<]*)<\/script>/, (_, text) => {
    const map = JSON.parse(text);
    for (const path of Object.keys(map.integrity)) {
      map.integrity[path] = 'sha256-' + createHash('sha256').update(chunk(path)).digest('base64url');
    }
    return `<script type="importmap">${JSON.stringify(map)}</script>`;
  });
  return {seal, chunk, isChunk: path => bodies.has(path)};
}

// Activation can include the request launch. Skip the inspector, retry script and import map.
export function activationScript(html, path = '/') {
  const tag = [...html.matchAll(/<script(?: data-exact-route-requests)?(?: src="(\/regions\/[^"]+)"[^>]*)?>/g)].at(-1);
  const start = tag?.index ?? -1;
  const end = html.indexOf('</script>', start);
  if (start < 0 || end < 0) throw Error('No activation script on ' + path);
  return {start, bodyStart: start + tag[0].length, end, src: tag[1]};
}

// A script with src ignores text inside its tag. Instrument the file and publish its new digest.
export function documentScripts(dir) {
  const files = routeScripts();
  function split(html, instrument, path) {
    const {start, bodyStart, end, src} = activationScript(html, path);
    const tail = end + '</script>'.length;
    const script = src
      ? files.edit(dir, html.slice(start, tail), source => instrument(source, src))
      : html.slice(start, bodyStart) + instrument(html.slice(bodyStart, end)) + '</script>';
    return {before: html.slice(0, start), script, after: html.slice(tail)};
  }
  return {split, region: path => files.region(dir, path)};
}

// Stop the document at the activation tag so the browser can use the cold controls.
export function site(dir, moment, mutate = s => s, policy = false) {
  const {seal, chunk, isChunk} = regionScripts(dir, mutate);
  const classic = documentScripts(dir);
  const edit = source => mutate(source.replaceAll('https://rows.example', server.url.origin));
  const eof = Promise.withResolvers(), requested = Promise.withResolvers(), reply = Promise.withResolvers(), returned = Promise.withResolvers();
  const image = Promise.withResolvers(), imageRequested = Promise.withResolvers();
  let scripts = 0, chunks = 0, resources = 0, delayTemplate = false;
  const server = Bun.serve({hostname:'127.0.0.1', port:0, async fetch(req) {
    const path = new URL(req.url).pathname;
    if (path === '/returned') { returned.resolve(await req.json()); return new Response(null,{status:204}); }
    if (path === '/eager.png') {
      if(scripts===2){imageRequested.resolve();await image.promise;}
      return new Response(null,{status:204,headers:{'cache-control':'no-store'}});
    }
    if (path === '/outside') return new Response('Outside', {headers:{'content-type':'text/html'}});
    if (path.startsWith('/list/')) {
      resources++;
      if (moment === 'reply') { requested.resolve(); await reply.promise; }
      return Response.json([1,2]);
    }
    if (path.startsWith('/regions/')) {
      if (!isChunk(path)) return classic.region(path);
      const source = chunk(path);
      chunks++;
      // The continuation can declare its route manifest before its export.
      if (delayTemplate || (moment === 'chunk' && source.includes('export default function({r,regionState,'))) {
        requested.resolve(); await reply.promise;
      }
      return new Response(source, {headers:{'content-type':'text/javascript'}});
    }
    if (!['/', '/home', '/away', '/detail'].includes(path)) return new Response(null, {status:404});
    const file = path === '/' ? 'index.html' :
      documentFor(await Bun.file(join(dir,'routes.json')).json(), path).document;
    const html = seal(edit(await Bun.file(join(dir,file)).text()));
    scripts++;
    const stream = scripts === 2 && (moment === 'back-stream' || moment === 'back-image');
    const signal = stream ? '\n;window.scriptArrived=true;window.onScriptArrival?.();' : '';
    const {before, script, after} = classic.split(html, (source, src) => (src ? edit(source) : source) + signal, path);
    // The pending image must delay load without adding a row to the app's root.
    const prefix = moment === 'back-image' ? before.replace('</head>',
      '<script>document.head.appendChild(new Image()).src="/eager.png";document.currentScript.remove()</script></head>') : before;
    const headers = {'content-type':'text/html'};
    if (moment?.startsWith('back')) headers['cache-control'] = 'no-store';
    if (policy) headers['content-security-policy'] = "script-src-attr 'none'";
    if (!(moment === 'script' && scripts === 1 || moment?.startsWith('back') && scripts === 2)) return new Response(prefix + script + after, {headers});
    if(moment==='back-loaded'){
      // Keep the saved script out of reach of the retry script until native restoration.
      requested.resolve();
      return new Response(before + '<template id="activation">' + script + '</template>' + after, {headers});
    }
    return new Response(new ReadableStream({async start(body) {
      const bytes = new TextEncoder();
      body.enqueue(bytes.encode(prefix));
      requested.resolve();
      await reply.promise;
      if (stream) {
        body.enqueue(bytes.encode(script));
        await eof.promise;
        body.enqueue(bytes.encode(after));
      } else body.enqueue(bytes.encode(script + after));
      body.close();
    }}), {headers});
  }});
  return {imageRequested:imageRequested.promise, releaseImage:image.resolve, url: server.url.href, requested:requested.promise, returned:returned.promise, release:reply.resolve, finish:eof.resolve, holdTemplate() { delayTemplate = true; },
    counts: () => ({scripts, chunks, resources}), close() { image.resolve(); eof.resolve(); reply.resolve(); server.stop(true); }};
}

export function activateLoaded(page) {
  return page.evaluate(()=>new Promise((done,fail)=>{
    const placeholder=document.getElementById('activation');
    const script=placeholder.content.firstElementChild;
    script.onload=done;script.onerror=fail;
    // In the original stream the parser reaches this map only after adoption counts the rows.
    const map=placeholder.nextElementSibling;
    if(map?.matches('script[type="importmap"]'))document.head.append(map);
    placeholder.replaceWith(script);
    if (!script.src) done();
  }));
}
