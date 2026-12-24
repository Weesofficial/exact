// LLP 1016.004: a resource over a `live` source asks again on its own, unseen until an
// answer differs.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {login, session} from './auth-cookie/login.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture=join(import.meta.dir,'fixtures/live-reads');
let browser,root,shared,signedIn=login('alice'),checked=Promise.resolve();
beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-live-reads-'));
  shared=publish(fixture,'shared');
  browser=await suiteBrowser();
},60000);
afterAll(async()=>{
  await browser?.close();
  shared?.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

function publish(app,name,...flags){
  const out=join(root,name);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',app,...flags,'--out',out,'--json']);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const serve=staticPublication(out);
  return Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname}=new URL(request.url);
    if(pathname==='/auth/session'){
      await checked;
      return session(signedIn);
    }
    const {found}=await serve(pathname);
    const type=pathname.endsWith('.js')?'text/javascript':'text/html; charset=utf-8';
    return new Response(found.body,{headers:{'Content-Type':type}});
  }});
}

// Every request waits for the test to answer it. The page's clock moves only with `wait`.
async function open(body,server=shared){
  const page=await browser.newPage(),errors=[],asked=[];
  page.setDefaultTimeout(4000);
  page.on('pageerror',error=>errors.push(error.message));
  await page.clock.install({time:0});
  await page.clock.pauseAt(1000);
  await page.route(/rooms\.example|\/api\//,route=>{
    const request=route.request();
    if(request.method()==='OPTIONS')return route.fulfill({status:204,headers:cors});
    asked.push({path:new URL(request.url()).pathname,body:request.postData(),token:request.headers().authorization,route});
  });
  await page.route(/static\.example/,route=>route.fulfill({status:404,headers:cors}));
  const app={page,asked,
    async next(n){
      for(let i=0;i<400&&asked.length<=n;i++)await Bun.sleep(5);
      expect(asked.length,'requests').toBe(n+1);
      return asked[n];
    },
    answer:(n,title,status=200)=>app.reply(n,JSON.stringify({title}),status),
    async reply(n,body,status=200){
      for(let i=0;i<400&&asked.length<=n;i++)await Bun.sleep(5);
      const {route}=asked[n];
      const landed=Promise.any(['requestfinished','requestfailed'].map(event=>
        page.waitForEvent(event,request=>request===route.request())));
      await route.fulfill({status,headers:{...cors,'Exact-Login':signedIn.generation},contentType:'application/json',body});
      await landed;
      await settle(page);
    },
    // Answer a request the page has cancelled.
    async stale(n){
      const body='{"title":"stale"}';
      await asked[n].route.fulfill({headers:cors,contentType:'application/json',body}).catch(()=>{});
      await settle(page);
    },
    async cut(n){
      await (await app.next(n)).route.abort('connectionreset');
      await settle(page);
    },
    // The next ask leaves after `ms` and not sooner.
    async wait(ms){
      const before=asked.length;
      await page.clock.runFor(ms-1);
      await settle(page);
      expect(asked.length,'asked before '+ms+' ms').toBe(before);
      await page.clock.runFor(1);
      await app.next(before);
    },
    async quiet(ms){
      const before=asked.length;
      await page.clock.runFor(ms);
      await settle(page);
      expect(asked.length,'asked within '+ms+' ms').toBe(before);
    },
    async show(want){
      for(const [id,text] of Object.entries(want))expect(await page.getByTestId(id).textContent(),id).toBe(text);
    },
    click:name=>page.getByRole('button',{name,exact:true}).click(),
    hide:hidden=>page.evaluate(hidden=>{
      Object.defineProperty(document,'hidden',{configurable:true,value:hidden});
      document.dispatchEvent(new Event('visibilitychange'));
    },hidden),
  };
  try{
    await page.goto(server.url.href,{waitUntil:'domcontentloaded'});
    await body(app);
    expect(errors).toEqual([]);
  }finally{
    await page.close();
  }
}
const cors={'Access-Control-Allow-Origin':'*','Access-Control-Allow-Headers':'*'};
// The reply's stream, its decode and the turn run in tasks the page's clock does not hold.
async function settle(page){
  for(let i=0;i<3;i++)await page.evaluate(()=>new Promise(done=>{
    const {port1,port2}=new MessageChannel();
    port1.onmessage=done;
    port2.postMessage(0);
  }));
  await Bun.sleep(20);
}
// Count what the page draws from here on. A turn that changes nothing still reads attributes.
const watch=page=>page.evaluate(()=>{
  window.drawn=window.read=0;
  const read=Element.prototype.getAttribute;
  Element.prototype.getAttribute=function(name){window.read++;return read.call(this,name);};
  new MutationObserver(rows=>window.drawn+=rows.length)
    .observe(document.body,{subtree:true,childList:true,attributes:true,characterData:true});
});

