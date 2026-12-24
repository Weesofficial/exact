import assert from 'node:assert/strict';
import {reference,observe,painted,lifecycle} from './routes-visible.mjs';
import {mkdtempSync,readFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {siteFor} from './routes-browser.mjs';
import {compareFrame,comparisons,at} from './comparison.mjs';
import {fixtureReady} from './support/browser.mjs';
import {routeScripts} from './support/route-scripts.mjs';
import disagreements from './routes-disagreements.json';
// One list of awaited disagreements; each consumer reads the rows of its subject and flags its stale ones.
// Chrome measures history from the entry, so a row may name the fields Chrome sees as `chrome`.
export const listed=subject=>disagreements.filter(row=>row.subject===subject);
// LLP 1172.011 E3: a pattern's document answers 200 for every URL it matches, even one the page then refuses.
export const served=entry=>entry.status===404?404:200;
export const openingAddress=(url,raw)=>url+new URL(raw,'https://routes.invalid').hash;
export const history=(entry,steps)=>[entry,...steps.map(s=>[s.op,s.url??s.ticket??s.id??s.value??s.by].filter(v=>v!==undefined).join(' '))].join(' · ');

export const seeds=Object.freeze({'late-reply-applied':'return-A-old-first','back-does-not-cancel':'back-cancel','raw-url-entry':'plus','refused-address':'refused-live','double-back':'double-back','stateless-script':'stateless'});
export function visitSeedRefusal(error,witness,{step,stack},profile){
  if(!error.comparison || error.checkpoint!==step)return false;
  if(stack){
    if(!error.fields.split(',').includes('visits'))return false;
    const addresses=frame=>frame.visits.map(([,url])=>url);
    assert.notDeepEqual(addresses(error.actual),addresses(error.expected));
  }else if(error.fields!=='visit,visits')return false;
  const movement=witness.steps[step-1].op;
  assert.ok(movement==='back'||movement==='forward');
  console.info(`${profile} seed refused: ${witness.name} ${movement}, ${error.reason}; visit ${error.actual.visit}, expected ${error.expected.visit}; visits ${JSON.stringify(error.actual.visits)}`);
  return true;
}
export function valueSeedRefusal(error,name,{step,field},profile){
  if(!error.comparison||error.checkpoint!==step||error.fields!==field)return false;
  console.info(`${profile} seed refused: ${name}, ${error.reason}; ${JSON.stringify(error.actual[field])}, expected ${JSON.stringify(error.expected[field])}`);
  return true;
}
export function documentFor(table,raw) {
  const path=raw.split(/[?#]/)[0];
  const exact=table.find(row=>row.url===raw);if(exact)return exact;
  const samePath=(a,b)=>{try{return JSON.stringify(a.split('/').map(decodeURIComponent))===JSON.stringify(b.split('/').map(decodeURIComponent));}catch{return false;}};
  const known=table.find(row=>row.head_path&&samePath(row.url,path));if(known)return known;
  const redirect=table.find(row=>row.redirect&&row.pattern===raw);if(redirect)return redirect;
  const query=raw.includes('?')?raw.slice(raw.indexOf('?')).split('#')[0]:'';
  for(const row of table) {
    if(!row.redirect||!row.pattern)continue;
    let a;try{a=path.split('/').map(decodeURIComponent);}catch{continue;}const b=row.pattern.split('/');
    if(a.length===b.length&&b.every((s,i)=>s.startsWith(':')?!!a[i]:s===a[i])) {
      const bound=new Map();
      b.forEach((s,i)=>{if(s.startsWith(':'))bound.set(s.slice(1),a[i]);});
      const map=new Map((row.param_map||'').split(',').filter(Boolean).map(p=>p.split('=')));
      const target=row.redirect.split('/').map(s=>s.startsWith(':')?encodeURIComponent(bound.get(map.get(s.slice(1))??s.slice(1))??''):s).join('/');
      return {...row,redirect:target+query};
    }
  }
  for(const row of table) {
    if(row.notfound||row.url)continue;
    let a;try{a=path.split('/').map(decodeURIComponent);}catch{continue;}const b=row.pattern.split('/');
    if(a.length===b.length&&b.every((s,i)=>s.startsWith(':')?!!a[i]:s===a[i]))return row;
  }
  return table.find(row=>row.notfound)??{document:'404.html',status:404};
}
export function publication(site,select=documentFor,mutate) {
  const scripts=routeScripts();
  const table=JSON.parse(readFileSync(join(site,'routes.json'))),received=[],held=new Map(),closed=[],documents=[];let epoch=0;
  const handler=(req,res)=>{
    if(req.url.startsWith('/regions/')){
      const body=scripts.bytes(site,req.url.split('?',1)[0]);
      res.statusCode=body===undefined?404:200;
      res.setHeader('Content-Type','text/javascript');
      res.end(body);
      return;
    }
    if(req.url==='/__outside'){res.setHeader('Content-Type','text/html');res.end('<!doctype html><title>Outside</title><body>Outside');return;}
    if(req.url.startsWith('/__work/')) {
      const ticket=Number(req.url.split('/')[2]),chunks=[],issued=epoch;
      req.on('data',b=>chunks.push(b));req.on('end',()=>{received.push({ticket,method:req.method,body:Buffer.concat(chunks).toString(),headers:Object.entries(req.headers).filter(([k])=>['accept','content-type'].includes(k))});held.set(ticket,res);});
      res.on('close',()=>{if(!res.writableEnded&&issued===epoch)closed.push(ticket);});return;
    }
    epoch++;received.length=0;closed.length=0;held.clear();
    const row=select(table,req.url);res.statusCode=row.status??200;documents.push({url:req.url,status:res.statusCode});
    if(row.redirect){res.setHeader('Location',row.redirect);res.end();return;}
    res.setHeader('Content-Type','text/html');
    const html=readFileSync(join(site,row.document),'utf8');
    res.end(scripts.edit(site,html,mutate));
  };
  return {handler,received,closed,documents,reply(step,expected){const res=held.get(step.ticket);if(!res||res.destroyed)return;const w=expected.requests.find(w=>w.ticket===step.ticket),id=w.url.split('/').at(-1);res.statusCode=step.status??200;res.end(JSON.stringify(step.body??(id==='notes'?[{id:1,title:'One'},{id:2,title:'Two'}]:{id:/^[12]$/.test(id)?Number(id):id,title:'Answer '+step.ticket})));}};
}
function recordFetches(page) {
  return page.call('Page.addScriptToEvaluateOnNewDocument',{source:`(()=>{const native=fetch;self.routeFetches=[];self.fetch=(url,options)=>{routeFetches.push({url,method:options.method,body:options.body||'',headers:options.headers,cache:options.cache,redirect:options.redirect,credentials:options.credentials});if(String(url).startsWith('https://')){self.requestNumber=(self.requestNumber||0)+1;url='/__work/'+self.requestNumber;}return native(url,options)}})()`});
}
async function settle(page){await page.evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))');}
async function mouse(page,selector,{button='left',modifiers=0}={}) {
  const point=await page.evaluate(`(()=>{const n=document.querySelector(${JSON.stringify(selector)});if(!n)throw Error('missing '+${JSON.stringify(selector)});n.scrollIntoView({block:'nearest'});const r=n.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()`);
  for(const type of ['mousePressed','mouseReleased'])await page.call('Input.dispatchMouseEvent',{type,...point,button,modifiers,clickCount:1});
}
async function snapshot(page) {
  return page.evaluate(`(()=>{const hook=document.body.routeCheck;if(!hook)throw Error('emitted router check hook missing');const f=hook.frame(),find=id=>[...document.querySelectorAll('[data-testid='+id+']')].find(n=>!n.closest('[inert]'));for(const key of ['heading','pending','failed','count'])f[key]=find(key)?.textContent??'';f.value=find('title')?.value??'';if(document.querySelector('main')){f.list=[1,2].map(id=>find('title-'+id)?.textContent??'');f.error=find('error')?.textContent??'';}f.title=document.title;f.address=location.pathname+location.search;const screen=document.querySelector('[data-testid=heading]');f.visible=screen?.textContent==='About'?'about':location.pathname.startsWith('/items/')?'item':location.pathname.startsWith('/notes/')?'note':'home';return f})()`);
}
async function movement(page,s,server,expected,base) {
  if(s.op==='reload')await page.reload();
  else if(s.op==='reply'){
    if(s.status===0||expected.cancelled.includes(s.ticket)||expected.deliveries.filter(d=>d.ticket===s.ticket).length>1)await page.evaluate(`document.body.routeCheck.reply(${s.ticket},${JSON.stringify(replyFor(s,expected))})`);
    else {server.reply(s,expected);await page.evaluate(`document.body.routeCheck.wait(${s.ticket})`);}
  }
  else if(s.op==='back'||s.op==='forward'){const h=await page.call('Page.getNavigationHistory'),index=h.currentIndex+(s.op==='back'?-(s.by??1):1);if(index>=base&&h.entries[index])await page.call('Page.navigateToHistoryEntry',{entryId:h.entries[index].id});}
  else if(s.op==='cancelPrerequisite')await page.evaluate("document.querySelector('[data-testid=cancelPrerequisite]').click()");
  else if(['increment','save','refresh','next','replace','refused'].includes(s.op)&&!s.url)await mouse(page,`[data-testid=${s.op}]`);
  else if(s.op==='edit')await page.evaluate(`(()=>{const n=[...document.querySelectorAll('[data-testid=title]')].find(n=>!n.closest('[inert]'));if(n){n.value=${JSON.stringify(s.value)};n.dispatchEvent(new InputEvent('input',{bubbles:true}));}})()`);
  else if(s.op==='quiet'){}
  else if(s.op==='press')await mouse(page,`[data-testid=${s.id}]`);
  else if(s.op==='push'&&expected.list)await page.evaluate(`document.body.routeCheck.move('push',${JSON.stringify(s.url)})`);
  else if(s.op==='open'&&expected.list)await page.evaluate(`document.body.routeCheck.open(${JSON.stringify(s.url)})`);
  else if(s.url){await page.evaluate(`(()=>{const n=document.querySelector('[data-testid=destination]');n.value=${JSON.stringify(s.url)};n.dispatchEvent(new InputEvent('input',{bubbles:true}));})()`);await mouse(page,`[data-testid=${s.op==='replace'?'replaceTo':s.op}]`);}
  else if(s.op==='land')await page.evaluate('document.body.exact.land()');
  else throw Error('unsupported route movement '+s.op);
  await settle(page);
}
async function compareDom(payload,site,tab,checkValues=false){
  const server=publication(site);
  return siteFor(server.handler,async origin=>{
    const page=await tab();try{
      await recordFetches(page);
      await page.navigate(origin+payload.scenario.entry);await settle(page);
      const base=(await page.call('Page.getNavigationHistory')).currentIndex;
      for(const [i,frame] of payload.expected.entries()){
        if(i)await movement(page,payload.steps[i-1],server,frame,base);
        // The first document can paint before its route script restores a field.
        if(!i||payload.steps[i-1].op==='reload')await fixtureReady(page,payload.name,'!document.body.exactLaunchScript');
        const address='location.pathname+location.search';
        const actual=checkValues?await page.evaluate(`(()=>{
          const find=id=>[...document.querySelectorAll('[data-testid='+id+']')].find(n=>!n.closest('[inert]'));
          return {address:${address},count:find('count')?.textContent??'',value:find('title')?.value??''};
        })()`):await page.evaluate(`(()=>{
          const visits=navigation.currentEntry.getState().router.stack.map(v=>[v[0],v[2]]);
          return {visit:visits.at(-1)[0],visits,address:${address},
            url:document.querySelector('[data-testid=url]').textContent};
        })()`);
        assert.deepEqual(page.errors(),[],'page exception');
        const expected=checkValues?{address:frame.url,count:frame.count,value:frame.value}
          :{visit:frame.visit,visits:frame.visits,address:frame.url,url:frame.url};
        try{compareFrame(actual,expected,
          `${payload.name} DOM step ${i}`);}catch(error){throw at(i,error);}
      }
      return payload.expected.length;
    }finally{await page.close();}
  });
}
export async function comparePublication(payload,site,tab) {
  if(payload.valueWitness)return compareDom(payload,site,tab,true);
  return reference(tab,ref=>compareWithReference(payload,site,tab,ref));
}
async function compareWithReference(payload,site,tab,ref) {
  assert.ok(!payload.unavailable,`reference unavailable: ${payload.unavailable}`);
  const server=publication(site);
  return siteFor(server.handler,async origin=>{
    const page=await tab();try {
      await recordFetches(page);
      await page.navigate(origin+payload.scenario.entry);await settle(page);
      compareFrame(server.documents.at(-1).status,served(payload.entry),payload.name+' document status','document status');
      if(payload.entry.refusal?.reason==='UnknownRoute'){compareFrame({scripts:await page.evaluate('document.scripts.length')},{scripts:0},payload.name+' stateless document','script');return 1;}
      if(payload.entry.refusal){const actual=await page.evaluate('document.body.routeCheck?.entry');compareFrame(actual,payload.entry,payload.name+' entry refusal','entry');return 1;}
      const base=(await page.call('Page.getNavigationHistory')).currentIndex-payload.expected[0].historyPosition;let frames=0;const differences=[];let engineError;
      for(let i=0;i<payload.expected.length;i++)try{
        const expected=payload.expected[i];if(i)await movement(page,payload.steps[i-1],server,expected,base);
        const h=await page.call('Page.getNavigationHistory');
        const actual=await snapshot(page);actual.painted=await page.evaluate(painted);actual.historyPosition=h.currentIndex-base;actual.historyEntries=h.entries.length-base;const keys=Object.keys(expected).filter(k=>!['plain','painted'].includes(k));
        try{compareFrame(Object.fromEntries(keys.map(k=>[k,actual[k]])),Object.fromEntries(keys.map(k=>[k,expected[k]])),`${payload.name} emitted step ${i}`);
        compareFrame(actual.address,expected.url,`${payload.name} address ${i}`,'address');
        const address=i?expected.url:openingAddress(expected.url,payload.scenario.entry);
        compareFrame(h.entries[h.currentIndex].url,origin+address,`${payload.name} native URL ${i}`,'address');
        assert.ok(h.currentIndex>=base,`${payload.name} history leaves publication`);
        const wanted=expected.requests;
        await page.evaluate('Promise.allSettled([])');
        for(let n=0;(server.received.length<wanted.length||new Set([...server.closed,...page.aborts()]).size<expected.cancelled.length)&&n<100;n++)await Bun.sleep(5);
        compareFrame(server.received.map(({ticket,method,body})=>({ticket,method,body})),wanted.map(({ticket,method,body})=>({ticket,method,body})),`${payload.name} server received ${i}`,'requests sent');
        compareFrame([...new Set([...server.closed,...page.aborts()])].sort((a,b)=>a-b),expected.cancelled,`${payload.name} carrier aborts ${i}`,'requests aborted');
        compareFrame(await page.evaluate('routeFetches'),wanted.map(w=>({url:w.url,method:w.method,body:w.body,headers:w.headers,cache:w.method==='GET'?(w.forced?'reload':'default'):undefined,redirect:'error',credentials:'omit'})),`${payload.name} carrier options ${i}`,'requests sent');
        }catch(error){if(!error.comparison)throw error;engineError??=at(i,error);differences.push({step:i,kind:'engine',fields:error.fields,actual:error.actual,expected:error.expected});}
        assert.deepEqual(page.errors(),[],'page exception');await observe(page,ref,payload,i,differences,mouse);frames++;
      }catch(error){throw at(i,error);}
      if(differences.length)console.info(JSON.stringify({appearance:payload.name,coordinates:history(payload.scenario.entry,payload.steps),differences}));
      if(engineError)throw engineError;compareFrame(differences,[],payload.name+' presentation','presentation');return frames;
    }finally{await page.close();}
  });
}
export function emittedTests({test,tab}) {
  if(process.env.EXACT_NOTES_RELEASE)test('routes emitted Notes release saves only owned titles',async()=>{
    for(const loaded of [false,true]){
      const server=publication(process.env.EXACT_NOTES_RELEASE);
      const detail=Promise.withResolvers(),patch=Promise.withResolvers();
      await siteFor((req,res)=>{
        server.handler(req,res);
        if(req.url==='/__work/2')req.once('end',detail.resolve);
        if(req.method==='PATCH')req.once('end',patch.resolve);
      },async origin=>{
        const page=await tab();
        try{
          await recordFetches(page);
          await page.navigate(origin+'/notes/1');
          await detail.promise;
          const input='document.querySelector("[data-testid=title]")';
          const writes=()=>page.evaluate("routeFetches.filter(r=>r.method==='PATCH').map(r=>[r.url,JSON.parse(r.body)])");
          const url='https://notes.example/notes/1';
          if(loaded){
            server.reply({ticket:2,body:{id:1,title:'Original'}},{requests:[{ticket:2,url}]});
            await fixtureReady(page,'loaded note',input+".value==='Original'");
          }else{
            await mouse(page,'[data-testid=save]');
            await settle(page);
            assert.deepEqual(await writes(),[],'unloaded, unedited note');
            await page.evaluate(input+'.focus()');
            await page.call('Input.insertText',{text:'A draft'});
            await page.evaluate(input+'.select()');
            for(const type of ['keyDown','keyUp'])
              await page.call('Input.dispatchKeyEvent',{type,key:'Backspace',code:'Backspace',windowsVirtualKeyCode:8});
            assert.equal(await page.evaluate(input+'.value'),'');
          }
          await mouse(page,'[data-testid=save]');
          const body={id:'1',title:loaded?'Original':''};
          await settle(page);
          assert.deepEqual(await writes(),[[url,body]]);
          await patch.promise;
          assert.deepEqual(server.received.filter(r=>r.method==='PATCH').map(r=>JSON.parse(r.body)),[body]);
        }finally{await page.close();}
      });
    }
  },60000);
  test('routes emitted server preserves a mismatched script digest',async()=>{
    const dir=mkdtempSync(join(tmpdir(),'route-map-'));
    try {
      const script='/regions/'+'a'.repeat(43)+'.js';
      const map=JSON.stringify({integrity:{[script]:'sha256-rejected'}});
      const html='<script type="importmap">'+map+'</script>';
      await Bun.write(join(dir,'routes.json'),JSON.stringify([{pattern:'/',document:'index.html'}]));
      await Bun.write(join(dir,'index.html'),html);
      await Bun.write(join(dir,script),'export default 1');
      const server=publication(dir);
      const read=url=>{
        let body;
        server.handler({url},{setHeader(){},end(bytes){body=bytes?.toString();}});
        return body;
      };
      assert.equal(read('/'),html);
      assert.equal(read(script),'export default 1');
      assert.deepEqual(server.documents.map(d=>d.url),['/']);
    } finally {
      rmSync(dir,{recursive:true,force:true});
    }
  });
  if(!process.env.EXACT_ROUTES_EMITTED)return;
  test('routes emitted publication compares every generated checkpoint',async()=>{
    const start=performance.now(),input=await Bun.file(process.env.EXACT_ROUTES_EMITTED).json();let frames=0;
    frames=await comparisons(input.pages,p=>comparePublication(p,input.site,tab),listed(input.subject).map(w=>({...w,reason:w.chrome??w.reason})));
    console.info(JSON.stringify({publicationCoordinates:input.pages.length,frames,milliseconds:performance.now()-start}));
  },600000);
  test('routes emitted seeds change the artifact and fail the same comparison',async()=>{
    const input=await Bun.file(process.env.EXACT_ROUTES_EMITTED).json();
    assert.ok(input.seeds,'build-time emitted seed publications are required');
    const values=Object.entries(input.valueSeeds??{});
    for(const [seed,name]of [...Object.entries(input.seedCases||seeds),...Object.entries(input.browserSeeds||{}),...values.map(([seed,w])=>[seed,w.name])]) {
      const p=input.pages.find(p=>p.name===name);assert.ok(p,`missing emitted seed witness ${name}`);
      if(listed(input.subject).some(w=>w.check===name)){console.info(`Chrome seed ${seed} waits on its listed witness ${name}`);continue;}
      await comparePublication(p,input.site,tab);
      const mutant=input.seeds[seed];assert.ok(mutant,`missing emitted seed ${seed}`);
      assert.notEqual(readFileSync(join(mutant,'index.html'),'utf8'),readFileSync(join(input.site,'index.html'),'utf8'),`${seed} changes emitted router`);
      await assert.rejects(()=>comparePublication(p,mutant,tab),error=>{
        if(error.comparison!==true)return false;
        if(input.visitSeeds?.[seed]!==undefined)return visitSeedRefusal(error,p,input.visitSeeds[seed],'Chrome development');
        if(input.valueSeeds?.[seed]!==undefined)return valueSeedRefusal(error,seed,input.valueSeeds[seed],'Chrome development');
        if(seed==='entry-on-load')return error.actual.some(row=>row.step===0&&row.kind==='history'
          &&row.actual.length===row.expected.length+1&&row.actual.index===row.expected.index+1
          &&row.actual.url===row.expected.url);
        if(seed==='body-on-back')return error.actual.some(row=>row.kind==='focus');
        if(seed==='painted-inactive')return error.actual.some(row=>row.kind==='painted');
        return true;
      });console.info('Chrome seed refused: '+seed);
      if(seed==='entry-on-load')console.info('seed refused: entry-on-load :: one extra history entry on load');
    }
    if(input.release){
      for(const [seed,witness] of Object.entries(input.visitSeeds??{})){
        const p=input.pages.find(p=>p.name===seed);assert.ok(p,seed);
        await compareDom(p,input.release.site,tab);
        await assert.rejects(()=>compareDom(p,input.release.seeds[seed],tab),
          error=>visitSeedRefusal(error,p,witness,'Chrome release'));
      }
      for(const [seed,witness] of values){
        const p=input.pages.find(p=>p.name===witness.name);assert.ok(p,seed);
        await compareDom(p,input.release.site,tab,true);
        await assert.rejects(()=>compareDom(p,input.release.seeds[seed],tab,true),
          error=>valueSeedRefusal(error,seed,witness,'Chrome release'));
      }
      for(const name of input.release.reloads??[]){
        const p=input.pages.find(p=>p.name===name);assert.ok(p,name);
        await compareDom(p,input.release.site,tab,true);
      }
    }
  },600000);
  test('routes emitted load and reload compare with multi-page documents',async()=>{
    const input=await Bun.file(process.env.EXACT_ROUTES_EMITTED).json(),server=publication(input.site),errors=[];
    await reference(tab,ref=>siteFor(server.handler,async origin=>{const page=await tab();try{await lifecycle(page,origin,ref,input.entries,errors,input.pages.flatMap(p=>p.expected).find(f=>f.url==='/'&&f.plain?.some(n=>n.id==='push'||n.id==='row-1')),mouse);}finally{await page.close();}}));
    console.info(JSON.stringify({lifecycle:input.subject,differences:errors}));compareFrame(errors,[],input.subject+' lifecycle','lifecycle');
  },600000);
  test('routes emitted history sample',async()=>{
    const input=await Bun.file(process.env.EXACT_ROUTES_EMITTED).json(),failures=new Map(),start=performance.now();let frames=0;
    for(const p of input.history??[])try{frames+=await comparePublication(p,input.site,tab);}catch(error){if(!error.comparison){error.message=history(p.scenario.entry,p.steps)+': '+error.message;throw error;}
      const k={history:history(p.scenario.entry,p.steps.slice(0,error.checkpoint??0)),reason:error.reason};failures.set(JSON.stringify(k),k);}
    if(input.history?.length)await Bun.write(input.historyOut,JSON.stringify({frames,ms:performance.now()-start,failures:[...failures.values()]}));
  },3600000);
  // Links await an engine navigation input; lifecycle has its own awaited row.
}
export function replyFor(step,frame){const w=frame.requests.find(w=>w.ticket===step.ticket);assert.ok(w,'reply names released work');const id=w.url.split('/').at(-1);return step.status===0?{kind:'Network',message:'scheduled failure'}:{status:step.status??200,body:JSON.stringify(step.body??(id==='notes'?[{id:1,title:'One'},{id:2,title:'Two'}]:{id:/^[12]$/.test(id)?Number(id):id,title:'Answer '+step.ticket}))};}
