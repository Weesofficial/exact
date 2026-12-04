import {test} from 'bun:test';
import assert from 'node:assert/strict';
import {readFileSync, writeFileSync, mkdirSync, unlinkSync, mkdtempSync, openSync, ftruncateSync, closeSync, rmSync, existsSync, renameSync, statSync, utimesSync, symlinkSync, chmodSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join, resolve} from 'node:path';
import {open} from '../../../scripts/agent.mjs';
import {bakeOutput, pendingBuildInputs} from '../../../scripts/app.mjs';
import {directoryInputNames} from '../../../scripts/cargo-dep-info.mjs';
import {createHash} from 'node:crypto';
import {runInNewContext} from 'node:vm';
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {watchStaticTrees} from '../serve.mjs';
import {acceptModuleReply} from '../dev-phase.mjs';
import {readDevBuilds, cacheBuildInputs, watchDirectoryInputs, watchModuleSources} from '../dev-watch.mjs';
import {nativeResourceInventory} from '../../apple/assets.mjs';
import {cdpBrowser, chromium} from '../../../scripts/agent-launch.mjs';
import {need} from '../../../scripts/coverage.mjs';
import { fileURLToPath } from 'node:url';
import { bundleHostModule } from '../../web-js/glue.mjs';
import { scriptParts, unreached } from './script-parts.mjs';
const {unavailable}=chromium();
// A test that edits an app's files and writes them back also puts their
// times back, so a later test's build-freshness check is not tripped.
const keepTimes = paths => { const kept = paths.map(p => [p, statSync(p)]); return () => { for (const [p, st] of kept) utimesSync(p, st.atime, st.mtime); }; };
const root = resolve(import.meta.dir, '../../..');
// The dev loop starts when imported, so the tests below run parts of its text. A part's names are the ones its test
// binds, and after those the script's imports listed here, which only read; a part that reads any other name is
// refused, by name (script-parts.mjs).
const dev = await scriptParts(new URL('../dev.mjs', import.meta.url), ['basename', 'childTreeOptions', 'compilerPaths', 'createHash',
  'directoryInputNames', 'existsSync', 'gpuModules', 'lstatSync', 'nativeWatchPaths', 'pendingBuildInputs', 'readFileSync', 'readdirSync', 'resolve',
  'slashRelative', 'within']);
const devWatch = await scriptParts(new URL('../dev-watch.mjs', import.meta.url), ['lstatSync', 'readdirSync', 'resolve']);
// The Rust producer as the loop declares it, for the compiler's watches, which name it only for a portable Rust app.
const idleRust = () => ({ rustDirty: false, rustSaved: 0, rustSourceWatch: null, ...unreached('rustWatchIgnores', 'produceRust') });

test('large module warning replies keep the producer alive and discard superseded diagnostics', () => {
  let receive, retries = 0, killed = 0;
  const said = [], published = [];
  const child = { stdout: { on(event, callback) { assert.equal(event, 'data'); receive = callback; } } };
  const request = id => ({ id, saved: Date.now(), started: Date.now(), stage: `stage-${id}`, output: `generation-${id}`, design: '', contract: '' });
  const context = {
    child, dev: child, buffered: '', active: request(1), moduleRun: 2, scrubAsks: new Map(),
    console: { error: line => said.push(line), log() {} },
    killCompiler: () => { killed++; }, process: { exit: code => { throw new Error(`dev loop exited ${code}`); } },
    acceptModuleReply: (line, active, run) => acceptModuleReply(line, active, run, warning => said.push(warning)),
    early: null, contractReady() {}, readFileSync: path => Buffer.from(path),
    MODULE_FILES: { native: 'app.hbc', web: 'app.js' }, captureAssets: () => new Map(),
    currentModule: null, assetCards: () => [], isEntryFile: () => false,
    moduleDesign: null, moduleScrubbed: null, moduleReleased: false,
    designBytes: () => '', designSource: null, designSnapshot: null, forma: null,
    app: { id: 'test.warnings' }, moduleCards() {}, seq: 0, captureGeneration() {}, pending: new Map(), sayReady() {},
    announcement: () => ({ seq: context.seq }), push: message => published.push(message),
    watchPackages() {}, rmSync() {}, moduleStage: null, produce: () => { retries++; },
    // The design's batches and scrubs, which a module with no design never reaches.
    current: null, clients: new Set(), releaseMark: null, ...unreached('designBatch', 'scrubBatch', 'keepMap', 'announcePlan', 'scrubShown', 'pushDesign'),
  };
  dev.runIn(dev.between("  child.stdout.on('data', chunk => {", "\n  child.on('error'", { after: 'function startModuleCompiler()' }), context);
  const warnings = Array.from({ length: 3000 }, (_, i) => `app.ts:${i + 1}:1 warning: ${'detail '.repeat(60)}`);
  const reply = id => JSON.stringify({ id, ok: true, receipt: {}, design: {}, warnings }) + '\n';
  const stale = reply(1);
  assert.ok(Buffer.byteLength(stale) > 1024 * 1024);
  for (let offset = 0; offset < stale.length; offset += 65536) receive(Buffer.from(stale.slice(offset, offset + 65536)));
  assert.deepEqual(said, []);
  assert.deepEqual(published, []);
  assert.equal(retries, 1, 'a superseded reply requests the latest candidate');
  context.active = request(2);
  receive(Buffer.from(reply(2)));
  assert.deepEqual(said, warnings);
  assert.deepEqual(published, [{ seq: 1 }]);
  context.active = request(3); context.moduleRun = 3;
  receive(Buffer.from(JSON.stringify({ id: 3, ok: true, receipt: {}, design: {}, warnings: [] }) + '\n'));
  assert.deepEqual(said, warnings, 'a clean edit adds no diagnostics');
  assert.deepEqual(published, [{ seq: 1 }, { seq: 2 }]);
  assert.equal(context.buffered, '');
  assert.equal(context.active, null);
  assert.equal(killed, 0);
});