test('an unchanged answer draws nothing and a changed one appears without pending',()=>open(async app=>{
  await app.show({title:'loading',pending:'pending'});
  await app.answer(0,'one');
  await app.show({title:'one',pending:'still'});
  await watch(app.page);
  await app.wait(1000);
  expect(app.asked[1].body).toBe(app.asked[0].body);
  await app.show({title:'one',pending:'still'});
  await app.answer(1,'one');
  await app.wait(1000);
  await app.reply(2,'{ "title" : "one" }');
  expect(await app.page.evaluate(()=>[window.read,window.drawn])).toEqual([0,0]);
  await app.wait(1000);
  await app.answer(3,'two');
  await app.show({title:'two',pending:'still'});
  expect(await app.page.evaluate(()=>window.drawn)).toBe(1);
  await app.wait(250);
}),30000);

test('an answer older than a write never shows',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.click('Note');
  expect((await app.next(2)).path).toBe('/rename');
  await app.stale(1);
  await app.show({title:'one'});
  await app.answer(2,'noted');
  await app.answer(3,'noted');
  await app.show({title:'noted',pending:'still'});
  // The same holds for a read the screen waits for.
  await app.click('Refresh');
  await app.next(4);
  await app.show({pending:'pending'});
  await app.click('Rename');
  await app.next(5);
  await app.answer(5,'mine');
  await app.next(6);
  await app.stale(4);
  await app.show({title:'noted',pending:'pending'});
  await app.answer(6,'mine');
  await app.show({title:'mine',pending:'still'});
  await app.wait(1000);
}),30000);

test('a write that names no read replaces the first load too',()=>open(async app=>{
  await app.next(0);
  await app.click('Note');
  await app.answer(1,'noted');
  await app.next(2);
  await app.stale(0);
  await app.show({title:'loading',pending:'pending'});
  await app.answer(2,'noted');
  await app.show({title:'noted',pending:'still'});
}),30000);

test('new arguments, a new token and leaving the page each end the old ask',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.click('Other room');
  expect(JSON.parse((await app.next(2)).body).id).toBe('two');
  await app.stale(1);
  await app.show({title:'one',pending:'pending'});
  await app.answer(2,'two');
  await app.wait(1000);
  await app.click('New token');
  expect((await app.next(4)).token).toBe('Bearer second');
  await app.stale(3);
  await app.show({title:'two'});
  await app.answer(4,'three');
  await app.show({title:'three'});
  await app.click('Toggle');
  expect((await app.next(5)).path).toBe('/peek');
  await app.answer(5,'glance');
  await app.show({peek:'glance'});
  await app.click('Toggle');
  await app.wait(1000);
  expect(app.asked[6].path).toBe('/room');
  await app.quiet(5000);
}),30000);

test('a failure that may pass backs off, shows at the second in a row and clears',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'',503);
  await app.show({title:'one',failed:'fine'});
  await app.wait(1000);
  await app.cut(2);
  await app.show({title:'one',failed:'failed',pending:'still'});
  await app.wait(2000);
  await app.answer(3,'',429);
  await app.wait(4000);
  await app.answer(4,'',408);
  await app.wait(8000);
  await app.reply(5,'{}');
  await app.wait(16000);
  await app.cut(6);
  await app.wait(30000);
  await app.answer(7,'one');
  await app.show({title:'one',failed:'fine'});
  await app.wait(1000);
  await app.cut(8);
  await app.show({failed:'fine'});
  await app.wait(1000);
}),30000);

test('a refusal stops the asks until something asks again',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'',403);
  await app.show({title:'one',failed:'failed'});
  await app.quiet(60000);
  await app.hide(true);
  await app.hide(false);
  await app.quiet(1000);
  await app.click('Refresh');
  await app.answer(2,'two');
  await app.show({title:'two',failed:'fine'});
  await app.wait(1000);
}),30000);

test('a hidden page stops asking and asks at once on its return',()=>open(async app=>{
  await app.answer(0,'one');
  await app.hide(true);
  await app.quiet(60000);
  await app.hide(false);
  await app.next(1);
  await app.hide(true);
  await app.hide(false);
  await app.next(2);
  await app.stale(1);
  await app.show({title:'one'});
  await app.answer(2,'two');
  await app.show({title:'two'});
}),30000);