test('the JS dev loop carries state by built logic revision and refreshes host facts', async () => {
  // RealWorld has routes and text fields but no GPU surface. Keep this proof
  // independent of an optional renderer: a failure then identifies the dev
  // server, page reload, or CDP navigation instead of a wedged GPU adapter.
  const appDir=resolve(fileURLToPath(new URL('../../../apps/realworld',import.meta.url))),contract=resolve(appDir,'app.contract'),logic=resolve(appDir,'app.ts'),helper=resolve(appDir,'dev-reload-helper.ts');
  const original=readFileSync(contract,'utf8'),originalLogic=readFileSync(logic,'utf8');
  const restoreTimes=keepTimes([contract,logic]);
  // The build's lock and kept generations go beside its dist (serve.mjs `replaceBuild`): each dist here sits in a directory of its own.
  const privateDist=join(mkdtempSync(join(tmpdir(),'exact-dev-carry-')),'dist');
  const withProbe=text=>text
    .replace('component RealWorld\n','shape DevReloadAnswer\n  value: string\nshape DevReloadRow\n  id: string\nshape DevReloadPage\n  visibilityState: string\n  onLine: bool\n  canShare: bool\n\ncomponent RealWorld\n  state reloadProbe = "fresh"\n  state rowProbe = "row fresh"\n')
    .replace('  resource follows = followings() as shape Follow[]\n','  resource follows = followings() as shape Follow[]\n  resource devReloadAnswer = devReloadAnswer() as shape DevReloadAnswer\n  resource devReloadRows = devReloadRows() as shape DevReloadRow[]\n  resource devReloadPage = exactPage() as shape DevReloadPage\n')
    .replace('  action go(url: string)\n','  action setReloadProbe(value)\n    reloadProbe = value\n  action setRowProbe(value)\n    rowProbe = value\n  action go(url: string)\n')
    .replace('      head title="Conduit" description="A place to share your knowledge."\n','      head title="Conduit" description="A place to share your knowledge."\n      input value=reloadProbe input=setReloadProbe testId="reload-probe" aria-label="Reload probe"\n      text devReloadAnswer.value testId="reload-answer"\n      text `${devReloadPage.onLine}` testId="reload-page-online"\n      list virtualized=true height=80 width="100%" overflow-y="scroll" testId="reload-list"\n        for row in devReloadRows key=row.id\n          column width="100%"\n            input value=rowProbe input=setRowProbe testId=`row-probe-${row.id}` aria-label="Row reload probe"\n');
  const withNumberProbe=text=>text
    .replace('component RealWorld\n','component RealWorld\n  state reloadProbe = 7\n')
    .replace('      head title="Conduit" description="A place to share your knowledge."\n','      head title="Conduit" description="A place to share your knowledge."\n      text `${reloadProbe}` testId="reload-probe"\n');
  const withLogic=text=>text
    .replace(/^import type .* from '\.\/app\.contract\.d\.ts';\n/m,line=>`${line}import { devReloadValue } from './dev-reload-helper';\n`)
    .replace('const sources: Sources = {\n',"const sources: Sources = {\n  devReloadAnswer: () => ({ value: devReloadValue() }),\n  devReloadRows: () => [{ id: 'one' }],\n");
  const edited=text=>text.replace('          text "conduit"\n','          text "conduit carried"\n');
  const listener=createServer();await new Promise((ok,fail)=>{listener.once('error',fail);listener.listen(0,'127.0.0.1',ok)});const port=listener.address().port;await new Promise(ok=>listener.close(ok));
  let dev,drive,lines='',ready;
  const brief=value=>JSON.stringify(value,(key,item)=>typeof item==='string'&&item.length>200?`${item.slice(0,200)}… (${item.length} chars)`:item);
  const waitFor=async (read,accept,ms=30000)=>{const end=Date.now()+ms;let last;while(Date.now()<end){try{last=await read();if(accept(last))return last}catch{}await new Promise(r=>setTimeout(r,20))}throw new Error(`dev reload did not become observable: ${brief(last)}\n${lines.slice(-3000)}`)};
  try {
    // A fresh value per answer tells a carried answer from a refetched one; data sources have no Date.now() (web-js/ts-fetch.js).
    writeFileSync(helper,"export const devReloadValue = () => 'before:' + crypto.getRandomValues(new Uint32Array(2)).join('.');\n");
    writeFileSync(logic,withLogic(originalLogic));
    writeFileSync(contract,withProbe(original));
    dev=spawn(process.execPath,[resolve(fileURLToPath(new URL('../../web/dev.mjs',import.meta.url))),'--app','realworld','--port',String(port)],{cwd:resolve(fileURLToPath(new URL('../../..',import.meta.url))),env:{...process.env,EXACT_WEB_DIST:privateDist},stdio:['ignore','pipe','pipe']});
    ready=new Promise((ok,fail)=>{const take=d=>{lines+=d;for(const line of lines.split('\n'))if(line==='plan ready')return ok()};dev.stdout.on('data',take);dev.stderr.on('data',take);dev.once('error',fail);dev.once('exit',code=>fail(new Error(`dev loop exited ${code}: ${lines.slice(-2000)}`)))});
    await Promise.race([ready,new Promise((_,fail)=>setTimeout(()=>fail(new Error(`dev loop did not start: ${lines.slice(-2000)}`)),120000))]);
    drive=await open({host:'web',app:'realworld',url:`http://127.0.0.1:${port}/`});
    await drive.tap('nav-login');
    await drive.tap('nav-register');
    assert.ok((await drive.tree()).nodes.some(n=>n.props?.testId==='page-register'),'the route changed before the reload');
    const stack=(await drive.state()).navigation.stack;
    assert.equal(stack.length,2,'both login and register are mounted; /register alone mounts only register');
    await drive.carrier.evaluate(`(()=>{const el=document.querySelector('[data-testid="reload-probe"]');el.value='x'.repeat(6*1024*1024);el.dispatchEvent(new Event('input',{bubbles:true}));return el.value.length})()`);
    assert.equal(await drive.carrier.evaluate(`document.querySelector('[data-testid="reload-probe"]').value.length`),6*1024*1024);
    await drive.clock('settle');
    await waitFor(()=>drive.tree(),tree=>tree.nodes.some(n=>n.props?.testId==='row-probe-one'));
    await drive.type('row-probe-one','focused row');
    await drive.prefer({online:'false'});
    await drive.clock('+123');
    const before=await drive.state();
    assert.equal(before.resources.devReloadPage.onLine,false);
    assert.match(before.resources.devReloadAnswer.value,/^before:/);
    writeFileSync(contract,edited(withProbe(original)));
    await waitFor(()=>Promise.resolve(lines),text=>text.includes('edit → plan ready'));
    let carried;try{carried=await waitFor(()=>drive.tree(),t=>t.nodes.some(n=>n.props?.text==='conduit carried'))}catch(error){error.message+=`\npage: ${JSON.stringify(drive.carrier.hostLines)}`;throw error}
    const state=await drive.state(),probe=carried.nodes.find(n=>n.props?.testId==='row-probe-one');
    assert.equal(await drive.carrier.evaluate(`document.querySelector('[data-testid="reload-probe"]').value.length`),6*1024*1024,'a checkpoint larger than sessionStorage survives');
    assert.equal(state.slots.rowProbe,'focused row');
    assert.equal(state.clock,123);
    assert.ok(carried.nodes.some(n=>n.props?.testId==='page-register'),'the route stack survives the reload');
    assert.deepEqual(state.navigation.stack,stack,'the complete route stack survives');
    assert.equal(state.focus.logical,probe.id);
    assert.deepEqual(state.resources.devReloadAnswer,before.resources.devReloadAnswer,'an ordinary settled answer is carried when emitted logic is identical');
    assert.equal(state.resources.devReloadPage.onLine,true,'exactPage is read from the new document instead of the checkpoint');
    writeFileSync(helper,"export const devReloadValue = () => 'after:' + crypto.getRandomValues(new Uint32Array(2)).join('.');\n");
    const changedLogic=await waitFor(()=>drive.state(),s=>s.resources.devReloadAnswer?.value?.startsWith('after:'));
    assert.match(changedLogic.resources.devReloadAnswer.value,/^after:/,'an imported-helper edit changes the emitted logic digest and drops stale answers');
    // The number probe declares no devReload* sources, so the logic goes back too: its build type-checks app.ts against the contract.
    writeFileSync(contract,edited(withNumberProbe(original)));
    writeFileSync(logic,originalLogic);
    await waitFor(()=>drive.state(),s=>s.slots.reloadProbe===7);
    writeFileSync(contract,edited(original));
    await waitFor(()=>drive.state(),s=>!('reloadProbe' in s.slots));
    writeFileSync(contract,edited(withProbe(original)));
    writeFileSync(logic,withLogic(originalLogic));
    const fresh=await waitFor(()=>drive.state(),s=>s.slots.reloadProbe==='fresh');
    assert.equal(fresh.slots.reloadProbe,'fresh','a slot absent from the intervening plan is not resurrected');
  } finally {
    writeFileSync(contract,original);
    writeFileSync(logic,originalLogic);
    restoreTimes();
    if(existsSync(helper))unlinkSync(helper);
    await drive?.close();
    if(dev?.exitCode===null){dev.kill('SIGTERM');await new Promise(ok=>{const t=setTimeout(ok,2000);dev.once('exit',()=>{clearTimeout(t);ok()})})}
    rmSync(dirname(privateDist),{recursive:true,force:true});
  }
},180_000);
test('the Caltrain JS dev loop keeps its station search across an app edit', async () => {
  const contract=resolve(fileURLToPath(new URL('../../../apps/caltrain/app.contract',import.meta.url))),original=readFileSync(contract,'utf8');
  const restoreTimes=keepTimes([contract]);
  const privateDist=join(mkdtempSync(join(tmpdir(),'exact-dev-carry-')),'dist');
  // The brand's text, wherever the layout puts it; an edit that no longer applies fails here, not as a reload that never shows.
  const edited=original.replace(/(\n\s*text )"Caltrain"( [^\n]*testId="brand")/,'$1"Caltrain reloaded"$2');
  assert.notEqual(edited, original, 'the brand edit no longer applies to apps/caltrain/app.contract');
  const listener=createServer();await new Promise((ok,fail)=>{listener.once('error',fail);listener.listen(0,'127.0.0.1',ok)});const port=listener.address().port;await new Promise(ok=>listener.close(ok));
  let dev,drive,lines='';
  const waitFor=async (read,accept,ms=30000)=>{const end=Date.now()+ms;let last;while(Date.now()<end){try{last=await read();if(accept(last))return last}catch{}await new Promise(r=>setTimeout(r,20))}throw new Error(`Caltrain reload did not become observable: ${JSON.stringify(last)}\n${lines.slice(-3000)}`)};
  try {
    dev=spawn(process.execPath,[resolve(fileURLToPath(new URL('../../web/dev.mjs',import.meta.url))),'--app','caltrain','--port',String(port)],{cwd:resolve(fileURLToPath(new URL('../../..',import.meta.url))),env:{...process.env,EXACT_WEB_DIST:privateDist},stdio:['ignore','pipe','pipe']});
    const ready=new Promise((ok,fail)=>{const take=d=>{lines+=d;for(const line of lines.split('\n'))if(line==='plan ready')return ok()};dev.stdout.on('data',take);dev.stderr.on('data',take);dev.once('error',fail);dev.once('exit',code=>fail(new Error(`dev loop exited ${code}: ${lines.slice(-2000)}`)))});
    await Promise.race([ready,new Promise((_,fail)=>setTimeout(()=>fail(new Error(`dev loop did not start: ${lines.slice(-2000)}`)),120000))]);
    drive=await open({host:'web',app:'caltrain',url:`http://127.0.0.1:${port}/`});
    await drive.tap('change-station');
    await drive.type('station-search','Palo');
    const before=await drive.state();
    assert.equal(before.navigation.url,'/stations');
    assert.equal(before.slots.query,'Palo');
    writeFileSync(contract,edited);
    const tree=await waitFor(()=>drive.tree(),t=>t.nodes.some(n=>n.props?.testId==='brand'&&n.props?.text==='Caltrain reloaded'));
    const state=await drive.state(),search=tree.nodes.find(n=>n.props?.testId==='station-search');
    assert.equal(state.navigation.url,'/stations');
    assert.equal(state.slots.query,'Palo');
    assert.equal(state.focus.logical,search.id);
  } finally {
    writeFileSync(contract,original);
    restoreTimes();
    await drive?.close();
    if(dev?.exitCode===null){dev.kill('SIGTERM');await new Promise(ok=>{const t=setTimeout(ok,2000);dev.once('exit',()=>{clearTimeout(t);ok()})})}
    rmSync(dirname(privateDist),{recursive:true,force:true});
  }
},180_000);
need('chrome', unavailable)('a page whose first build failed reloads into the fixed build', async () => {
  // The first build's error page has no runtime (`globalThis.exact` never
  // exists), so its reload must not wait for one. Driven over a raw DevTools
  // pipe: agent.mjs's open() waits for a runtime this page never has.
  const contract=resolve(fileURLToPath(new URL('../../../apps/realworld/app.contract',import.meta.url))),original=readFileSync(contract,'utf8');
  const restoreTimes=keepTimes([contract]);
  const listener=createServer();await new Promise((ok,fail)=>{listener.once('error',fail);listener.listen(0,'127.0.0.1',ok)});const port=listener.address().port;await new Promise(ok=>listener.close(ok));
  const dist=join(mkdtempSync(join(tmpdir(),'exact-dev-error-dist-')),'dist');
  let dev,suite,lines='';
  const waitFor=async (read,accept,ms=60000)=>{const end=Date.now()+ms;let last;while(Date.now()<end){try{last=await read();if(accept(last))return last}catch{}await new Promise(r=>setTimeout(r,50))}throw new Error(`not observed: ${JSON.stringify(last)}\n${lines.slice(-3000)}`)};
  try {
    writeFileSync(contract,original+'\nthis is not Contract (\n');
    dev=spawn(process.execPath,[resolve(fileURLToPath(new URL('../../web/dev.mjs',import.meta.url))),'--app','realworld','--port',String(port)],{cwd:resolve(fileURLToPath(new URL('../../..',import.meta.url))),env:{...process.env,EXACT_WEB_DIST:dist},stdio:['ignore','pipe','pipe']});
    dev.stdout.on('data',d=>{lines+=d});dev.stderr.on('data',d=>{lines+=d});
    const url=`http://127.0.0.1:${port}/`;
    await waitFor(()=>fetch(url).then(r=>r.status),status=>status===200,180000);
    suite=await cdpBrowser();
    const {cdp}=suite,{sessionId}=await suite.page();
    const evaluate=expression=>cdp.send('Runtime.evaluate',{expression,returnByValue:true},sessionId).then(r=>r.result.value);
    await cdp.send('Page.navigate',{url},sessionId);
    await waitFor(()=>evaluate("document.readyState"),s=>s==='complete',20000);
    assert.equal(await evaluate("typeof globalThis.exact"),'undefined','the first build failed, so the page has no runtime');
    writeFileSync(contract,original);
    await waitFor(()=>evaluate("typeof globalThis.exact==='object'&&!!document.getElementById('exact-root')"),up=>up===true,180000);
  } finally {
    writeFileSync(contract,original);
    restoreTimes();
    await suite?.close();
    if(dev?.exitCode===null){dev.kill('SIGTERM');await new Promise(ok=>{const t=setTimeout(ok,2000);dev.once('exit',()=>{clearTimeout(t);ok()})})}
    rmSync(dirname(dist),{recursive:true,force:true});
  }
},420_000);
test('static watcher follows immediate creation, in-place edits, and directory replacement', async () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-static-edits-'));
  const assets=join(dir,'assets'),outside=join(dir,'outside'),changes=[];
  let notify=()=>{};
  const watcher=watchStaticTrees(dir,[[assets,'assets']],change=>{changes.push(change);notify();});
  // Wait on the watcher's own reports, not a wall clock: the test's timeout is the hang bound.
  const until=async predicate=>{while(!predicate())await new Promise(r=>{notify=r;});};
  const tree=()=>changes.some(c=>c.tree&&c.root===assets&&c.name==='assets');
  const leaf=name=>changes.some(c=>!c.tree&&c.relative===name&&c.name===`assets/${name}`);
  try {
    mkdirSync(join(assets,'nested'),{recursive:true});
    const file=join(assets,'nested/live.txt');writeFileSync(file,'first');
    await until(tree);changes.length=0;
    const before=statSync(file);
    writeFileSync(file,'other');utimesSync(file,before.atime,before.mtime);
    await until(()=>leaf('nested/live.txt'));changes.length=0;
    writeFileSync(join(dir,'replacement'),'third');renameSync(join(dir,'replacement'),file);
    await until(tree);changes.length=0;
    mkdirSync(join(assets,'new'));writeFileSync(join(assets,'new/leaf.txt'),'new');
    await until(tree);changes.length=0;
    writeFileSync(join(assets,'new/leaf.txt'),'changed');
    await until(()=>leaf('new/leaf.txt'));changes.length=0;
    mkdirSync(outside);writeFileSync(join(outside,'secret.txt'),'outside');
    symlinkSync(outside,join(assets,'link'));await until(tree);changes.length=0;
    writeFileSync(join(outside,'secret.txt'),'changed outside');
    await new Promise(r=>setTimeout(r,250));
    assert.deepEqual(changes,[],'no watcher traverses the linked directory');
    rmSync(assets,{recursive:true});await until(tree);changes.length=0;
    mkdirSync(assets);writeFileSync(join(assets,'again.txt'),'again');
    await until(tree);changes.length=0;
    writeFileSync(join(assets,'again.txt'),'changed again');
    await until(()=>leaf('again.txt'));
    watcher.close();changes.length=0;
    writeFileSync(join(assets,'again.txt'),'after');
    await new Promise(r=>setTimeout(r,250));assert.deepEqual(changes,[]);
  } finally {watcher.close();rmSync(dir,{recursive:true,force:true});}
},30_000); // a hang bound; every wait above is on the watcher's reports
test('dev edits clear only their own errors while unrelated failures stay visible', async () => {
  let stream, overlay, envelope, plan, seq=0, swapErrors=[], reloaded=()=>{};
  const hash=bytes=>createHash('sha256').update(bytes).digest('hex');
  const context={TextEncoder,TextDecoder,URL,URLSearchParams,AbortController,setTimeout,clearTimeout,performance,
    console:{error(){}},location:{origin:'http://localhost',href:'http://localhost/',search:''},
    EventSource:class {constructor(){stream=this;}},
    // The app's root never says its first plan committed (`data-boot-ms`), so the client's render report waits (dev.js `watchBuild`).
    document:{body:{appendChild(el){overlay=el;return el;}},createElement(){return {remove(){overlay=null;}};},querySelector(){return null;},getElementById:id=>id==='exact-root'?{dataset:{}}:null},
    MutationObserver:class {observe(){} disconnect(){}},
    navigator:{sendBeacon(){}},requestAnimationFrame:callback=>callback(),crypto,addEventListener(){}, // inspect mode's capture gate (LLP 1122 T2b)
    matchMedia:()=>({matches:false,addEventListener(){}}), // the build channel's facts (LLP 1122 D4)
    localStorage:{getItem:()=>'1',setItem(){}}, // the "Open in native" link was put away; the overlay is all this page shows
    fetch:async url=>new Response(url.endsWith('app.plan')?plan:JSON.stringify(envelope)),
    exact:{ready:Promise.resolve(),compat:{inputs:{app:'fixture'}},reloadGeneration:async()=>{reloaded();return true;},
      gpu:{swap:async()=>({ms:0,errors:swapErrors})}},
  };
  // The dev client as the loop serves it at /dev.js: one script, its imports bundled in.
  runInNewContext(await bundleHostModule(root,'dev.js'),context);
  const send=message=>stream.onmessage({data:JSON.stringify(message)});
  const settled=async()=>{for(let i=0;i<10;i++)await new Promise(setImmediate);};
  const text=()=>overlay?.textContent??'';
  const edited=async()=>{
    plan=Uint8Array.of(++seq);
    const card={bytes:plan.length,sha256:hash(plan)};
    const dev={epoch:'a'.repeat(32),seq,generation:hash(JSON.stringify({assets:[],plan:card}))};
    envelope={exact:1,app:{id:'fixture'},dev,plan:{...card,url:'/app.plan'}};
    // The page fetches and hashes the generation before the host takes it, and crypto.subtle's digests
    // resolve on no fixed turn: wait for the host's reload, then the turns in which the page commits it.
    const reload=new Promise(resolve=>{reloaded=resolve;});
    send({...dev,envelope:'/exact.json'});await reload;await settled();
  };
  send({error:'Rust: unknown speed',source:'gpu'});
  await edited();
  assert.match(text(),/Rust: unknown speed/,'a valid plan does not fix Rust');
  send({error:'Contract: unknown argument'});
  assert.match(text(),/Rust: unknown speed/);
  assert.match(text(),/Contract: unknown argument/);
  send({gpu:1});await settled();
  assert.match(text(),/Contract: unknown argument/,'a valid GPU module does not fix Contract');
  assert.doesNotMatch(text(),/Rust: unknown speed/);
  await edited();assert.equal(text(),'');
  send({error:'first error',source:'gpu'});send({error:'corrected error',source:'gpu'});
  assert.doesNotMatch(text(),/first error/);assert.match(text(),/corrected error/);
  overlay.onclick();assert.equal(text(),'');
  context.exact.devError('runtime refusal');
  swapErrors=['carry refusal'];send({gpu:2});await settled();
  assert.match(text(),/runtime refusal/);assert.match(text(),/carry refusal/);
  swapErrors=[];send({gpu:3});await settled();
  assert.match(text(),/runtime refusal/);assert.doesNotMatch(text(),/carry refusal/);
  await edited();assert.equal(text(),'');
});
test('the wasm page sends its build-channel reports one at a time, in order, and none across a reconnect', async () => {
  // The server binds a refusal to the status after it (LLP 1122 D4): a slow
  // refusal still reaches it first. Each post is "delivered" when its delay
  // ends; a register answers when the test lets it.
  let stream, delivered=[], held=new Map();
  const slow={'pin.contrast':150};
  const context={TextEncoder,TextDecoder,URL,URLSearchParams,AbortController,AbortSignal,Response,setTimeout,clearTimeout,performance,crypto,Event,
    console:{error(){}},location:{origin:'http://localhost',href:'http://localhost/?agent=1',search:'?agent=1'},
    EventSource:class {constructor(){stream=this;}},
    addEventListener(){},dispatchEvent(){},sessionStorage:{getItem:()=>null,setItem(){},removeItem(){}},
    document:{body:{appendChild:el=>el},head:{appendChild:el=>el},createElement:()=>({remove(){}}),getElementById:()=>null,querySelector:()=>null,
      documentElement:{style:{fontSize:'',getPropertyValue:()=>'',setProperty(){},removeProperty(){}}}},
    getComputedStyle:()=>({colorScheme:'light dark',fontSize:'16px'}),
    navigator:{sendBeacon(){}},requestAnimationFrame:callback=>callback(),
    matchMedia:()=>({matches:false,addEventListener(){}}),localStorage:{getItem:()=>'1',setItem(){}},
    fetch:async (url,init)=>{
      const body=JSON.parse(init?.body??'{}');
      if(body.kind==='register'){await new Promise(ok=>held.set(body.nonce,ok));delivered.push(body);return new Response(JSON.stringify({ok:true}));}
      await new Promise(ok=>setTimeout(ok,slow[body.what]??0));
      delivered.push(body);return new Response('{}');
    },
    exact:{ready:Promise.resolve(),designDigest:'d'.repeat(64),compat:{inputs:{app:'fixture'}},
      // One route, /post, which the router's own `go` takes (counted).
      wasm:{exact_route_match:at=>at==='/post'?1:0},writeIn:at=>at,go:at=>{routed.push(at);return {ops:[{op:'router'}]};}},
  };
  const routed=[];
  runInNewContext(await bundleHostModule(root,'dev.js'),context);
  const send=message=>stream.onmessage({data:JSON.stringify(message)});
  const until=async (ok,ms=3000)=>{const end=Date.now()+ms;while(!ok()){if(Date.now()>end)throw new Error(`reports: ${JSON.stringify(delivered)}`);await new Promise(r=>setTimeout(r,5));}};
  const sent=nonce=>delivered.filter(b=>b.nonce===nonce&&b.kind!=='register').map(b=>b.kind==='status'?`status@${b.revision}`:`${b.kind} ${b.what}@${b.revision}`);
  // (a) A pin the page cannot hold all of: its refusal is slow, and the
  // status after it still goes after it.
  send({hello:1,nonce:'n1',ready:false});
  await until(()=>held.has('n1'));held.get('n1')();
  await until(()=>sent('n1').length===1);
  send({kind:'pin',revision:1,pin:{contrast:'more'}});
  await until(()=>sent('n1').length===3);
  assert.deepEqual(sent('n1'),['status@null','unsupported pin.contrast@1','status@1']);
  // (b) Reports made on a stream whose registration has not answered, which
  // a reconnect then replaces, are not sent: not on the old stream, nor the
  // new one's.
  send({hello:1,nonce:'n2',ready:false});
  await until(()=>held.has('n2'));
  send({kind:'pin',revision:2,pin:{contrast:'more'}});
  await new Promise(r=>setTimeout(r,20));
  send({hello:1,nonce:'n3',ready:false});
  await until(()=>held.has('n3'));
  held.get('n2')();held.get('n3')();
  await until(()=>sent('n3').length>=1);
  await new Promise(r=>setTimeout(r,250));
  assert.deepEqual(sent('n2'),[],'nothing made on the replaced stream is sent');
  assert.deepEqual(sent('n3'),['status@2'],'the new stream sends its own status, and no report made before it');
  // (c) A navigation is its stream's (LLP 1122 T7): one that is no route is
  // refused on it; one a reconnect replaced before it ran (queued behind a
  // pin) neither routes nor answers, and the new stream's navigation of the
  // same seq is its own.
  send({kind:'navigate',seq:5,location:'/nowhere'});
  await until(()=>sent('n3').includes('unsupported navigate@5'));
  send({kind:'pin',revision:3,pin:{contrast:'more'}});
  send({kind:'navigate',seq:6,location:'/post'});
  send({kind:'navigate',seq:7,location:'/nowhere'});
  send({hello:1,nonce:'n4',ready:false});
  await until(()=>held.has('n4'));held.get('n4')();
  await until(()=>sent('n4').length>=1);
  await new Promise(r=>setTimeout(r,250));
  assert.deepEqual(routed,[],'a navigation of a replaced stream routes nothing');
  assert.deepEqual([...sent('n3'),...sent('n4')].filter(s=>s.includes('@6')||s.includes('@7')),[],'and answers nothing');
  send({kind:'navigate',seq:6,location:'/post'});
  await until(()=>routed.length===1);
  assert.deepEqual(routed,['/post'],'the new stream\'s own routes');
});

test('dev startup rebuilds changed Rust even when the app identity still matches', async () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-dev-startup-'));
  try {
    const input=join(dir,'lib.rs'), graphPath=join(dir,'bake.json');
    const original='fn speed() -> u32 { 4 }';
    writeFileSync(input,original);
    const build={version:1,trust:'development',binary:{
      inputs:[{name:'logic/lib.rs',path:input,sha256:createHash('sha256').update(original).digest('hex')}],
      missing:[],directories:[],configuration:{flags:{EXACT_WEB_LINK:'all'}},
    }};
    writeFileSync(graphPath,JSON.stringify(build));
    let identity=true;
    const current=dev.run(`const producersOnly=false;${dev.between('async function currentWebBuild()','\nconst early =')};return currentWebBuild;`,
      {builtAppMatches:async()=>identity,dist:dir,plan:join(dir,'app.plan'),app:{manifest:{}},buildEnv:{},graphPath});
    assert.equal(await current(),true);
    writeFileSync(join(dir,'notes.txt'),'unrelated edit');
    assert.equal(await current(),true);
    writeFileSync(input,'fn speed() -> u32 { 8 }');
    assert.equal(await current(),false);
    writeFileSync(input,original);
    assert.equal(await current(),true);
    identity=false;
    assert.equal(await current(),false);
    identity=true;
    writeFileSync(graphPath,JSON.stringify({...build,trust:'production'}));
    assert.equal(await current(),false);
    // A build that links only its plan's use-set is not the dev loop's (LLP 1047 D7).
    writeFileSync(graphPath,JSON.stringify({...build,binary:{...build.binary,configuration:{flags:{}}}}));
    assert.equal(await current(),false);
    writeFileSync(graphPath,'{');
    assert.equal(await current(),false);
    unlinkSync(graphPath);
    assert.equal(await current(),false);
  } finally {rmSync(dir,{recursive:true,force:true});}
});
test('generated game arguments use the resident plan compiler without a host rebuild', () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-dev-declaration-'));
  try {
    const shell=join(dir,'.shells'), logic=join(dir,'logic');
    mkdirSync(shell); mkdirSync(logic);
    const declaration=join(shell,'surfaces.json'), rust=join(logic,'lib.rs'), manifest=join(shell,'Cargo.toml');
    const swift=join(logic,'main.swift'),contract=join(dir,'app.contract'),missing=join(dir,'missing/config.json');
    const app={dir,manifest:{game:{}}}, callbacks=new Map();
    const changed=dev.run(`
      const source=resolve(app.dir,'app.contract'), skipped=/(^|\\/)(target|dist)(\\/|$)/;
      const builtReceipts=[{binary:{inputs:paths.map(path=>({path})),directories:[{path:resolve(app.dir,'.shells')}],missing:[resolve(app.dir,'missing/config.json')]}}];
      const readinessContracts=new Set(), contractGraph=()=>({files:new Set(),sources:new Set()});
      const rustInputFiles=new Set(),gpuInputs=new Set(),appInputs=new Set(),failedInputs=new Set(),assetTrees=[];
      const typescript=false,portableRust=false,rebuildOn={rust:'save'},changed=new Set(),tuning={paths:new Set()};
      const console={log(){},error(error){throw new Error(error);}},gpuOnly=()=>false;
      const clearTimeout=()=>{},setTimeout=()=>0,rebuild=()=>{};let timer;
      ${dev.between('const watched=new Map();','\nwatchCompilerInputs();')}
      watchCompilerInputs();return changed;
    `,{...idleRust(),app,paths:[declaration,rust,manifest,swift,contract],watchDirectoryInputs:(dir,callback)=>{callbacks.set(dir,(_event,name)=>callback(name));return {};},
      watchFile:(path,options,listener)=>{callbacks.set(path,()=>listener({mtimeNs:1n},{mtimeNs:0n}));},unwatchFile:()=>{}});
    callbacks.get(declaration)();
    callbacks.get(contract)();
    assert.deepEqual([...changed],[]);
    callbacks.get(rust)();
    callbacks.get(manifest)();
    assert.deepEqual([...changed],[rust,manifest]);
    changed.clear();delete app.manifest.game;
    callbacks.get(declaration)();
    assert.deepEqual([...changed],[declaration],'ordinary hosts retain declared compiler inputs');
    changed.clear();callbacks.get(shell)('change','Cargo.toml');callbacks.get(logic)('change','main.swift');
    assert.deepEqual([...changed],[],'known files have one notification owner');
    callbacks.get(shell)('rename','new-input.json');callbacks.get(logic)('rename','extra.swift');callbacks.get(missing)();
    assert.deepEqual([...changed],[join(shell,'new-input.json'),join(logic,'extra.swift'),missing],'declared trees, Swift discovery, and missing inputs remain visible');
  } finally {rmSync(dir,{recursive:true,force:true});}
});
test('GPU edit profile recognizes both authored tables and generated inline TOML', () => {
  const line=dev.declarations('produceGpuArtifact').split('\n').find(line=>line.trimStart().startsWith('const profile ='));
  assert.ok(line,'produceGpuArtifact chooses its profile on one line');
  const profile=text=>dev.run(`${line};return profile;`,{readFileSync:()=>text,at:{workspace:'.'},Bun});
  assert.equal(profile('[profile.gpu-dev]\nopt-level=1\n'),'gpu-dev');
  assert.equal(profile('[profile]\n"gpu-dev" = { inherits="dev", opt-level=1 }\n'),'gpu-dev');
  assert.equal(profile('[profile.web]\nopt-level="z"\n'),'web');
});
test('game edits omit bake-only sources but retain runtime, code generation and cross-package includes', () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-game-dev-'));
  try {
    const path=(pkg,file='lib.rs')=>join(dir,pkg,file), target=join(dir,'target'), build=join(dir,'intermediates');
    const pkg=(id)=>({id,name:id,manifest_path:path(id,'Cargo.toml'),targets:[{kind:['lib'],src_path:path(id)}]});
    const dep=(pkg,kind=null)=>({pkg,dep_kinds:[{kind}]});
    const metadata={build_directory:build,packages:['app-web','core','bake','game','codegen'].map(pkg),resolve:{nodes:[
      {id:'app-web',deps:[dep('core'),dep('bake','build')]},
      {id:'core',deps:[dep('codegen','build')]},{id:'bake',deps:[dep('game')]},
      {id:'game',deps:[]},{id:'codegen',deps:[]},
    ]}};
    const app={manifest:{game:{}},target,workspace:dir,crate:()=> 'app-web'};
    const unit = id => join(build, 'wasm32-unknown-unknown/web/build', id, '0123456789abcdef/out');
    for (const id of ['app-web','core','codegen']) {
      mkdirSync(unit(id), {recursive:true});
      writeFileSync(join(unit(id), id+'.d'), `unit: ${path(id)}${id==='app-web' ? ' '+path('game','included.rs') : ''}\n`);
    }
    const runDir = join(build,'web/build/core/fedcba9876543210/run'); mkdirSync(runDir,{recursive:true}); mkdirSync(join(runDir,'../out'));
    writeFileSync(join(runDir,'stdout'),`cargo:rerun-if-changed=../game/schema.rs\n`);
    const select=dev.between('function gameRuntimeInputs(','\nreadGpuInputs();')+';return gameRuntimeInputs;';
    const run=spawnSync=>dev.run(select,{app,buildEnv:{},spawnSync,cargoReproducibilityFlags:()=>[]});
    const inputs=new Set([path('app-web'),path('core'),path('game'),path('game','included.rs'),path('game','schema.rs'),path('codegen'),path('unknown')]);
    const selectInputs=run(()=>({status:0,stdout:JSON.stringify(metadata)}));
    assert.deepEqual(selectInputs(inputs),new Set([...inputs].filter(p=>p!==path('game'))));
    unlinkSync(join(unit('core'),'core.d'));
    assert.equal(selectInputs(inputs),inputs,'missing compiler evidence retains the full rebuild');
    assert.throws(()=>run(()=>({status:1,stderr:'metadata unavailable'}))(inputs),/metadata unavailable/);
    app.manifest={};
    assert.equal(run(()=>{throw new Error('non-game metadata must not be queried');})(inputs),inputs);
  } finally {rmSync(dir,{recursive:true,force:true});}
});
function scheduler(game = false) {
  return dev.run(`
    let stopping=false, building=false, rustActive=false, buildPending=false, rustPending=false, rustDirty=false, changed=new Set(), calls=[];
    let lastFailed=new Set(), failedInputs=new Set(), failing=false;
    const phases=[],early={phase:(...args)=>phases.push(args)},app={manifest:game?{game:{}}:{},dir:'fixture',workspace:'fixture'};
    const process={execPath:'bun',stdout:{write(){}}},root='.',buildEnv={},resolve=(...parts)=>parts.join('/'),existsSync=()=>false;
    let hostBuildChild,checked; const push=()=>{},watchCompilerInputs=()=>{};
    const spawn=()=>{calls.push(['check']);checked={};return {stdout:{on(){}},stderr:{on(){}},on(event,fn){checked[event]=fn;}};};
    const gpuOnly = files => files.length && files.every(f=>f==='gpu.rs');
    const produceGpu = files => { building=true; calls.push(['gpu',files]); };
    const rebuildNow = files => { building=true; calls.push(['full',files]); if (failing) lastFailed=new Set(files); };
    const produceRustNow = () => { rustActive=true; calls.push(['rust']); };
    ${dev.declarations('produceRust', 'drainBuilds')}
    return {calls, phases, check(code){checked.exit(code);}, rust:produceRust, change(file){changed.add(file);buildPending=true;drainBuilds();},
      set failing(value){failing=value;}, get retrying(){return lastFailed.size>0;},
      finish(){building=false;rustActive=false;drainBuilds();}};
  `, {game});
}
test('a failed game check does not start either rebuild and a corrected save checks first', () => {
  const s=scheduler(true);s.change('gpu.rs');
  assert.deepEqual(s.calls,[['check']]);assert.deepEqual(s.phases,[['check','build']]);s.check(1);
  assert.deepEqual(s.calls,[['check']]);assert.equal(s.retrying,true);
  s.change('gpu.rs');assert.deepEqual(s.calls,[['check'],['check']]);s.check(0);
  assert.deepEqual(s.calls,[['check'],['check'],['gpu',['gpu.rs']]]);
  assert.deepEqual(s.phases,[['check','build'],['check','failed'],['check','build'],['check','ready']]);
});
test('a Rust request during GPU build stays Rust, with no empty full rebuild', () => {
  const s=scheduler(); s.change('gpu.rs'); s.rust();
  assert.equal(s.calls.length,1); s.finish();
  assert.deepEqual(s.calls,[['gpu',['gpu.rs']],['rust']]); s.finish(); assert.equal(s.calls.length,2);
});
test('GPU and full builds wait for the active resident Rust producer', () => {
  const s=scheduler(); s.rust(); s.change('gpu.rs'); assert.equal(s.calls.length,1);
  s.finish(); assert.equal(s.calls[1][0],'gpu'); s.change('app.rs'); s.finish();
  assert.deepEqual(s.calls[2],['full',['app.rs']]);
});
test('a failed build\'s files ride with the next build, whatever it touches', () => {
  const s=scheduler(); s.failing=true; s.change('app.rs'); s.finish();
  assert.deepEqual(s.calls,[['full',['app.rs']]]); assert.equal(s.retrying,true);
  s.failing=false; s.change('gpu.rs'); s.finish();
  assert.deepEqual(s.calls[1],['full',['app.rs','gpu.rs']],'a GPU-only save after a failed app build rebuilds the wasm');
  assert.equal(s.retrying,false); s.change('gpu.rs'); s.finish();
  assert.deepEqual(s.calls[2],['gpu',['gpu.rs']],'a success clears the failed set');
});
test('compiler cleanup kills the recorded GPU cargo group too', () => {
  // With killTree, through which the cleanup signals each child's process group.
  const cleanup=dev.declarations('killTree','killCompiler');
  const killed=[];
  dev.run(`const unasked=()=>{};let gpuBuildChild={pid:123},manualTypescript,rustSourceWatch,rustOutputWatch,rustHeartbeat,rustActive,rustChild,moduleWatch,moduleTimer,moduleRun=0,dev,moduleStage,compilerDown; ${cleanup}; killCompiler();`,
    {process:{platform:'darwin',kill:(...args)=>killed.push(args)},...unreached('stopBuildTree','rmSync'),clearInterval,clearImmediate});
  assert.deepEqual(killed,[[-123,'SIGKILL']]);
});
test('failed Cargo metadata refuses startup before choosing a dev binary', () => {
  const body=dev.between("  const metadata = spawnSync('cargo'",'  const me = dev;');
  let spawned=false;
  assert.throws(()=>dev.run(`const app={workspace:'.',crate:()=> 'fixture-web'},buildEnv={},root='.',source='',plan='';let dev;${body}`,
    {spawnSync:()=>({status:1,stderr:'metadata fixture failure'}),spawn:()=>{spawned=true;},cargoReproducibilityFlags:()=>[],...unreached('devBinRun')}),/cargo metadata failed.*metadata fixture failure/);
  assert.equal(spawned,false);
});
test('world file size is refused before reading or launching either host', async () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-world-cap-')), path=join(dir,'oversized.world');
  const fd=openSync(path,'w'); ftruncateSync(fd,256*1024*1024+1); closeSync(fd);
  try { for (const host of ['web','macos']) await assert.rejects(open({host,world:path}), /world carrier exceeds 256 MiB limit/); }
  finally { rmSync(dir,{recursive:true,force:true}); }
});
test('GPU reloads refresh their includes while retaining the current app input graph', () => {
  const dir=mkdtempSync(join(tmpdir(),'exact-dev-input-owner-'));
  try {
    const target=join(dir,'target'), workspace=join(dir,'.shells');
    const app={target,workspace,crate:kind=>'fixture-'+kind,manifest:{}}, reads=[];
    const input=(kind,profile,paths)=>{
      const file=join(target,'wasm32-unknown-unknown',profile,'fixture_'+kind+'.d');
      mkdirSync(resolve(file,'..'),{recursive:true});writeFileSync(file,`unit: ${paths.map(p=>join(dir,p)).join(' ')}\n`);
    };
    input('web','web',['host.rs','shared.rs']);
    input('gpu','gpu-dev',['game.rs','shared.rs']);
    let classifications=0;
    const api=dev.run(`
      const buildEnv={EXACT_GAME_PROOF_PROFILE:'gpu-dev'};
      let appInputs=new Set(),gpuInputs=new Set();
      ${dev.between('function readGpuInputs(','\nfunction gameRuntimeInputs(')}
      const gpuOnly=files=>files.length>0&&appInputs.size>0&&files.every(p=>p.endsWith('.rs')&&gpuInputs.has(p)&&!appInputs.has(p));
      return {refresh:readGpuInputs,gpuOnly,app:()=>[...appInputs]};
    `,{app,readFileSync:(path,...args)=>{reads.push(path);return readFileSync(path,...args);},gameRuntimeInputs:inputs=>{classifications++;return inputs;}});
    api.refresh();const hostInputs=api.app();
    assert.equal(api.gpuOnly([join(dir,'game.rs')]),true,'initial build reads gpu-dev without a shipping GPU artifact');
    reads.length=0;input('gpu','gpu-dev',['game.rs','shared.rs','new-include.rs']);
    api.refresh('gpu-dev',['gpu']);
    assert.deepEqual(api.app(),hostInputs);
    assert.equal(api.gpuOnly([join(dir,'new-include.rs')]),true);
    for(const name of ['host.rs','shared.rs','unknown.rs','Cargo.toml'])assert.equal(api.gpuOnly([join(dir,name)]),false,name);
    assert.equal(classifications,1,'unchanged host inputs need no new metadata classification');
    assert.equal(reads.length,1,'GPU-only reload reads only its completed compiler input file');
    input('web','web',['new-host.rs','new-include.rs']);
    api.refresh();
    assert.deepEqual(api.app(),[join(dir,'new-host.rs'),join(dir,'new-include.rs')]);
    assert.equal(classifications,2,'a completed full build refreshes the host inputs');
    api.refresh('gpu-dev',['gpu']);assert.equal(api.gpuOnly([join(dir,'new-include.rs')]),false);
    input('gpu','web',['game.rs','shared.rs']);
    api.refresh('web');assert.equal(classifications,3,'the web-profile fallback remains conservative');
  } finally {rmSync(dir,{recursive:true,force:true});}
});