// The page keeps an ask that is out while it hides, and reads its answer as any other.
test('an answer that arrives on a hidden page counts',()=>open(async app=>{
  await app.answer(0,'one');
  await watch(app.page);
  await app.wait(1000);
  await app.hide(true);
  await app.answer(1,'one');
  expect(await app.page.evaluate(()=>[window.read,window.drawn])).toEqual([0,0]);
  await app.hide(false);
  await app.next(2);
  await app.hide(true);
  await app.answer(2,'',503);
  await app.show({title:'one',failed:'fine'});
  await app.hide(false);
  await app.next(3);
  await app.hide(true);
  await app.answer(3,'',403);
  await app.show({failed:'failed'});
  await app.hide(false);
  await app.quiet(60000);
}),30000);

test('a write that waits behind another cancels no ask of its own making',()=>open(async app=>{
  await app.answer(0,'one');
  await app.click('Queue');
  await app.click('Queue');
  await app.answer(1,'first');
  expect((await app.next(2)).path).toBe('/rename');
  await app.answer(2,'second');
  expect((await app.next(3)).path).toBe('/room');
}),30000);

test('an answer the page cannot show backs off',()=>open(async app=>{
  await app.answer(0,'one');
  await app.wait(1000);
  await app.answer(1,'x'.repeat(40));
  await app.show({title:'one',failed:'failed'});
  await app.wait(1000);
  await app.answer(2,'x'.repeat(40));
  await app.wait(2000);
  await app.answer(3,'two');
  await app.show({title:'two',failed:'fine'});
}),30000);

// Each form of page has its own request runtime.
const scalar=`source peek() -> string:
  url "https://rooms.example/peek"
  pointer "/title"
  live
component App:
  resource feed = peek() else empty()
  view:
    text feed testId="title"
`;
const routed='routes nav:\n  home "/" render=build\n  other "/other" render=build\n'+
  scalar.replace('peek() else','peek() when top(nav).name == "home" else');
const account=`type Account = { state: string, subject: string, error: string }
source peek() -> string:
  origin serving
  url "/api/peek"
  pointer "/title"
  live
component App:
  resource account = exactAccount() as shape Account
  resource feed = peek() when account.state == "signed-in" else empty()
  view:
    column:
      text feed testId="title"
      text account.subject testId="subject"
`;
// A paged or repeated resource beside the live one changes how the page builds its request.
const beside=(rows,view)=>`type Feed = { title: string }
type Items = { rows: string[], next: string? }
source peek(id: string) -> Feed:
  url "https://rooms.example/peek/{id}"
  live
source items(after: string?) -> Items:
  url "https://static.example/items"
  method "POST"
  body json
source item(id: string) -> Feed:
  url "https://static.example/item/{id}"
component App:
  state id = "one"
  resource feed = peek(id) as shape Feed else empty(title="")
${rows}  view:
    column:
      text feed.title testId="title"
${view}`;
const pagesOf=`  resource list = items(cursor)
    pages cursor: string
    next page => page.next
    limit 4
`;
const paged=beside(pagesOf,'      text `${list.length}`\n');
const both=beside(pagesOf+'  resource one = item(u) for u in ["a", "b"] as shape Feed\n',
  '      text `${list.length} ${one.length}`\n');
// This read is asked for whoever is signed in, so the login check holds it.
const unguarded=account.replace(' when account.state == "signed-in" else',' else');
const {auth}=JSON.parse(readFileSync(join(import.meta.dir,'auth-cookie/app.json'),'utf8'));
for(const [name,source] of Object.entries({scalar,routed,account,unguarded,paged,both}))for(const dev of [false,true]){
  test(name+' page, dev='+dev,async()=>{
    const app=join(root,name+dev);
    mkdirSync(app);
    writeFileSync(join(app,'app.contract'),source);
    const manifest={name:'Peek',app:{id:'dev.exact.peek',name:'Peek'},...source.includes('exactAccount')?{auth}:{}};
    writeFileSync(join(app,'app.json'),JSON.stringify(manifest));
    const server=publish(app,name+dev+'-site',...dev?['--dev']:[]);
    try{
      await open(async app=>{
        await app.answer(0,'one');
        await app.show({title:'one'});
        await app.wait(1000);
        expect(app.asked[1].path).toBe(app.asked[0].path);
        await app.answer(1,'two');
        await app.show({title:'two'});
        await app.wait(250);
        await app.answer(2,'two');
        await app.wait(1000);
        if(!source.includes('exactAccount'))return;
        // The login changes while an ask is out, and the check of the new one takes a while.
        const held=Promise.withResolvers();
        checked=held.promise;
        signedIn=login('bob');
        await app.answer(3,'two',409);
        await app.hide(true);
        await app.hide(false);
        await app.quiet(3000);
        await app.show({title:'',subject:''});
        held.resolve();
        await app.next(4);
        await app.show({title:'',subject:'bob'});
        await app.answer(4,'three');
        await app.show({title:'three'});
        await app.wait(1000);
      },server);
    }finally{
      server.stop(true);
    }
  },30000);
}