// Filesystem notifications are withheld; each tick runs one metadata poll and
// then the queued callbacks and build debounce, without waiting on wall time.
function quietWatches() {
  const files = new Map(), intervals = new Map(), events = new Map(), tasks = new Map(), microtasks = [];
  let serial = 0;
  const stats = path => statSync(path, { bigint: true, throwIfNoEntry: false }) ?? {};
  const clock = {
    watch(path, ...args) {
      if (!existsSync(path)) throw new Error('ENOENT');
      const handle = { callback: args.at(-1), close() { events.delete(handle); }, on() { return handle; } };
      events.set(handle, path); return handle;
    },
    watchFile(path, options, listener) {
      assert.equal(options.interval, 100);
      files.set(path, { listener, previous: stats(path) });
    },
    unwatchFile(path) { files.delete(path); },
    setInterval(callback, ms) {
      assert.equal(ms, 100);
      const timer = { unref() {} }; intervals.set(timer, callback); return timer;
    },
    clearInterval(timer) { intervals.delete(timer); },
    setTimeout(callback) { tasks.set(++serial, callback); return serial; },
    clearTimeout(timer) { tasks.delete(timer); },
    queueMicrotask(callback) { microtasks.push(callback); },
  };
  const flush = () => {
    while (microtasks.length) microtasks.shift()();
    for (const [id, callback] of [...tasks]) { tasks.delete(id); callback(); }
  };
  // The module's directory watcher, run as a part so that its watches and timers are this clock's.
  clock.watchDirectoryInputs = devWatch.runIn(`${devWatch.declarations('watchDirectoryInputs')}\nwatchDirectoryInputs;`, { ...clock });
  return { clock, files, intervals, events, tasks,
    tick() {
      for (const [path, record] of files) {
        const previous = record.previous; record.previous = stats(path); record.listener(record.previous, previous);
      }
      for (const callback of [...intervals.values()]) callback();
      flush();
    },
    notify(flushNow = true) { for (const handle of events.keys()) handle.callback('rename', 'current'); if (flushNow) flush(); },
    closed() { assert.equal(files.size + intervals.size + events.size + tasks.size + microtasks.length, 0); },
  };
}

function compilerWatches(directory, quiet, { inputs = [], directories = [], gpuInputs = [], appInputs = [], builds, skipped = /(^|\/)(target|dist)(\/|$)/ } = {}) {
  const context = { ...quiet.clock, ...idleRust(),
    app: { dir: directory, manifest: {} }, source: resolve(directory, 'app.contract'), skipped,
    builtReceipts: builds ?? [{ binary: { inputs: inputs.map(path => ({ path })), directories: directories.map(path => ({ path })), missing: [] } }],
    readinessContracts: new Set(), contractGraph: () => ({ files: new Set(), sources: new Set() }),
    rustInputFiles: new Set(), gpuInputs: new Set(gpuInputs), appInputs: new Set(appInputs), failedInputs: new Set(), assetTrees: [],
    typescript: false, portableRust: false, producersOnly: false, timer: null, rebuildOn: { rust: 'save' }, changed: new Set(), tuning: { paths: new Set() },
    console: { log() {}, error(message) { throw Error(message); } }, builds: [],
    rebuild() { context.builds.push({ paths: [...context.changed].sort(), gpu: context.isGpuOnly([...context.changed]) }); context.changed.clear(); },
  };
  dev.runIn(`${dev.between('const gpuOnly =', ';')};\nglobalThis.isGpuOnly = gpuOnly;\n${dev.between('const watched=new Map();', '\nwatchCompilerInputs();')}\nwatchCompilerInputs();\ncompilerInputChanged = path => globalThis.inputInvalidated?.(path);\nglobalThis.close = () => { for (const handle of watched.values()) handle.close(); };`, context);
  return context;
}

test('compiler polls report deletion, recreation and type changes of empty declared roots', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-compiler-root-'));
  const tree = resolve(directory, 'inputs'), quiet = quietWatches();
  let context;
  try {
    mkdirSync(tree);
    context = compilerWatches(directory, quiet, { directories: [tree] });
    for (const action of [() => rmSync(tree, { recursive: true }), () => mkdirSync(tree),
      () => { rmSync(tree, { recursive: true }); writeFileSync(tree, 'now a file'); },
      () => { unlinkSync(tree); mkdirSync(tree); }]) {
      const count = context.builds.length;
      action(); quiet.tick();
      assert.deepEqual(context.builds.slice(count), [{ paths: [tree], gpu: false }]);
      quiet.notify(); quiet.tick();
      assert.equal(context.builds.length, count + 1, 'late events do not repeat root invalidation');
    }
    quiet.notify(false); context.close(); quiet.tick(); quiet.closed();
  } finally { context?.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('compiler polls keep nested atomic saves GPU-only and ignore directory metadata noise', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-compiler-gpu-'));
  const tree = resolve(directory, 'src'), nested = resolve(tree, 'net'), input = resolve(nested, 'mod.rs');
  const quiet = quietWatches();
  let context;
  try {
    mkdirSync(nested, { recursive: true }); writeFileSync(input, 'before');
    context = compilerWatches(directory, quiet, { inputs: [input], directories: [tree, nested], gpuInputs: [input], appInputs: [resolve(directory, 'host.rs')] });
    writeFileSync(input + '.new', 'after'); renameSync(input + '.new', input); quiet.tick();
    assert.deepEqual(context.builds, [{ paths: [input], gpu: true }]);
    writeFileSync(resolve(nested, '.DS_Store'), 'ignored'); quiet.tick(); quiet.notify();
    assert.equal(context.builds.length, 1, 'ignored descendants do not invalidate parent directories');
    context.close(); quiet.tick(); quiet.closed();
  } finally { context?.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('compiler polls watch installed GPU sources while ignoring generated GPU inputs', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-compiler-installed-gpu-'));
  const input = resolve(directory, 'node_modules/fixture/rust/lib.rs'), output = resolve(directory, 'target/out/generated.rs');
  const quiet = quietWatches();
  let context;
  try {
    for (const path of [input, output]) { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, 'before'); }
    context = compilerWatches(directory, quiet, { gpuInputs: [input, output], appInputs: [resolve(directory, 'host.rs')],
      skipped: /(^|\/)(target|dist|node_modules)(\/|$)/ });
    writeFileSync(input + '.new', 'after'); renameSync(input + '.new', input); quiet.tick();
    assert.deepEqual(context.builds, [{ paths: [input], gpu: true }]);
    writeFileSync(output, 'generated again'); quiet.tick();
    assert.equal(context.builds.length, 1);
    context.close(); quiet.tick(); quiet.closed();
  } finally { context?.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('compiler polls omit package tests while retaining explicitly declared test inputs', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-compiler-package-'));
  const pkg = resolve(directory, 'pkg'), tests = resolve(pkg, 'test'), input = resolve(tests, 'explicit.mjs'), other = resolve(tests, 'case.mjs');
  const quiet = quietWatches();
  let context;
  try {
    mkdirSync(tests, { recursive: true }); writeFileSync(resolve(pkg, 'package.json'), '{}');
    writeFileSync(input, 'before'); writeFileSync(other, 'before');
    context = compilerWatches(directory, quiet, { inputs: [input], directories: [pkg] });
    writeFileSync(other, 'after'); quiet.tick(); quiet.notify();
    assert.deepEqual(context.builds, [], 'test descendants excluded by the receipt do not rebuild');
    writeFileSync(input, 'explicit edit'); quiet.tick();
    assert.deepEqual(context.builds, [{ paths: [input], gpu: false }]);
    // The exclusion applies to the top-level test directory's presence too.
    rmSync(tests, { recursive: true }); quiet.tick();
    const count = context.builds.length;
    mkdirSync(tests); writeFileSync(other, 'recreated test'); quiet.tick(); quiet.notify();
    assert.equal(context.builds.length, count, 'recreating excluded tests does not rebuild');
    rmSync(tests, { recursive: true }); quiet.tick();
    assert.equal(context.builds.length, count, 'removing excluded tests does not rebuild');
    context.close(); quiet.tick(); quiet.closed();
  } finally { context?.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('shallow Contract package entries are polled without filesystem notifications', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-package-shallow-'));
  const quiet = quietWatches(), entry = 'node_modules', path = resolve(directory, entry);
  const first = resolve(directory, 'first'), second = resolve(directory, 'second');
  let context;
  try {
    mkdirSync(first); mkdirSync(second);
    context = { ...quiet.clock, watchModuleSources,
      contractGraph: () => ({ sources: [], dirs: [], shallow: [[directory, entry]] }),
      contractSources: new Set(), watches: [], changes: 0,
      moduleChanged(error) { assert.equal(error, undefined, 'entry names are not producer errors'); context.changes++; }, console,
    };
    dev.runIn(dev.between('  const packageDirs = new Set();', '\n  moduleWatch ='), context);
    for (const action of [() => mkdirSync(path), () => rmSync(path, { recursive: true }),
      () => symlinkSync(first, path, 'dir'), () => { unlinkSync(path); symlinkSync(second, path, 'dir'); },
      () => unlinkSync(path)]) {
      const count = context.changes;
      action(); quiet.tick();
      assert.equal(context.changes, count + 1);
      quiet.notify(); quiet.tick();
      assert.equal(context.changes, count + 1, 'late notifications do not repeat a shallow change');
    }
    writeFileSync(resolve(directory, 'unrelated'), 'ignored'); quiet.tick();
    assert.equal(context.changes, 5);
    quiet.notify(false); for (const handle of context.watches) handle.close(); quiet.tick(); quiet.closed();
  } finally { for (const handle of context?.watches ?? []) handle.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('Rust pointer replacement is admitted once without filesystem notifications and closes its polls', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-rust-pointer-'));
  const quiet = quietWatches(), published = [], errors = [];
  let context;
  try {
    context = { ...quiet.clock, mkdirSync,
      app: { dir: directory }, buildEnv: {}, rustInputs: () => [], rustOutput: () => directory,
      watchModuleSources: () => ({ close() {} }), rustWatchIgnores: () => false, produceRust() {},
      readRustGeneration: undefined, rustCards: files => files.has('module.wasm'),
      rustOutputWatch: null, rustSourceWatch: null, rustInputFiles: new Set(), rustActive: false, rustDirty: false, timer: null,
      building: false, changed: new Set(), current: {}, currentRustId: '', currentRust: null, seq: 0,
      rustSaved: 0, pending: new Map(), typescript: false, rebuildOn: { rust: 'save' },
      watchCompilerInputs() {}, captureGeneration() {}, announcement: () => context.currentRustId,
      sayReady() {}, push: id => published.push(id), console: { error: message => errors.push(message) },
    };
    const read = dev.between('function readRustGeneration()', '\nfunction produceRust()');
    const start = dev.between('function startRustCompiler()', '\n// App-relative names');
    dev.runIn(`${read}\n${start}\nstartRustCompiler();`, context);
    const replace = letter => {
      const id = letter.repeat(64), generation = resolve(directory, id);
      mkdirSync(generation); writeFileSync(resolve(generation, 'module.wasm'), letter);
      writeFileSync(resolve(directory, 'next'), id); renameSync(resolve(directory, 'next'), resolve(directory, 'current'));
      return id;
    };
    const first = replace('a'); quiet.tick();
    assert.deepEqual(published, [first], 'pointer creation publishes the complete generation');
    quiet.tick(); quiet.notify(); quiet.tick();
    assert.deepEqual(published, [first], 'late notifications and unchanged polls do not publish again');
    context.building = true;
    const second = replace('b'); quiet.tick();
    assert.deepEqual(published, [first], 'a host build still blocks generation admission');
    quiet.tick();
    assert.deepEqual(published, [first], 'unchanged polls still respect the build admission guard');
    context.building = false; quiet.tick();
    assert.deepEqual(published, [first, second], 'the next poll admits the generation deferred during a build');
    context.changed.add('host.rs');
    const third = replace('c'); quiet.tick();
    assert.deepEqual(published, [first, second], 'pending compiler inputs still block generation admission');
    context.changed.clear(); quiet.tick();
    assert.deepEqual(published, [first, second, third], 'atomic pointer replacement is seen without a notification');
    writeFileSync(resolve(directory, 'next'), 'invalid'); renameSync(resolve(directory, 'next'), resolve(directory, 'current'));
    quiet.tick(); quiet.tick(); quiet.notify(); quiet.tick();
    assert.deepEqual(errors, ['invalid Rust generation pointer'], 'invalid pointers are reported once rather than retried');
    assert.equal(published.length, 4);
    assert.equal(published[3].error, 'invalid Rust generation pointer');
    quiet.notify(false); context.rustOutputWatch.close(); quiet.tick(); quiet.closed();
    replace('d'); quiet.tick();
    assert.equal(published.length, 4, 'closing the watcher ends polling');
  } finally { context?.rustOutputWatch?.close(); rmSync(directory, { recursive: true, force: true }); }
});

test('compiler directories discover and coalesce input changes without filesystem notifications', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-compiler-poll-'));
  const tree = resolve(directory, 'inputs'), swift = resolve(directory, 'swift'), optional = resolve(directory, 'optional');
  const quiet = quietWatches(), builds = [];
  let context;
  try {
    mkdirSync(tree); mkdirSync(swift); writeFileSync(resolve(swift, 'main.swift'), 'main');
    context = { ...quiet.clock, ...idleRust(),
      app: { dir: directory, manifest: {} }, source: resolve(directory, 'app.contract'), skipped: /(^|\/)(target|dist)(\/|$)/,
      builtReceipts: [{ binary: { inputs: [{ path: resolve(swift, 'main.swift') }, { path: directory }],
        directories: [{ path: tree }, { path: optional }], missing: [] } }],
      readinessContracts: new Set(), contractGraph: () => ({ files: new Set(), sources: new Set() }),
      rustInputFiles: new Set(), gpuInputs: new Set(), appInputs: new Set(), failedInputs: new Set(), assetTrees: [],
      typescript: false, portableRust: false, timer: null, rebuildOn: { rust: 'save' }, changed: new Set(), tuning: { paths: new Set() },
      console: { log() {}, error(message) { throw Error(message); } }, gpuOnly: () => false,
      rebuild() { builds.push([...context.changed].sort()); context.changed.clear(); },
    };
    dev.runIn(`${dev.between('const watched=new Map();', '\nwatchCompilerInputs();')}\nwatchCompilerInputs();\nglobalThis.close = () => { for (const handle of watched.values()) handle.close(); };`, context);
    let changedAt = 1_800_000_000;
    const edit = (paths, action) => {
      const count = builds.length; action();
      // Each save crosses a poll interval in use; give these immediate writes distinct timestamps too.
      for (const path of paths) if (existsSync(path)) utimesSync(path, ++changedAt, changedAt);
      quiet.tick();
      assert.deepEqual(builds.slice(count), [paths.sort()], 'one polling pass coalesces one build of the changed inputs');
      quiet.notify(); quiet.tick();
      assert.equal(builds.length, count + 1, 'late filesystem events do not repeat the build');
    };
    const input = resolve(tree, 'config.json'), extra = resolve(swift, 'extra.swift');
    edit([input, extra], () => { writeFileSync(input, 'one'); writeFileSync(extra, 'extra'); });
    edit([input, extra], () => { writeFileSync(input, 'two inputs'); writeFileSync(extra, 'other Swift source'); });
    edit([input], () => { writeFileSync(input + '.new', 'new'); renameSync(input + '.new', input); });
    edit([input, extra], () => { unlinkSync(input); unlinkSync(extra); });
    edit([optional], () => { mkdirSync(optional); writeFileSync(resolve(optional, 'added.json'), 'new root'); });
    edit([directory], () => { mkdirSync(resolve(directory, 'gpu')); });
    edit([directory], () => { rmSync(resolve(directory, 'gpu'), { recursive: true }); });
    const count = builds.length;
    writeFileSync(resolve(swift, 'notes.txt'), 'not a Swift input'); quiet.tick();
    assert.equal(builds.length, count, 'unrelated files remain ignored');
    quiet.notify(false); context.close(); quiet.tick(); quiet.closed();
    writeFileSync(input, 'closed'); quiet.tick();
    assert.equal(builds.length, count, 'closing the watcher ends polling');
  } finally { context?.close?.(); rmSync(directory, { recursive: true, force: true }); }
});

test('declared source files report in-place edits after inclusion and replacement', () => {
  // The dev loop polls each declared file's metadata (`watchFile`) and debounces a build (`setTimeout`). The test
  // stats the real files itself and runs the debounce at once, so what it checks holds at any machine speed
  const dir=mkdtempSync(join(tmpdir(),'exact-source-watch-'));
  let api;
  try {
    const src=join(dir,'logic'), main=join(src,'lib.rs'), extra=join(src,'extra.rs');
    mkdirSync(src);mkdirSync(join(dir,'target'));writeFileSync(join(dir,'app.json'),'{}');
    writeFileSync(main,'one');writeFileSync(extra,'unused');
    const polled=new Map(), timers=new Map();
    const stats=path=>statSync(path,{bigint:true,throwIfNoEntry:false})??{dev:0n,ino:0n,size:0n,mtimeNs:0n,ctimeNs:0n};
    const fakeWatchFile=(path,_options,listener)=>polled.set(path,{listener,previous:stats(path)});
    const fakeUnwatchFile=path=>polled.delete(path);
    let nextTimer=0;
    const fakeSetTimeout=fn=>{timers.set(++nextTimer,fn);return nextTimer;}, fakeClearTimeout=id=>timers.delete(id);
    // Poll every watched file, then run the pending build timers
    const settle=()=>{
      for(const [path,record] of polled){const previous=record.previous;record.previous=stats(path);record.listener(record.previous,previous);}
      for(const [id,fn] of [...timers]){timers.delete(id);fn();}
    };
    api=dev.run(`
      const source=resolve(app.dir,'app.contract'),skipped=/(^|\\/)(target|dist)(\\/|$)/;
      const builtReceipts=[{binary:{inputs:[{path:main}],directories:[],missing:[]}}];
      const readinessContracts=new Set(), contractGraph=()=>({files:new Set(),sources:new Set()});
      const rustInputFiles=new Set(),gpuInputs=new Set(),appInputs=new Set(),failedInputs=new Set(),assetTrees=[];
      const typescript=false,portableRust=false,rebuildOn={rust:'save'},changed=new Set(),tuning={paths:new Set()};
      const console={log(){},error(message){throw Error(message);}},gpuOnly=()=>true;
      const builds=[],rebuild=()=>{builds.push([...changed]);changed.clear();};let timer;
      ${dev.between('const watched=new Map();','\nwatchCompilerInputs();')}
      watchCompilerInputs();
      return {changed,builds,table(path){tuning.paths.add(path);},asset(path){assetTrees.push([path,'assets']);},add(path){gpuInputs.add(path);watchCompilerInputs();},remove(path){gpuInputs.delete(path);watchCompilerInputs();},
        has:path=>watched.has(path),close(){for(const record of watched.values())record.close();}};
    `,{...idleRust(),app:{dir,manifest:{game:{}}},main,watchDirectoryInputs,watchFile:fakeWatchFile,unwatchFile:fakeUnwatchFile,setTimeout:fakeSetTimeout,clearTimeout:fakeClearTimeout});
    const edit=(path,text,atomic=false)=>{
      const count=api.builds.length;
      if(text===null)unlinkSync(path);
      else if(atomic){const temp=path+'.new';writeFileSync(temp,text);renameSync(temp,path);}
      else writeFileSync(path,text);
      settle();
      assert.deepEqual(api.builds.slice(count),[[path]],`one save of ${path} requests one build of it`);
    };
    api.add(extra);
    edit(extra,'included');
    edit(extra,'replaced',true);
    edit(extra,'edited again');
    edit(extra,null);
    edit(extra,'recreated',true);
    edit(extra,'edited after recreation');
    api.table(extra); const built = api.builds.length; writeFileSync(extra,'tuning edit'); settle();
    assert.equal(api.builds.length,built,'the in-process table validator owns tuning saves');
    const assets=join(dir,'assets');mkdirSync(assets);api.asset(assets);api.add(assets);
    writeFileSync(join(assets,'exact-tables.json'),'{}');settle();
    assert.equal(api.builds.length,built,'asset directory metadata belongs to the asset watcher');
    api.remove(extra);assert.equal(api.has(extra),false,'obsolete file watches close');
    const count=api.builds.length;writeFileSync(extra,'no longer included');
    writeFileSync(join(dir,'target/output.rs'),'output');
    writeFileSync(join(dir,'notes.txt'),'unrelated');settle();
    assert.deepEqual([...api.changed],[],'output and unrelated files do not rebuild');
    assert.equal(api.builds.length,count,'ignored edits do not build');
  } finally {api?.close();rmSync(dir,{recursive:true,force:true});}
},60_000); // a hang bound: six one-second quiet windows plus waits on the builds themselves

// E2: the local backend selection is a bake input even though .exact is ignored.
const selectionWait=60000; // for each build the next test waits on
test('the JS dev loop rebuilds backend selection creation, edits and removal',async()=>{
  const {createApp}=await import('../../../game/new.mjs');
  const {fetchOrigins}=await import('../../../scripts/agent-test.mjs');
  const made=mkdtempSync(resolve(root,'target/dev-backend-')),app=join(made,'app'),dist=join(made,'dist');
  let child,log='';
  // The build grants the one origin: a grant a rebuild kept beside the new one would answer for a step that built
  // nothing. `again` runs each second the wait goes on.
  const until=async(origin,again=null)=>{
    const end=Date.now()+selectionWait;let served=[],next=Date.now()+1000;
    while(Date.now()<end){
      try{served=fetchOrigins(dist);if(/^http:\/\/127\.0\.0\.1:\d+\/$/m.test(log)&&served.join()===origin)return;}catch{}
      if(again&&Date.now()>=next){again();next=Date.now()+1000;}
      await new Promise(r=>setTimeout(r,25));
    }
    throw new Error(`backend ${origin} not served alone (the build grants ${served.join(', ')||'none'}):\n${log.slice(-4000)}`);
  };
  try {
    createApp(app);
    writeFileSync(join(app,'app.contract'),'component App\n  resource chosen = chosen() as shape string else empty()\n  view\n    text chosen\n');
    const appId=JSON.parse(readFileSync(join(app,'app.json'),'utf8')).app.id;
    const authored=port=>"import type {Answer} from './app.contract.d.ts';\nexport const appId="+JSON.stringify(appId)+";const origin='http://127.0.0.1:"+port+"';export const grants=`net.fetch ${origin}`;export const answer:Answer=()=>origin;\n";
    writeFileSync(join(app,'app.ts'),authored(4400));
    // The loop builds where the test reads, not into a suite's shared dist or target.
    const env={...process.env,EXACT_WEB_DIST:dist};delete env.EXACT_APP_DIR;delete env.EXACT_BACKEND_ORIGIN;delete env.CARGO_TARGET_DIR;
    child=spawn(process.execPath,[resolve(import.meta.dir,'../dev.mjs'),'--app',app],{env,stdio:['ignore','pipe','pipe']});
    for(const stream of [child.stdout,child.stderr])stream.on('data',b=>{log+=b.toString();});
    await until('http://127.0.0.1:4400');
    // A write as the loop comes up can go unreported: in Bun 1.4.2 on macOS a watch can drop an event that arrives
    // as another watch starts. So the loop first shows that it follows the app: app.ts moves its origin, written
    // again each second the loop is not building (a write during a build sets that build aside). The selection's
    // creation, edit and removal are then written once each.
    const from=log.length,building=()=>(log.slice(from).match(/^edit → .*$/gm)??[]).at(-1)?.startsWith('edit → building');
    const follow=()=>writeFileSync(join(app,'app.ts'),authored(4401)),idle=()=>{if(!building())follow();};
    follow();await until('http://127.0.0.1:4401',idle);
    mkdirSync(join(app,'.exact'),{recursive:true});const selection=join(app,'.exact/backend-origin');
    writeFileSync(selection,'http://127.0.0.1:4412');await until('http://127.0.0.1:4412');
    writeFileSync(selection,'http://127.0.0.1:4413');await until('http://127.0.0.1:4413');
    rmSync(selection);await until('http://127.0.0.1:4401');
    assert.equal(readFileSync(join(app,'app.ts'),'utf8'),authored(4401));
  }finally{
    if(child?.exitCode===null){const ended=new Promise(r=>child.once('exit',r));child.kill('SIGTERM');await ended;}
    rmSync(made,{recursive:true,force:true});
  }
},5*selectionWait+30000); // its five waits, and the loop's exit

test('the resident module watcher follows backend selection and the settings files without other local state',async()=>{
  const dir=mkdtempSync(join(tmpdir(),'exact-resident-backend-'));let watcher,changes=0;
  const make=watchModuleSources;
  const dotInput=dev.run('return '+dev.match(/const dotInput = (.*?); \/\//)[1]);
  const until=async()=>{const n=changes,end=Date.now()+3000;while(changes===n&&Date.now()<end)await new Promise(r=>setTimeout(r,10));assert.ok(changes>n,'the resident producer was notified');};
  try{
    watcher=make(dir,name=>name.startsWith('.')&&!dotInput(name),error=>{assert.equal(error,null);changes++;});
    mkdirSync(join(dir,'.exact'));const selection=join(dir,'.exact/backend-origin');
    writeFileSync(selection,'http://127.0.0.1:4412');await until();
    writeFileSync(selection,'http://127.0.0.1:4413');await until();
    rmSync(selection);await until();
    // A setting's file (`import.meta.env`, LLP 1153 D4).
    writeFileSync(join(dir,'.env'),'API_BASE_URL=http://127.0.0.1:4412\n');await until();
    const before=changes;writeFileSync(join(dir,'.exact/other'),'not an input');
    await new Promise(r=>setTimeout(r,250));assert.equal(changes,before);
  }finally{watcher?.close();rmSync(dir,{recursive:true,force:true});}
},15000);

test('dev cache requires every GPU artifact from the requested profile', async () => {
  const app={manifest:{game:{}},target:'/fixture/target',crate:kind=>`fixture-${kind}`};
  const build={version:1,trust:'development',binary:{configuration:{flags:{EXACT_WEB_LINK:'all'}}}};
  const products=profile=>['gpu','gpu-sky'].map(kind=>({path:resolve(app.target,'wasm32-unknown-unknown',profile,app.crate(kind).replaceAll('-','_')+'.wasm')}));
  const body=`
    const producersOnly=false,dist='',plan='',graphPath='',builtAppMatches=async()=>true,pendingBuildInputs=()=>[];
    ${dev.between('async function currentWebBuild()','\nconst early =')}
    return currentWebBuild();
  `;
  const cached=buildEnv=>dev.run(body,{app,buildEnv,readFileSync:()=>JSON.stringify(build),gpuModules:()=>[{name:'sky'}]});
  for(const requested of ['gpu-dev','release']) {
    const profile=requested==='gpu-dev'?'gpu-dev':'web';
    for(const actual of ['gpu-dev','web']) {
      build.products=products(actual);
      assert.equal(await cached({EXACT_GAME_PROOF_PROFILE:requested}),profile===actual);
    }
    build.products=products(profile).slice(0,1);
    assert.equal(await cached({EXACT_GAME_PROOF_PROFILE:requested}),false,'a missing secondary artifact is not a reusable build');
  }
});

test('Contract generations replace producer-owned plans and activity schemas while retaining static assets', () => {
  const body = `
    const tableUpdate = null;
    const files = new Map(), planBytes = Buffer.from('plan'), app = {id:'test.activity'}, dist = 'unused';
    const moduleCards = () => null, rustCards = () => null;
    ${dev.between('const isEntryFile =', 'function captureGeneration(')}
    ${dev.between('  const module = (tableUpdate ?', '  assets.sort(')}
    return {files, assets};
  `;
  const select = (currentModule, currentRust, current, reuseCurrentAssets, captureAssets, assetCards) =>
    dev.run(body, { currentModule, currentRust, current, reuseCurrentAssets, captureAssets, assetCards, Buffer });
  const cards = files => [...files].map(([name, body]) => ({name, bytes:body.length, sha256:createHash('sha256').update(body).digest('hex')}));
  const before = new Map([['plans/train.plan', Buffer.from('old plan')], ['activities/train.schema.json', Buffer.from('old shape')], ['activities/removed.d.ts', Buffer.from('removed')], ['assets/icon.png', Buffer.from('icon')]]);
  const after = new Map([['plans/train.plan', Buffer.from('new plan')], ['activities/train.schema.json', Buffer.from('new shape')], ['activities/train.d.ts', Buffer.from('new type')]]);
  for (const reuse of [false, true]) for (const typescript of [false, true]) {
    const next = select(typescript ? after : null, typescript ? before : after, {files:before, envelope:{assets:cards(before)}}, reuse, () => before, cards);
    assert.equal(next.files.get('activities/train.schema.json').toString(), 'new shape');
    assert.equal(next.files.get('plans/train.plan').toString(), 'new plan');
    assert.equal(next.files.get('activities/train.d.ts').toString(), 'new type');
    assert.equal(next.files.get('assets/icon.png').toString(), 'icon');
    assert.equal(next.files.has('activities/removed.d.ts'), false);
    assert.deepEqual(next.assets.map(c => c.name).sort(), ['activities/train.d.ts', 'activities/train.schema.json', 'assets/icon.png', 'plans/train.plan']);
    for (const card of next.assets) assert.equal(card.sha256, createHash('sha256').update(next.files.get(card.name)).digest('hex'));
  }
});

test('native program admission follows each built cohort across web rebuilds and native input changes', () => {
  const directory = mkdtempSync(join(tmpdir(), 'exact-native-program-'));
  const path = resolve(directory, 'native.swift'), missing = resolve(directory, 'optional.swift');
  const hash = bytes => createHash('sha256').update(bytes).digest('hex');
  writeFileSync(path, 'native one');
  const native = {compat: {id: hash('ios'), target: 'aarch64-apple-ios', inputs: {platform: 'ios'}},
    binary: {sha256: hash('native binary one'), inputs: [{path, name: 'native.swift', sha256: hash('native one')}], missing: [missing], directories: []}};
  const web = {compat: {id: hash('web'), inputs: {platform: 'web'}}, binary: {sha256: hash('web one')}};
  const simulator = {...native, compat: {...native.compat, target: 'aarch64-apple-ios-sim'},
    binary: {...native.binary, sha256: hash('simulator'), inputs: [], missing: []}};
  const builds = [web, native];
  let nativeBuilt = false;
  const validation = cacheBuildInputs(pendingBuildInputs);
  const context = {app: {target: directory}, buildEnv: {}, nativePrograms: {}, cacheBuildInputs: () => validation, readBuilds: () => nativeBuilt ? builds : [web],
    compilerContracts: undefined, ...unreached('watchCompilerInputs')}; // the compiler's watches, which are not started here
  const key = `${native.compat.target}/${native.compat.id}`;
  try {
    dev.runIn(dev.between('let builtReceipts=readBuilds(', 'let previousWeb='), context);
    assert.deepEqual(Object.keys(context.nativePrograms), [], 'an unbuilt native cohort has no admitted program');
    nativeBuilt = true;
    runInNewContext('refreshNativePending()', context);
    const admittedPrograms = context.nativePrograms;
    const admitted = admittedPrograms[key];
    assert.equal(admitted, native.binary.sha256, 'an unchanged native cohort has its own program identity');
    builds.push(simulator);
    runInNewContext('refreshNativePending()', context);
    const simulatorKey = `${simulator.compat.target}/${simulator.compat.id}`;
    assert.equal(context.nativePrograms[key], admitted, 'a second target sharing a cohort cannot replace this program');
    assert.equal(context.nativePrograms[simulatorKey], simulator.binary.sha256);
    simulator.binary.missing = [path];
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], admitted, 'a stale receipt for another target cannot refuse this program');
    assert.equal(context.nativePrograms[simulatorKey], null);
    builds.pop();
    web.binary.sha256 = hash('web two');
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], admitted, 'web bytes cannot invalidate native code');
    writeFileSync(path, 'native two');
    validation.invalidate(path);
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], null, 'pending native inputs refuse admission before a native rebuild');
    assert.equal(admittedPrograms[key], admitted, 'published admission maps remain immutable');
    native.binary.inputs[0].sha256 = hash('native two');
    native.binary.sha256 = hash('native binary two');
    runInNewContext('refreshNativePending()', context);
    assert.notEqual(context.nativePrograms[key], admitted, 'a rebuilt binary changes identity even within the same cohort');
    assert.equal(context.nativePrograms[key], native.binary.sha256);
    writeFileSync(missing, 'new optional native input');
    validation.invalidate(missing);
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], null);
    rmSync(missing);
    writeFileSync(path, 'native one');
    native.binary.inputs[0].sha256 = hash('native one');
    native.binary.sha256 = admitted;
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], admitted, 'restoring the admitted native inputs permits the old host again');
  } finally { rmSync(directory, {recursive: true, force: true}); }
}, 20000);

test('native generation validation is cached until input polls or receipts change', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-native-validation-'));
  const path = resolve(directory, 'native.swift');
  const hash = bytes => createHash('sha256').update(bytes).digest('hex');
  writeFileSync(path, 'native one');
  const native = {compat: {id: hash('native'), target: 'aarch64-apple-darwin', inputs: {platform: 'macos'}},
    binary: {sha256: hash('binary'), inputs: [{path, name: 'native.swift', sha256: hash('native one')}], missing: [], directories: []}};
  let validations = 0, watches;
  const quiet = quietWatches();
  const validate = build => { validations++; return pendingBuildInputs(build); };
  const validation = cacheBuildInputs(validate);
  const context = {app: {}, buildEnv: {}, nativePrograms: {}, cacheBuildInputs: () => validation, readBuilds: () => [native], pendingBuildInputs: validate,
    compilerContracts: undefined, ...unreached('watchCompilerInputs')}; // the compiler's watches run in their own context below
  try {
    dev.runIn(dev.between('let builtReceipts=readBuilds(', 'let previousWeb='), context);
    watches = compilerWatches(directory, quiet, {inputs: [path]});
    watches.inputInvalidated = validation.invalidate;
    runInNewContext('refreshNativePending(); refreshNativePending()', context);
    assert.equal(validations, 1, 'unchanged generations and discovery do not rescan binary inputs');
    const before = statSync(path);
    writeFileSync(path, 'native two');
    utimesSync(path, before.atime, before.mtime);
    quiet.tick();
    runInNewContext('refreshNativePending(); refreshNativePending()', context);
    assert.equal(validations, 2, 'ctime invalidates a same-size edit whose mtime was restored, without notifications');
    const key = `${native.compat.target}/${native.compat.id}`;
    assert.equal(context.nativePrograms[key], null);
    native.binary.inputs[0].sha256 = hash('native two');
    native.binary.sha256 = hash('rebuilt');
    runInNewContext('refreshNativePending()', context);
    assert.equal(context.nativePrograms[key], native.binary.sha256, 'a new receipt validates its actual inputs');
    assert.equal(validations, 3);
    const replacement = resolve(directory, 'replacement.swift');
    writeFileSync(replacement, 'native one');
    utimesSync(replacement, before.atime, before.mtime);
    renameSync(replacement, path); quiet.tick();
    runInNewContext('refreshNativePending()', context);
    assert.equal(validations, 4, 'an atomic replacement invalidates the file identity');
    assert.equal(context.nativePrograms[key], null);
    watches.close(); quiet.tick(); quiet.closed();
  } finally { watches?.close(); rmSync(directory, {recursive: true, force: true}); }
});

test('native resource polls invalidate cached admission without filesystem notifications', () => {
  for (const platform of ['macos', 'ios']) {
    const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-native-resources-'));
    const root = resolve(directory, 'seed'), nested = resolve(root, '.private'), empty = resolve(root, 'empty');
    const leaf = resolve(nested, 'value.txt'), link = resolve(root, 'link');
    const quiet = quietWatches();
    let watches, validations = 0;
    try {
      mkdirSync(nested, {recursive: true}); mkdirSync(empty); writeFileSync(leaf, 'one');
      if (platform === 'macos') symlinkSync('.private/value.txt', link);
      const app = {dir: directory, platform, manifest: {host: {[platform]: {resources: [{from: 'seed', to: 'Resources/Seed'}]}}}};
      const build = {compat: {id: platform, target: platform, inputs: {platform}},
        binary: {sha256: 'binary', inputs: [], missing: [], directories: [], nativeResourceApp: app,
          metadata: {nativeResources: nativeResourceInventory(app, null, platform)}}};
      const validation = cacheBuildInputs(value => { validations++; return pendingBuildInputs(value); });
      watches = compilerWatches(directory, quiet, {directories: [nested]});
      watches.builtReceipts = [build];
      runInNewContext('watchCompilerInputs()', watches);
      watches.inputInvalidated = validation.invalidate;
      assert.deepEqual(validation.pending(build), []);
      assert.deepEqual(validation.pending(build), []);
      assert.equal(validations, 1, 'unchanged resource inventories remain cached');
      const check = (edit, changed) => {
        edit(); quiet.tick();
        const expected = changed ? [`host.${platform}.resources`] : [];
        assert.deepEqual(pendingBuildInputs(build), expected, 'the uncached inventory sees the edit');
        assert.deepEqual(validation.pending(build), expected, 'polls invalidate resource dependencies');
      };
      const before = statSync(leaf);
      check(() => { writeFileSync(leaf, 'two'); utimesSync(leaf, before.atime, before.mtime); }, true);
      check(() => writeFileSync(leaf, 'one'), false);
      const added = resolve(nested, '.new.txt');
      check(() => writeFileSync(added, 'new'), true);
      check(() => unlinkSync(added), false);
      for (const path of [leaf, nested]) {
        const mode = statSync(path).mode & 0o777;
        check(() => chmodSync(path, mode ^ 0o040), true);
        check(() => chmodSync(path, mode), false);
      }
      if (platform === 'macos') {
        check(() => { unlinkSync(link); symlinkSync('./.private/value.txt', link); }, true);
        check(() => { unlinkSync(link); symlinkSync('.private/value.txt', link); }, false);
      }
      check(() => rmSync(empty, {recursive: true}), true);
      check(() => mkdirSync(empty), false);
      watches.close(); quiet.tick(); quiet.closed();
    } finally { watches?.close(); rmSync(directory, {recursive: true, force: true}); }
  }
});

test('native receipt directories and missing inputs under skipped trees invalidate cached admission', () => {
  const directory = mkdtempSync(resolve(import.meta.dir, '../../../dev-native-skipped-'));
  const packageDir = resolve(directory, 'node_modules/native-package/src');
  const missing = resolve(directory, 'node_modules/absent/index.ts'), optional = resolve(directory, 'node_modules/optional/mod.ts');
  const quiet = quietWatches();
  let watches;
  try {
    mkdirSync(packageDir, {recursive: true}); writeFileSync(resolve(packageDir, 'lib.rs'), 'one');
    const build = {compat: {id: 'cohort', target: 'aarch64-apple-darwin', inputs: {platform: 'macos'}},
      binary: {sha256: 'binary', inputs: [], links: [], missing: [missing], directories: [{path: packageDir, names: directoryInputNames(packageDir)}]},
      optionalInputs: [optional]};
    const validation = cacheBuildInputs(pendingBuildInputs);
    const skipped = new RegExp(dev.match(/^const skipped = \/(.*)\/;$/m)[1]);
    watches = compilerWatches(directory, quiet, {builds: [build], skipped});
    watches.inputInvalidated = validation.invalidate;
    assert.deepEqual(validation.pending(build), []);
    const check = (edit, label) => {
      edit(); quiet.tick();
      assert.notDeepEqual(pendingBuildInputs(build), [], `the uncached receipt check sees ${label}`);
      assert.deepEqual(validation.pending(build), pendingBuildInputs(build), `polls invalidate the cache for ${label}`);
      assert.deepEqual(watches.builds, [], `${label} under a skipped tree does not rebuild the web host`);
    };
    check(() => writeFileSync(resolve(packageDir, 'added.rs'), 'new'), 'a directory addition');
    rmSync(resolve(packageDir, 'added.rs')); quiet.tick();
    assert.deepEqual(validation.pending(build), []);
    check(() => { mkdirSync(resolve(missing, '..'), {recursive: true}); writeFileSync(missing, 'found'); }, 'a missing input appearing');
    rmSync(resolve(missing, '..'), {recursive: true}); quiet.tick();
    assert.deepEqual(validation.pending(build), []);
    check(() => { mkdirSync(resolve(optional, '..'), {recursive: true}); writeFileSync(optional, 'found'); }, 'an optional input appearing');
    watches.close(); quiet.tick(); quiet.closed();
  } finally { watches?.close(); rmSync(directory, {recursive: true, force: true}); }
});

test("a resident dev loop admits the native receipts `exact mac` writes to the app's usual bake folder", () => {
  const root = mkdtempSync(resolve(tmpdir(), 'exact-dev-builds-'));
  try {
    const app = { dir: root, target: resolve(root, 'target'), id: 'dev.example' };
    const receipt = (platform, target, sha) => ({ version: 1, compat: { id: sha, target, inputs: { app: app.id, platform } }, binary: { sha256: sha } });
    const write = (dir, r) => { mkdirSync(dir, { recursive: true }); writeFileSync(resolve(dir, `${r.compat.inputs.platform}-${r.compat.target}.build.json`), JSON.stringify(r)); };
    const usual = bakeOutput(app, {});
    const own = resolve(root, 'resident-bake');
    write(usual, receipt('macos', 'aarch64-apple-darwin', 'mac'));
    write(usual, receipt('web', 'wasm32-unknown-unknown', 'usual-web'));
    write(own, receipt('web', 'wasm32-unknown-unknown', 'resident-web'));
    const names = (rs) => rs.map((r) => `${r.compat.inputs.platform}:${r.binary.sha256}`).sort();
    // Its own web build, not the usual folder's; the Mac build from the usual folder.
    assert.deepEqual(names(readDevBuilds(app, { EXACT_BAKE_OUTPUT: own })), ['macos:mac', 'web:resident-web']);
    // Its own native receipt wins over the usual folder's for the same target.
    write(own, receipt('macos', 'aarch64-apple-darwin', 'resident-mac'));
    assert.deepEqual(names(readDevBuilds(app, { EXACT_BAKE_OUTPUT: own })), ['macos:resident-mac', 'web:resident-web']);
    // Without its own folder, the usual one alone.
    assert.deepEqual(names(readDevBuilds(app, {})), ['macos:mac', 'web:usual-web']);
  } finally { rmSync(root, { recursive: true, force: true }); }
});
