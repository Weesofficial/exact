// Springs, holds and drags on the web (LLP 1002, LLP 1041 §8): the motion and
// arrange controllers, an after-paint piece fetched when a batch first needs
// one (LLP 1047 D5); navigation.js stands in until then.
// Presentation ownership is a host projection. The shared Engine owns hold
// validity and authored targets; this controller owns actual browser sampling.
import { reorderPansY } from './touch-action.js';

export function motionBytes(facts) {
  const {op,view=0,property='translate',token=0,x=0,y=0,now=0}=facts;
  // 21 and 22 are a grouped list's `reorder-preview-into` and `reorder-step` (LLP 1094 D5).
  const reorder=['reorder-begin','reorder-preview','reorder-terminal','reorder-cancel','reorder-rebase','reorder-finish','reorder-preview-into','reorder-step'].indexOf(op);
  if(reorder>=0) {
    const rows=facts.rows??(facts.targetView!=null?[{key:facts.targetView,hold:0,value:[0,0]}]:[]);if(rows.length>4096)throw Error('too many reorder samples');
    const bytes=new Uint8Array(176+32*rows.length),d=new DataView(bytes.buffer);
    const u64=(at,value=0)=>{if(typeof value==='number'&&!Number.isSafeInteger(value))throw Error('unsafe reorder identity');
      const n=BigInt(value);if(n<0n||n>0xffffffffffffffffn)throw Error('invalid reorder identity');d.setBigUint64(at,n,true);};
    d.setUint32(0,3,true);d.setUint32(4,15+reorder,true);
    ['runtime','handleKey','listKey','wrapperKey','rootKey','rowEpoch','token','revision','scrollSequence'].forEach((k,i)=>u64(8+i*8,facts[k]));
    d.setUint32(80,rows.length,true);d.setUint32(84,facts.flags??0,true);
    ['scrollTop','portWidth','portHeight','rowWidth','totalExtent','contentY','x','y','vx','vy','now'].forEach((k,i)=>d.setFloat64(88+i*8,facts[k]??0,true));
    rows.forEach((r,i)=>{u64(176+i*32,r.key);u64(184+i*32,r.hold);d.setFloat64(192+i*32,r.value[0],true);d.setFloat64(200+i*32,r.value[1],true);});
    return bytes;
  }
  const transform=['transform-geometry','transform-begin','transform-move','transform-action','transform-invalidate'].indexOf(op);
  if(transform>=0) {
    // Frozen Rust counterpart: v2, 120 LE bytes; serials never pass through Number.
    const bytes=new Uint8Array(120),d=new DataView(bytes.buffer);
    d.setUint32(0,2,true);d.setUint32(4,10+transform,true);
    for(const [i,name] of ['runtime','handleKey','targetKey','clipKey','geometrySequence','translateToken','scaleToken'].entries()) {
      const value=facts[name]??0;
      if(typeof value==='number'&&!Number.isSafeInteger(value))throw Error('unsafe transform identity');
      const n=BigInt(value);if(n<0n||n>0xffffffffffffffffn)throw Error('invalid transform identity');
      d.setBigUint64(8+i*8,n,true);
    }
    if(!Array.isArray(facts.values)||facts.values.length!==6)throw Error('invalid transform tuple');
    for(let i=0;i<6;i++)d.setFloat64(64+i*8,facts.values[i],true);
    d.setFloat64(112,now,true);return bytes;
  }
  const operations=['begin','move','release','cancel','live','action','height-owner','clear-height-owner','height-begin','height-action','release-measured','gesture','track','pan-sample','pan-velocity','present','release-overdue'];
  const properties=['translate','scale','rotate','opacity','height'];
  const code=operations.indexOf(op), prop=properties.indexOf(property);
  if(code<0||prop<0) throw Error('invalid motion operation');
  const bytes=new Uint8Array(48), d=new DataView(bytes.buffer), serial=BigInt(token);
  if(serial<0n||serial>0xffffffffffffffffn || typeof token==='number'&&!Number.isSafeInteger(token)) throw Error('invalid hold serial');
  d.setUint32(0,1,true); d.setUint32(4,code,true); d.setUint32(8,view,true); d.setUint32(12,prop,true);
  d.setBigUint64(16,serial,true); d.setFloat64(24,x,true); d.setFloat64(32,y,true); d.setFloat64(40,now,true);
  return bytes;
}
// @ref LLP 1057.003 D3 — a consumer's animation while its timeline's source
// plays a sampled release. `p` is the timeline's progress at each of the
// release's evenly spaced frames; the answer is a `linear()` easing of the
// animation's directed progress (Web Animations 1 §4.8) over the release's
// duration, for a copy of its keyframes. For a piecewise-linear source,
// points wherever local time crosses the delay, an iteration or the end
// make it exact between frames too. `undefined` for an endless
// animation, which holds its start; `null` where no easing can say it: a
// fill that leaves the animation out of effect where the release goes. For
// samples of a curve that can peak between them, a frame between the ends
// may be off by `tolerance` (timeline progress) either way.
export function timelineEasing(timing,p,tolerance=0) {
  const {delay=0,duration,iterations=1,iterationStart=0,direction='normal',fill='none',endTime}=timing;
  if(!Number.isFinite(endTime))return undefined;
  if(!(duration>0)||!Number.isFinite(iterations)||iterations>1000||p.length<2)return null;
  const active=duration*iterations,before=Math.max(Math.min(delay,endTime),0),after=Math.max(Math.min(delay+active,endTime),0);
  const L=p.map(v=>v*endTime),inner=L.slice(1,-1),margin=tolerance*endTime;
  const lo=Math.min(L[0],L.at(-1),...inner.map(v=>v-margin)),hi=Math.max(L[0],L.at(-1),...inner.map(v=>v+margin));
  if(!L.every(Number.isFinite)||lo<before&&fill!=='backwards'&&fill!=='both'||hi>=after&&fill!=='forwards'&&fill!=='both')return null;
  const q=t=>{
    const phase=t<before?-1:t>=after?1:0;
    const at=phase<0?Math.max(t-delay,0):phase>0?Math.max(Math.min(t-delay,active),0):t-delay;
    const overall=at/duration+iterationStart;
    let simple=overall%1;
    if(simple===0&&phase>=0&&at===active&&iterations!==0)simple=1;
    const odd=(simple===1?Math.floor(overall)-1:Math.floor(overall))%2!==0;
    return direction==='reverse'||direction==='alternate'&&odd||direction==='alternate-reverse'&&!odd?1-simple:simple;
  };
  const breaks=[before,after];
  for(let k=Math.floor(iterationStart)+1;k<iterationStart+iterations;k++)breaks.push(delay+(k-iterationStart)*duration);
  // Each segment's ends are limits from inside it, so a jump that falls on
  // a frame (an iteration's wrap) is two points at one input.
  const n=L.length-1,points=[],e=1e-7;
  const push=(x,y)=>{const last=points.at(-1);if(!last||last[0]!==x||Math.abs(last[1]-y)>1e-9)points.push([x,y]);};
  for(let i=0;i<n;i++) {
    const a=L[i],b=L[i+1],s=Math.sign(b-a),x0=i/n,x1=(i+1)/n;
    push(x0,q(a+e*s));
    for(const t of breaks.filter(t=>(t-a)*(t-b)<0).sort((u,v)=>(u-v)*s)) {
      const x=x0+(t-a)/(b-a)*(x1-x0);push(x,q(t-e*s));push(x,q(t+e*s));
    }
    push(x1,q(b-e*s));
  }
  return `linear(${points.map(([x,y])=>`${+y.toPrecision(12)} ${+(x*100).toPrecision(12)}%`).join(', ')})`;
}
// The box a translate percentage is of (CSS Transforms 1 §5, `transform-box`), untransformed: getBoundingClientRect()
// would include the element's own scale and rotate and its ancestors' transforms. A CSS box's is its content box for
// `content-box` and `fill-box`, else its border box; an SVG element's, which has no CSS box, is its viewport's view
// box, or its bounding box for `fill-box` (`stroke-box` adds the stroke), as the kernel's (svg/scene.rs).
export function referenceBox(el,cs=getComputedStyle(el)) {
  const n=v=>parseFloat(v)||0;
  if(el instanceof SVGElement&&el.ownerSVGElement) {
    const box=cs.transformBox;
    if(box!=='view-box'&&el.getBBox) {
      const b=el.getBBox(),stroke=(box==='stroke-box'||box==='border-box')&&cs.stroke!=='none'?n(cs.strokeWidth):0;
      return [b.width+stroke,b.height+stroke];
    }
    const v=el.nearestViewportElement??el.ownerSVGElement,view=v.viewBox?.baseVal;
    if(view?.width>0&&view?.height>0) return [view.width,view.height];
    return v.ownerSVGElement?[v.width.baseVal.value,v.height.baseVal.value]:[v.clientWidth,v.clientHeight];
  }
  const edges=(a,b)=>n(cs[`padding${a}`])+n(cs[`padding${b}`])+n(cs[`border${a}Width`])+n(cs[`border${b}Width`]);
  const sides=[edges('Left','Right'),edges('Top','Bottom')],content=cs.transformBox==='content-box'||cs.transformBox==='fill-box';
  // `width` is the content box's, or the border box's under `box-sizing: border-box`; one that is not a length (an
  // inline box's `auto`) leaves the layout's border box.
  const border=cs.width.endsWith('px')?[n(cs.width),n(cs.height)].map((v,i)=>cs.boxSizing==='border-box'?v:v+sides[i]):[el.offsetWidth??0,el.offsetHeight??0];
  return content?border.map((v,i)=>Math.max(0,v-sides[i])):border;
}
// A computed `translate` in px per axis, NaN for one it cannot read. An axis with a length and a percentage computes
// as one `calc()`, its terms in any order (the glue writes `calc(Apx + B%)`; Chrome gives `calc(B% + Apx)`), so its
// terms are summed.
export function translation(el,text,cs) {
  if(text==='none') return [0,0];
  const axes=text.match(/calc\([^)]*\)|\S+/g)??[];
  let box=null;
  return [0,1].map(i=>{
    let v=0,terms=0;
    for(const [,sign,number,unit] of (axes[i]??'0px').matchAll(/([+-]?)\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)(px|%)/gi)) {
      v+=(sign==='-'?-1:1)*Number(number)*(unit==='%'?(box??=referenceBox(el,cs))[i]/100:1);terms++;
    }
    return terms?v:NaN;
  });
}
export function motionController({views,now,generation,request,applyBatch,inert,releaseInteraction=()=>{},ready=()=>true,carry=(el,text)=>text}) {
  const properties=['translate','scale','rotate','opacity','height'];
  // What motion writes over the author's style, which `restore` puts back: the lift's `z-index` and `position`, the
  // `transition` that keeps a held property from animating, and each held property (`scale` as `--exact-scale` on a
  // pressable, `cssProperty`)
  const overwritten=['z-index','position','transition','translate','scale','--exact-scale','--exact-scale-y','--exact-translate-x','--exact-translate-y','--exact-translate-z','rotate','opacity','height'];
  const animations=new Map(), held=new Map(), authored=new Map(), drags=new Map(), waitingShape=new WeakMap();
  const raised=new Set();
  const active=new Map(), heightBindings=new Map(); let reconciling=false;
  const transformBindings=new Map(), geometryDirty=new Set();
  let geometryFrame=null, geometryDelivering=false, geometrySerial=0n;
  const key=(id,property)=>`${id}/${property}`;
  const cssProperty=(el,property)=>property==='scale'&&el?.style.getPropertyValue('--exact-press')?'--exact-scale':property;
  // CSS height clamps negative interpolated lengths. Keep every spring sample
  // and its timing; only its displayed length changes, not the engine curve.
  // A translate frame is `[x,y]` lengths, or `[x,y,px,py]` with percentages
  // of the box, which the browser resolves (chess diary #4).
  const axis=(l,p)=>p?(l?`calc(${l}px + ${p}%)`:`${p}%`):`${l}px`;
  const css=(property,value)=>property==='translate'?`${axis(value[0],value[2])} ${axis(value[1],value[3])}`:property==='rotate'?`${value[1]||0} ${value[2]||0} ${value[3]||(!(value[1]||value[2])?1:0)} ${value[0]}deg`:property==='scale'?`${value[0]} ${value[1]??value[0]}`:property==='height'?`${Math.max(0,value[0])}px`:String(value[0]);
  const composedTranslate=el=>getComputedStyle(el).getPropertyValue('--exact-translate-composes').trim()==='1';
  const cssValues=(el,property,value)=>property==='translate'&&composedTranslate(el)
    ? {translate:css(property,value),'--exact-translate-x':axis(value[0],value[2]),'--exact-translate-y':axis(value[1],value[3]),'--exact-translate-z':'0px'}
    : property==='scale'&&cssProperty(el,property)==='--exact-scale'
      ? {'--exact-scale':String(value[0]),'--exact-scale-y':String(value[1]??value[0])}
      : {[cssProperty(el,property)]:css(property,value)};
  const writeValue=h=>{for(const [p,v] of Object.entries(cssValues(h.el,h.property,h.value)))h.el.style.setProperty(p,v);};
  const call=(op,h,value=[0,0],t=now())=>request({op,view:h.view,property:h.property,token:h.token??0,x:value[0],y:value[1],now:t});
  const local=h=>h && h.generation===generation() && views.get(h.view)===h.el && h.el.isConnected && held.get(key(h.view,h.property))===h;
  const eligible=el=>el?.isConnected&&!el.closest('[disabled]')&&!el.matches(':disabled')&&!inert(el)&&el.getClientRects().length>0&&getComputedStyle(el).visibility==='visible';
  const live=h=>local(h)&&call('live',h).accepted===true;
  // The thresholds exact2 defines itself, from exact_motion::gesture (LLP 1057.001 §3).
  let constants=null;
  const gesture=()=>constants??=request({op:'gesture'});
  // Precedence rule 3 (LLP 1057.001 §1): a recognizer that does not capture at
  // down (swipe) marks its pointer 'pending' until it claims or refuses; an
  // ancestor's recognizer that would capture waits for that verdict.
  const contacts=()=>(globalThis.exact??={}).contacts??=new Map();
  // A mouse has no implicit capture: an uncaptured contact can end outside its node.
  const watchEnd=(el,finish)=>{
    const listen=enabled=>{
      for(const type of ['pointerup','pointercancel'])
        el.ownerDocument[enabled?'addEventListener':'removeEventListener'](type,finish,true);
    };
    listen(true);return ()=>listen(false);
  };
  // Each view motion writes over, with the function that lets it go if it leaves (presence-glue.js `release`)
  const holds=()=>(globalThis.exact??={}).motionHolds??=new Map();
  const deferred=d=>{
    if(!d.deferred)return false;
    const state=contacts().get(d.pointer??[...d.pointers.keys()][0]);
    if(state==='pending')return true;
    if(state==='claimed'){drags.get(d.id)?.();return true;}
    d.deferred=false;
    d.unwatch?.();
    for(const pointer of d.pointers?.keys()??[d.pointer])d.el.setPointerCapture(pointer);
    return false;
  };
  // A press handler or control between the contact and an ancestor's
  // recognizer keeps the contact (rule 3's boundary, as AppKit and Linux do).
  const pressable=(e,el)=>{const inner=e.target.closest('button,a[href],select,[data-exact-on~="press"]');return !!inner&&inner!==el&&el.contains(inner);};
  // By a mouse the innermost draggable node that drags, not a drag recognizer around it, takes the contact (LLP 1094.000
  // D8): another script's draggable, whatever is inside it, or the app's node when it carries something. A press between
  // the contact and the app's node keeps the contact from the node, and the recognizer treats it as it treats any press
  // inside it.
  const lifts=(e,el)=>{
    // An SVG element's mark is skipped, as drag-out.js skips it, since an engine may ignore it (Firefox does).
    let source=e.pointerType==='mouse'&&e.target.closest('[draggable="true" i]');
    while(source?.namespaceURI==='http://www.w3.org/2000/svg')source=source.parentElement?.closest('[draggable="true" i]');
    if(!source||source===el||!el.contains(source))return false;
    if(source.exactDraggable!=='true')return true;
    if(!['text','url','files'].some(k=>source.hasAttribute(`data-datatransfer${k}`)))return false;
    const kept=e.target.closest('button,a[href],[data-exact-on~="press"]');
    return !(kept&&kept!==source&&source.contains(kept));
  };
  // @ref LLP 1057.003 D2 — drag timelines. A node's presented
  // translate drives the `animation`s of nodes bound to its named timeline:
  // their CSS animations are paused (css.rs) and seeked here. A held value is
  // followed where the drag presents it (transform drag's `present`), in the
  // pointer event. A translate release hands each consumer its frames
  // (`follow`, D3), so the browser plays both and nothing here runs per
  // frame; only a consumer that easing can't express is sought in each
  // animation frame while the release runs (`kickTimelines`).
  const timelineSources='[style*="--exact-drag-timeline"]';
  const timelineName=el=>el.style.getPropertyValue('--exact-drag-timeline').trim().split(/\s+/);
  // @ref LLP 1057.003 D4 — the source a consumer's name resolves to, as CSS
  // scopes names and as the kernel's `lookup` does: walking up from the
  // consumer, the first element that declares the name or scopes it
  // (`--exact-timeline-scope`) decides. A scope's source is the one
  // declaring element whose nearest scope of the name, itself included, is
  // that scope; none or several are an inactive timeline (null), but `all`
  // declares only the names below it. No timeline in scope is undefined.
  // @ref LLP 1057.003 D5 — a scroll or view timeline (css.rs's
  // `--exact-scroll-timeline`, `--exact-view-timeline`, before a drag's on
  // one element) is the browser's own, as is `scroll()` or `view()`: 'css'.
  const scopes=(el,name)=>{const s=el.style.getPropertyValue('--exact-timeline-scope').trim();return s==='all'?2:s.split(/\s*,\s*/).includes(name)?1:0;};
  const declarations=`${timelineSources},[style*="--exact-scroll-timeline"],[style*="--exact-view-timeline"]`;
  const exiting=el=>!!el.closest?.('[data-exiting],[data-exact-dialog-closing]');
  const declared=(el,name)=>exiting(el)?undefined:['--exact-scroll-timeline','--exact-view-timeline'].some(p=>el.style.getPropertyValue(p).trim()===name)?'css':timelineName(el)[0]===name?el:undefined;
  const timelineSource=(consumer,name)=>{
    if(!name.startsWith('--'))return 'css';
    for(let el=consumer;el?.style;el=el.parentElement) {
      const own=declared(el,name);
      if(own)return own;
      const scope=scopes(el,name);
      if(!scope)continue;
      const found=[...el.querySelectorAll(declarations)].filter(s=>{if(!declared(s,name))return false;while(!scopes(s,name))s=s.parentElement;return s===el;});
      if(found.length===1)return declared(found[0],name);
      if(found.length||scope===1)return null;
    }
  };
  // Whether the browser runs scroll/view timelines or supports `animation-timeline: none`.
  const cssTimelines=typeof CSS!=='undefined'&&typeof CSS.supports==='function'&&CSS.supports('animation-timeline','scroll()');
  const cssNoneTimeline=typeof CSS!=='undefined'&&typeof CSS.supports==='function'&&CSS.supports('animation-timeline','none');
  const dragSought=new WeakMap(),dragPaused=new WeakSet(),dragInactive=new WeakMap(),handedToCss=new Map();
  const authoredStates=el=>(el.style.getPropertyValue('--exact-animation-play-state').trim()||'running').split(/,\s*/);
  const playStates=(el,live)=>{const st=authoredStates(el),names=getComputedStyle(el).animationName.split(/,\s*/);let j=0;return live.map(a=>{while(j<names.length&&names[j]!==a.animationName)j++;return st[(j<names.length?j++:0)%st.length];});};
  const seekDrag=(a,p)=>{const t=a.effect?.getComputedTiming();if(!t||!Number.isFinite(p)||typeof a.timeline?.currentTime==='object')return;try{a.currentTime=Number.isFinite(t.endTime)?p*t.endTime:Math.max(0,t.delay);dragSought.set(a,{p,end:t.endTime});}catch{}};
  const sourcePos=(el,axis='y')=>{const v=[...held.values()].find(h=>h.el===el&&h.property==='translate'&&local(h))?.value??translation(el,getComputedStyle(el).translate);return axis==='x'?v[0]:v[1];};
  const handToCss=el=>{if(!dragPaused.delete(el))return;const n=el.style.getPropertyValue('animation-name'),p=el.style.getPropertyPriority('animation-name');el.style.setProperty('animation-name','none','important');void el.offsetWidth;if(n)el.style.setProperty('animation-name',n,p);else el.style.removeProperty('animation-name');};
  let timelineFrame=0;
  const kickTimelines=()=>{if(!timelineFrame&&typeof requestAnimationFrame==='function'&&typeof document!=='undefined'&&document.querySelector(timelineSources))
    timelineFrame=requestAnimationFrame(()=>{timelineFrame=0;if(followTimelines())kickTimelines();});};
  const snapshotAnimation=(animation,index)=>{const t=animation.effect.getTiming();return {index,
    timing:JSON.stringify([t.duration,t.delay,t.iterations,t.direction,t.easing,t.fill]),
    keyframes:JSON.stringify(animation.effect.getKeyframes())};};
  const sameSnapshot=(animation,snapshot,index)=>{const current=snapshotAnimation(animation,index);return current.index===snapshot.index
    &&current.timing===snapshot.timing&&current.keyframes===snapshot.keyframes;};
  // Seek every bound consumer; whether a source is still moving on its own.
  function followTimelines() {
    for(const el of document.querySelectorAll('[data-exact-timeline-inactive]'))if(!el.style.getPropertyValue('--exact-animation-timeline').trim())el.removeAttribute('data-exact-timeline-inactive');
    for(const [el,wrote] of handedToCss)if(!el.isConnected)handedToCss.delete(el);else if(!el.style.getPropertyValue('--exact-animation-timeline').trim()){el.style.removeProperty('animation-timeline');const authored=el.style.getPropertyValue('--exact-animation-play-state').trim();if(wrote&&el.style.getPropertyValue('animation-play-state').trim()===wrote&&authored!==wrote)el.style.removeProperty('animation-play-state');handedToCss.delete(el);}
    for(const el of document.querySelectorAll(timelineSources))if(!exiting(el))followTransition(el);
    // A commit may make a consumer resolve its name to another source, an
    // inactive timeline or no timeline while the old source's release still
    // plays. Transfer its displayed sample and stop it before seeking.
    for(const [id,record] of followers) {
      if(record.driver.effect?.getComputedTiming().progress===null) {
        followers.delete(id);cancelFollowers(record);continue;
      }
      const [sourceName,sourceAxis='y']=timelineName(record.source);
      record.animations=record.animations.filter(({animation,consumer,basis,range,snapshot})=>{
        const name=consumer.style.getPropertyValue('--exact-animation-timeline').trim();
        const currentRange=consumer.style.getPropertyValue('--exact-animation-range').trim().split(/\s+/).map(parseFloat);
        const list=consumer.getAnimations(),index=list.indexOf(basis);
        const cssLive=list.filter(a=>a.animationName!==undefined),cssIdx=cssLive.indexOf(basis),states=playStates(consumer,cssLive);
        if(consumer.isConnected&&!exiting(consumer)&&sourceName===record.name&&sourceAxis===record.axis&&name===record.name
          &&currentRange.length===2&&currentRange.every((v,i)=>v===range[i])&&states[cssIdx]!=='paused'
          &&timelineSource(consumer,name)===record.source&&index>=0&&sameSnapshot(basis,snapshot,index))return true;
        if(consumer.isConnected&&!exiting(consumer)&&index>=0&&range.length===2&&range[1]!==range[0])
          seekDrag(basis,(sourcePos(record.source,record.axis)-range[0])/(range[1]-range[0]));
        animation.cancel();return false;
      });
      // A transition can already be paused by the agent before transitionrun
      // delivers its follower. Its source's local time remains authoritative.
      if(record.driver.transitionProperty==='translate'&&['paused','finished'].includes(record.driver.playState))for(const f of record.animations) {
        f.animation.pause();f.animation.currentTime=record.driver.currentTime;
      }
      if(!record.animations.length)followers.delete(id);
    }
    const covered=new Set([...followers.values()].flatMap(record=>record.animations.map(f=>f.basis)));
    const sources=new Map();
    for(const el of document.querySelectorAll(timelineSources)) {
      if(exiting(el))continue;
      const [name,axis='y']=el.style.getPropertyValue('--exact-drag-timeline').trim().split(/\s+/);
      let v=[...held.values()].find(h=>h.el===el&&h.property==='translate'&&local(h))?.value,moving=false;
      if(!v){v=translation(el,getComputedStyle(el).translate);moving=el.getAnimations().some(a=>a.playState==='running');}
      sources.set(el,{value:axis==='x'?v[0]:v[1],moving});
    }
    let moving=false;
    for(const el of document.querySelectorAll('[style*="--exact-animation-timeline"]:not([data-exiting],[data-exact-dialog-closing])')) {
      if(exiting(el))continue;
      const name=el.style.getPropertyValue('--exact-animation-timeline').trim();
      const handed=el.style.getPropertyValue('animation-timeline').trim();
      if(name.toLowerCase()==='none') {
        el.removeAttribute('data-exact-timeline-inactive');handedToCss.delete(el);
        if(cssNoneTimeline&&handed&&handed!=='none')el.style.setProperty('animation-timeline','none');
        continue;
      }
      // No timeline in scope: detach any stale handed CSS timeline and keep
      // the animations' time (0 if new), as Chrome's and the engine's do.
      const source=timelineSource(el,name);
      if(source===undefined) {
        if(handed&&name.startsWith('--')) {
          if(cssTimelines){el.style.setProperty('animation-timeline','none');handedToCss.set(el,null);}
          else{el.style.removeProperty('animation-timeline');el.style.setProperty('animation-play-state','paused');handedToCss.set(el,'paused');}
        }
        continue;
      }
      const authored=el.style.getPropertyValue('--exact-animation-play-state').trim();
      // A scroll or view timeline the browser runs: hand it to CSS without
      // overriding authored pauses or claiming WAAPI play-state ownership.
      if(source==='css'&&cssTimelines) {
        el.removeAttribute('data-exact-timeline-inactive');dragInactive.delete(el);handToCss(el);
        const wantPlay=authored||'running';
        if(name.startsWith('--')){handedToCss.set(el,wantPlay);if(handed!==name||el.style.getPropertyValue('animation-play-state').trim()!==wantPlay){el.style.setProperty('animation-timeline',name);el.style.setProperty('animation-play-state',wantPlay);}}
        else handedToCss.delete(el);
        continue;
      }
      // A name the browser ran that now finds a drag, or nothing: this glue's again.
      if(handed&&name.startsWith('--')){el.style.removeProperty('animation-timeline');el.style.setProperty('animation-play-state','paused');handedToCss.delete(el);}
      if(!source||source==='css'){
        const live=source==='css'?[]:el.getAnimations().filter(a=>a.animationName!==undefined),states=live.length?playStates(el,live):[];
        const keep=live.map((a,i)=>!source&&states[i]==='paused'&&(dragSought.has(a)||a.currentTime!==null));
        if(!keep.some(Boolean))el.setAttribute('data-exact-timeline-inactive','');
        else if(keep.some(k=>!k)){const dropped=dragInactive.get(el)??new Set();for(const [i,a] of live.entries())if(!keep[i]){dropped.add(a);a.cancel();dragPaused.add(el);}dragInactive.set(el,dropped);}
        continue;
      }
      el.removeAttribute('data-exact-timeline-inactive');
      const dropped=dragInactive.get(el);
      if(dropped){dragInactive.delete(el);for(const a of dropped)if(a.playState==='idle'){try{a.pause();}catch{}}}
      const range=el.style.getPropertyValue('--exact-animation-range').trim().split(/\s+/).map(parseFloat);
      if(range.length!==2||range[1]===range[0])continue;
      const live=el.getAnimations().filter(a=>a.animationName!==undefined),states=playStates(el,live);
      const resolved=sources.get(source),p=(resolved?.value-range[0])/(range[1]-range[0]);
      if(resolved?.moving&&live.some((a,i)=>states[i]!=='paused'&&!covered.has(a)))moving=true;
      for(const [i,a] of live.entries()) {
        const t=a.effect?.getComputedTiming();if(!t)continue;
        if(a.playState!=='paused'){a.pause();dragPaused.add(el);}
        const locked=dragSought.get(a);
        if(states[i]==='paused'&&locked){if(locked.end!==t.endTime)seekDrag(a,locked.p);continue;}
        seekDrag(a,p);
      }
    }
    return moving;
  }
  const followers=new Map();
  const cancelFollowers=record=>{for(const f of record.animations)f.animation.cancel();};
  const releaseTimelines=root=>{
    for(const [id,record] of followers) {
      const val=sourcePos(record.source,timelineName(record.source)[1]??'y');
      record.animations=record.animations.filter(f=>{
        if(!root.contains(f.consumer))return true;
        seekDrag(f.basis,(val-f.range[0])/(f.range[1]-f.range[0]));
        f.animation.cancel();return false;
      });
      if(!record.animations.length)followers.delete(id);
    }
  };
  ((globalThis.exact??={}).timelineReleasers??=new Set()).add(releaseTimelines);
  const transitions=new WeakSet();
  const continuousEasing=easing=>/^(linear|ease|ease-in|ease-out|ease-in-out|cubic-bezier\([^)]*\))$/.test(easing);
  // Sample continuous CSS easing through the browser's timing model. Steps
  // and linear() can jump; interpolating across those jumps would be wrong,
  // so they retain frame seeking. A percentage endpoint can change as its
  // reference box resizes and likewise keeps that path.
  function followTransition(el) {
    const source=el.getAnimations().find(a=>a.transitionProperty==='translate'&&a.effect?.target===el);
    if(!source||transitions.has(source))return;
    transitions.add(source);
    const id=[...views].find(([,view])=>view===el)?.[0];
    if(id===undefined)return;
    const previous=followers.get(id);
    if(previous){followers.delete(id);cancelFollowers(previous);}
    const timing=source.effect.getTiming(),frames=source.effect.getKeyframes();
    if(!(timing.duration>0)||frames.length!==2||frames.some(f=>f.translate?.includes('%'))
      ||!continuousEasing(timing.easing))return;
    const ends=frames.map(f=>translation(el,f.translate));
    if(!ends.flat().every(Number.isFinite))return;
    const sampler=new Animation(new KeyframeEffect(null,[],{duration:1024,easing:timing.easing,fill:'both'}));
    const progress=t=>{sampler.currentTime=t*1024;return sampler.effect.getComputedTiming().progress;};
    const samples=Array.from({length:1025},(_,i)=>progress(i/1024)),error=1e-5;
    // Sharp curves need more than this grid can represent. Keep the browser's
    // exact presentation instead of composing a visibly different curve.
    const accurate=samples.slice(1).every((p,i)=>Math.abs(progress((i+0.5)/1024)-(samples[i]+p)/2)<=error);
    sampler.cancel();
    if(!accurate)return;
    // A cubic Bézier lies within its control points' hull: with y1 and y2 in
    // [0, 1] the source stays between its ends, which the samples hold
    // exactly. One that overshoots peaks between samples, up to about the
    // midpoint error past them.
    const y=timing.easing.match(/^cubic-bezier\((.*)\)$/)?.[1].split(',').map(Number).filter((_,i)=>i%2);
    const tolerance=y?.some(v=>v<0||v>1)?2*error:0;
    const values=samples.map(p=>ends[0].map((v,j)=>v+(ends[1][j]-v)*p));
    follow(id,el,{delay:timing.delay,duration:timing.duration,values,tolerance},source);
  }
  if(typeof document?.addEventListener==='function')document.addEventListener('transitionrun',e=>{
    if(e.propertyName==='translate'&&!exiting(e.target)&&e.target.style?.getPropertyValue('--exact-drag-timeline'))api.followTimelines();
  });
  function follow(id,el,op,source) {
    const [name,axis='y']=timelineName(el);
    if(!name||op.values.length<2)return;
    const at=op.values.map(v=>axis==='x'?v[0]:v[1]),made=[];let seek=false;
    for(const c of document.querySelectorAll('[style*="--exact-animation-timeline"]:not([data-exiting],[data-exact-dialog-closing])')) {
      if(exiting(c)||c.style.getPropertyValue('--exact-animation-timeline').trim()!==name||timelineSource(c,name)!==el)continue;
      const [a,b]=c.style.getPropertyValue('--exact-animation-range').trim().split(/\s+/).map(parseFloat);
      if(!Number.isFinite(a)||!Number.isFinite(b)||a===b)continue;
      // The samples' error, in source progress, as this consumer's timeline progress.
      const tolerance=(op.tolerance??0)*Math.abs(at.at(-1)-at[0])/Math.abs(b-a);
      // Followers sort above every CSS animation (CSS Animations 2, "Animation
      // composite order"), so only a suffix of the consumer's list can be
      // followed: one standing in for an animation before a sought or endless
      // one would override it.
      const list=c.getAnimations(),cssLive=list.filter(a=>a.animationName!==undefined&&a.effect?.target===c),own=[],states=playStates(c,cssLive);let ci=0;
      for(const [index,animation] of list.entries()) {
        if(animation.animationName===undefined||animation.effect?.target!==c)continue;
        const paused=states[ci++]==='paused';
        const timing=animation.effect.getComputedTiming();
        const easing=paused?undefined:timelineEasing(timing,at.map(v=>(v-a)/(b-a)),tolerance);
        if(easing===undefined){if(own.length)seek=true;own.length=0;continue;}
        const keyframes=animation.effect.getKeyframes().map(({computedOffset,...k})=>k);
        // CSS easing samples approximate the source between points. Even a tiny
        // error can cross a consumer's iteration wrap or easing jump early.
        const wraps=source.transitionProperty==='translate'&&!timing.direction.startsWith('alternate')
          &&Math.floor(timing.iterationStart)+1<timing.iterationStart+timing.iterations;
        const jumps=source.transitionProperty==='translate'&&[timing,...keyframes].some(k=>!continuousEasing(k.easing));
        // Added to the paused animation it stands in for, it would count twice.
        if(wraps||jumps||easing===null||animation.effect.composite!=='replace'||keyframes.some(k=>k.composite==='add'||k.composite==='accumulate')){seek=true;own.length=0;continue;}
        own.push({keyframes,easing,basis:animation,index});
      }
      for(const {keyframes,easing,basis,index} of own) {
        const f=c.animate(keyframes,{delay:op.delay,duration:op.duration,easing,fill:'both'});
        if(source.startTime!==null)f.startTime=source.startTime;
        made.push({animation:f,consumer:c,basis,range:[a,b],snapshot:snapshotAnimation(basis,index)});
      }
    }
    if(made.length) {
      const record={source:el,name,axis,driver:source,animations:made};followers.set(id,record);
      const finished=()=>{if(followers.get(id)!==record)return;followers.delete(id);followTimelines();cancelFollowers(record);};
      Promise.allSettled(made.map(f=>f.animation.finished)).then(finished);
      source.finished.then(finished,finished);
    }
    if(seek)kickTimelines();
  }
  function cancelProperty(id,property,el=views.get(id)) {
    const k=key(id,property); animations.get(k)?.cancel(); animations.delete(k);
    if(property==='translate'&&followers.has(id)) {
      cancelFollowers(followers.get(id));
      followers.delete(id);
      // A grab holds the source where it was caught: its consumers too.
      if(el)followTimelines();
    }
    // Browser easing is a CSSTransition; other properties continue undisturbed.
    for(const animation of el?.getAnimations()??[]) {
      if(animation.effect?.target===el && Object.hasOwn(cssValues(el,property,[0,0]),animation.transitionProperty)) animation.cancel();
    }
  }
  function overlay(id) {
    const el=views.get(id); if(!el) return;
    const active=properties.map(p=>held.get(key(id,p))).filter(local);
    if(raised.has(id)){el.style.zIndex='2147483647';if(getComputedStyle(el).position==='static')el.style.position='relative';}
    if(!active.length) return;
    const transition=el.style.transition;
    el.style.transition=[...(transition && transition!=='none'?[transition]:[]), ...active.flatMap(h=>Object.keys(cssValues(el,h.property,h.value)).map(p=>`${p} 0s linear 0s`))].join(',');
    for(const h of active) { writeValue(h); cancelProperty(id,h.property,el); }
  }
  function restore(id) {
    const el=views.get(id); if(!el) return;
    // Only what motion writes over goes back to the author's style: what another piece wrote since stays, such as the
    // isolation presence gives a ghost's parent
    if(authored.has(id)) putBack(el,authored.get(id),overwritten);
    overlay(id);
    if(!raised.has(id)&&!properties.some(p=>held.has(key(id,p)))) { authored.delete(id); holds().delete(el); }
  }
  // Before motion first writes over a view: the author's style, which `restore` puts back, and the function that lets
  // the view go if it leaves. The entries of views no longer in the page go first.
  function own(id,el) {
    if(authored.has(id)) return;
    for(const view of holds().keys())if(!view.isConnected)holds().delete(view);
    authored.set(id,el.style.cssText);holds().set(el,()=>letGo(id,el));
  }
  // A view that leaves is presence's (LLP 1063 D4), as on Apple, where the reorder hold lets go of a view that has
  // left: its lift ends, putting back the `z-index` and `position` the lift wrote over, and motion forgets it, so a
  // hold or lift that ends later writes nothing to the ghost. What a hold shows stays, such as a swiped row's offset.
  function letGo(id,el) {
    if(raised.has(id)) putBack(el,authored.get(id),['z-index','position']);
    raised.delete(id);authored.delete(id);for(const p of properties)held.delete(key(id,p));
    holds().delete(el);
  }
  // Each of `names` as `text`, an author's style, declares it, or none
  function putBack(el,text,names) {
    const a=document.createElement('div').style;a.cssText=text;
    for(const name of names)el.style.setProperty(name,a.getPropertyValue(name),a.getPropertyPriority(name));
  }
  function sample(el,property) {
    const text=getComputedStyle(el).getPropertyValue(cssProperty(el,property)), numbers=text.trim().split(/\s+/);
    if(property==='translate') return translation(el,text);
    if(property==='scale') {
      if(cssProperty(el,property)==='--exact-scale')return [parseFloat(text),parseFloat(getComputedStyle(el).getPropertyValue('--exact-scale-y'))||0];
      return text==='none'?[1,1]:[Number(numbers[0]),Number(numbers[1]??numbers[0])];
    }
    return [text==='none'?0:parseFloat(text),0];
  }
  function adopt(view,property,reply,adopted) {
    const el=views.get(view);
    if(!el||!reply.token) return null;
    own(view,el);
    const h={view,property,el,token:reply.token,generation:generation(),value:reply.value};
    held.set(key(view,property),h);
    cancelProperty(view,property,el); restore(view);
    // A begin batch can retire its binding synchronously. The recognizer must
    // already own this token when that cancellation is delivered.
    adopted?.(h);
    if(reply.batch) applyBatch(reply.batch);
    return h;
  }
  function adoptPair(b,reply,adopted) {
    if(!reply.translateToken||!reply.scaleToken||reply.runtime!==b.runtime||reply.geometrySequence!==b.sequence)return null;
    const el=b.targetEl,view=b.target;
    own(view,el);
    const pair=['translate','scale'].map((property,i)=>({view,property,el,token:i?reply.scaleToken:reply.translateToken,
      generation:generation(),runtime:b.runtime,value:i?[reply.value[2],reply.value[2]]:reply.value.slice(0,2)}));
    // BOTH records and recognizer ownership precede any synchronous begin batch.
    for(const h of pair)held.set(key(view,h.property),h);
    for(const h of pair)cancelProperty(view,h.property,el);
    // The admitted target may have a browser-owned pair curve, not only a
    // registered spring. Snapshot admission excludes curves coupled to another
    // property, so this cannot cancel an unrelated opacity/geometry animation.
    for(const a of el.getAnimations())if(a.effect?.target===el&&pairCurve(a).pair)a.cancel();
    restore(view);adopted(pair);
    if(reply.batch)applyBatch(reply.batch);
    return pair;
  }
  const bindingLive=b=>b&&heightBindings.get(b.id)===b&&views.get(b.id)===b.el&&views.get(b.target)===b.targetEl&&eligible(b.el)&&eligible(b.targetEl);
  const maxPixel=3.4028234663852886e38;
  const pixel=v=>Number.isFinite(v)&&Math.abs(v)<=maxPixel;
  const positiveScale=v=>pixel(v)&&v>0&&Math.fround(v)>0;
  const transformLocal=b=>b&&b.generation===generation()&&transformBindings.get(b.id)===b
    &&views.get(b.id)===b.el&&views.get(b.target)===b.targetEl&&views.get(b.clip)===b.clipEl
    &&b.el.isConnected&&b.targetEl.isConnected&&b.clipEl.isConnected;
  const px=text=>/^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?px$/i.test(text)?Number(text.slice(0,-2)):NaN;
  function transformSample(cs) {
    const t=cs.translate==='none'?['0px','0px']:cs.translate.trim().split(/\s+/);
    const s=cs.scale==='none'?['1']:cs.scale.trim().split(/\s+/);
    if(t.length>2||s.length>2||!s.length||s.length===2&&Number(s[0])!==Number(s[1]))return null;
    const value=[px(t[0]),px(t[1]??'0px'),Number(s[0])];
    return pixel(value[0])&&pixel(value[1])&&positiveScale(value[2])?value:null;
  }
  function pairCurve(animation) {
    const props=new Set(animation.effect.getKeyframes().flatMap(frame=>Object.keys(frame))
      .filter(p=>!['offset','computedOffset','easing','composite'].includes(p)).map(p=>['--exact-scale','--exact-scale-y'].includes(p)?'scale':p));
    return {pair:props.has('translate')||props.has('scale'),coupled:[...props].some(p=>p!=='translate'&&p!=='scale')};
  }
  function transformSnapshot(b) {
    if(!transformLocal(b)||!eligible(b.el)||!eligible(b.targetEl)||!eligible(b.clipEl))return null;
    const target=getComputedStyle(b.targetEl),clip=getComputedStyle(b.clipEl),value=transformSample(target);
    const zeroInsets=cs=>['paddingTop','paddingRight','paddingBottom','paddingLeft','borderTopWidth','borderRightWidth','borderBottomWidth','borderLeftWidth'].every(p=>px(cs[p])===0);
    if(!value||target.boxSizing!=='border-box'||!zeroInsets(target)||!zeroInsets(clip)
      ||clip.overflowX!=='hidden'||clip.overflowY!=='hidden'||b.targetEl.parentElement!==b.clipEl)return null;
    const dimensions=[px(target.width),px(target.height),px(clip.width),px(clip.height)];
    if(!dimensions.every(v=>pixel(v)&&v>=0)||!['marginTop','marginRight','marginBottom','marginLeft'].every(p=>px(target[p])===0))return null;
    const close=(x,y)=>Math.abs(x-y)<=Math.max(.02,Math.max(Math.abs(x),Math.abs(y))*Number.EPSILON*8);
    if(!close(dimensions[0],dimensions[2])||!close(dimensions[1],dimensions[3]))return null;
    const origin=target.transformOrigin.split(/\s+/).map(px);
    if(origin.length<2||origin.length>3||!close(origin[0],dimensions[0]/2)||!close(origin[1],dimensions[1]/2)||origin.length===3&&origin[2]!==0)return null;
    const path=[];
    for(let el=b.el;el;el=el.parentElement) {
      path.push(el);const cs=el===b.targetEl?target:el===b.clipEl?clip:getComputedStyle(el),sample=transformSample(cs);
      if(!sample||!['none','0deg'].includes(cs.rotate)||cs.transform!=='none'||cs.perspective!=='none'
        ||cs.transformStyle==='preserve-3d'||!['1','normal',''].includes(cs.zoom))return null;
      if(el!==b.targetEl&&(sample[0]!==0||sample[1]!==0||sample[2]!==1))return null;
      // A current identity crossing/delay is not proof that the ancestor curve
      // stays identity. Refuse unsupported active curves, not decompose them.
      for(const a of el.getAnimations()) {
        if(a.effect?.target!==el||['idle','finished'].includes(a.playState))continue;
        const forbidden=['rotate','transform','transformOrigin','transform-origin','perspective','zoom',...(el===b.targetEl?[]:['translate','scale','--exact-scale','--exact-scale-y','--exact-press-factor'])];
        if(forbidden.includes(a.transitionProperty)||a.effect.getKeyframes().some(frame=>forbidden.some(p=>p in frame)))return null;
        const curve=pairCurve(a);if(el===b.targetEl&&curve.pair&&curve.coupled)return null;
      }
    }
    if(!path.includes(b.targetEl)||!path.includes(b.clipEl))return null;
    const tr=b.targetEl.getBoundingClientRect(),cr=b.clipEl.getBoundingClientRect();
    if(![tr.x,tr.y,tr.width,tr.height,cr.x,cr.y,cr.width,cr.height].every(Number.isFinite)
      ||!close(tr.x+tr.width/2-value[0],cr.x+cr.width/2)||!close(tr.y+tr.height/2-value[1],cr.y+cr.height/2))return null;
    return {dimensions,origin:[cr.x,cr.y,b.clipEl.scrollLeft,b.clipEl.scrollTop],path,value};
  }
  const sameGeometry=(a,b)=>a===b||!!(a&&b&&a.dimensions.every((v,i)=>v===b.dimensions[i])
    &&a.origin.every((v,i)=>v===b.origin[i])&&a.path.length===b.path.length&&a.path.every((v,i)=>v===b.path[i]));
  function transformFacts(b,op,values,pair=null,time=now()) {
    return {op,runtime:b.runtime,handleKey:b.handleKey,targetKey:b.targetKey,clipKey:b.clipKey,geometrySequence:b.sequence,
      translateToken:pair?.[0].token??0,scaleToken:pair?.[1].token??0,values,now:time};
  }
  function watchTransformPath(b,path) {
    const next=new Set([...path,window]);
    for(const el of b.observedPath)if(!next.has(el))el.removeEventListener('scroll',b.scrolled);
    for(const el of next)if(!b.observedPath.has(el))el.addEventListener('scroll',b.scrolled,{passive:true});
    b.observedPath=next;
  }
  function enqueueGeometry(b) {
    if(!transformLocal(b)||b.exhausted)return;
    geometryDirty.add(b);
    if(geometryFrame===null)geometryFrame=requestAnimationFrame(()=>{
      geometryFrame=null;if(!ready())return;
      for(const b of [...geometryDirty])flushGeometry(b);
    });
  }
  function checkGeometry(b) {
    if(!transformLocal(b))return null;
    const next=transformSnapshot(b);
    if(!sameGeometry(b.facts,next)) {
      // Retire contact BEFORE any geometry callback; the original Engine pair
      // remains held until the accepted geometry receipt has its latest targets.
      drags.get(b.id)?.suspend?.();
      enqueueGeometry(b);
    }
    return next;
  }
  function flushGeometry(b) {
    if(!transformLocal(b)||!ready()||geometryDelivering||b.exhausted)return false;
    geometryDirty.delete(b);
    const next=transformSnapshot(b);
    if(sameGeometry(b.facts,next)) {
      // Mapping can move away and back before this coalesced callback. Contact
      // already ended on the first change; its original pair still needs cleanup.
      const ends=b.pendingEnds;b.pendingEnds=null;
      for(const h of ends??[])api.end(h,[0,0],true);
      return b.admitted;
    }
    drags.get(b.id)?.suspend?.();
    const ends=b.pendingEnds;b.pendingEnds=null;
    const previous=b.facts;b.facts=next;b.admitted=false;
    if(next)watchTransformPath(b,next.path);
    if(!next&&previous===undefined)return false;
    if(geometrySerial===0xffffffffffffffffn){b.exhausted=true;for(const h of ends??[])api.end(h,[0,0],true);return false;}
    b.sequence=String(++geometrySerial);
    geometryDelivering=true;
    try {
      const reply=request(transformFacts(b,next?'transform-geometry':'transform-invalidate',next?[...next.dimensions,0,0]:[0,0,0,0,0,0]));
      if(reply.batch)applyBatch(reply.batch);
      if(transformLocal(b))b.admitted=reply.accepted===true&&(reply.committed??!reply.batch?.error)&&!!next&&next.dimensions.every(v=>v>0);
    } finally {
      geometryDelivering=false;
      for(const h of ends??[])api.end(h,[0,0],true);
    }
    if(transformLocal(b)&&!sameGeometry(b.facts,transformSnapshot(b))){b.admitted=false;enqueueGeometry(b);}
    return b.admitted;
  }
  function detachTransform(b) {
    // Remove ownership before cancellation can synchronously publish a binding.
    geometryDirty.delete(b);transformBindings.delete(b.id);
    b.observer.disconnect();for(const el of b.observedPath)el.removeEventListener('scroll',b.scrolled);
    const ends=b.pendingEnds;b.pendingEnds=null;
    drags.get(b.id)?.();
    for(const h of ends??[])api.end(h,[0,0],true);
  }
  const api={
    // The agent's seek presents sources without a frame; follow at once.
    followTimelines() { if(typeof document!=='undefined'&&followTimelines())kickTimelines(); },
    presentReorder(view,token,value) {
      const h=held.get(key(view,'translate'));if(!local(h)||h.token!==token)return false;
      h.value=value;writeValue(h);return true;
    },
    raiseReorder(id,enabled) {
      const el=views.get(id);if(!el)return;
      if(enabled){own(id,el);raised.add(id);}else raised.delete(id);
      restore(id);
    },
    captureReorder(frame) {
      return frame.map(row=>{const el=views.get(row.view),v=el&&sample(el,'translate'),r=el?.getBoundingClientRect();
        return v?.every(Number.isFinite)&&r?{...row,el,value:v,visual:[r.x,r.y]}:null;}).filter(Boolean);
    },
    adoptReorder(frame,samples,runtime) {
      const captured=new Map(samples.map(s=>[s.key,s]));
      for(const row of frame){const s=captured.get(row.key);if(!s||!row.hold||row.hold==='0'||views.get(row.view)!==s.el)continue;
        const old=held.get(key(row.view,'translate'));if(old?.token===row.hold)continue;
        const h=adopt(row.view,'translate',{token:row.hold,value:s.value});if(h)h.runtime=runtime;}
    },
    rebaseReorder(samples) {
      const rows=[];
      for(const s of samples){const h=held.get(key(s.view,'translate'));if(!local(h)||h.token!==(s.hold??s.token))continue;
        const r=h.el.getBoundingClientRect();h.value=[h.value[0]+s.visual[0]-r.x,h.value[1]+s.visual[1]-r.y];
        writeValue(h);rows.push({...s,value:h.value});}
      return rows;
    },
    releaseReorder(samples) {
      for(const s of samples){const h=held.get(key(s.view,'translate'));if(!local(h)||h.token!==s.hold)continue;
        h.el.getBoundingClientRect();held.delete(key(s.view,'translate'));restore(s.view);}
    },
    reorderSettled(view) {
      return !(views.get(view)?.getAnimations()??[]).some(a=>a.effect?.target===views.get(view)
        &&(a===animations.get(key(view,'translate'))||a.transitionProperty==='translate')
        &&!['idle','finished'].includes(a.playState)&&Number(a.currentTime)<a.effect.getComputedTiming().endTime);
    },
    settleReorder(view,finish,valid=()=>true) {
      const check=()=>{if(!valid())return;if(api.reorderSettled(view)){finish();return;}
        const el=views.get(view),pending=el.getAnimations().filter(a=>a.effect?.target===el
          &&(a===animations.get(key(view,'translate'))||a.transitionProperty==='translate')&&!['idle','finished'].includes(a.playState));
        Promise.allSettled(pending.map(a=>a.finished)).then(check);};check();
    },
    // The Kernel resolves authored IDREFs; DOM code only consumes these exact
    // generational bindings, emitted after the tree's create/attach operations.
    heightBinding(op) {
      const old=heightBindings.get(op.id);
      if(old&&old.target===op.target&&old.handleKey===op.handleKey&&old.targetKey===op.targetKey&&views.get(op.id)===old.el&&views.get(op.target)===old.targetEl) return;
      drags.get(op.id)?.(); heightBindings.delete(op.id);
      if(op.target!==null&&views.has(op.id)&&views.has(op.target)) heightBindings.set(op.id,{...op,el:views.get(op.id),targetEl:views.get(op.target)});
    },
    transformBinding(op) {
      const old=transformBindings.get(op.id);
      if(old&&['runtime','handleKey','target','targetKey','clip','clipKey'].every(k=>old[k]===op[k])&&transformLocal(old))return;
      if(old)detachTransform(old);
      if(transformBindings.has(op.id))return;
      if(op.target===null||op.clip===null||!views.has(op.id)||!views.has(op.target)||!views.has(op.clip))return;
      const b={...op,el:views.get(op.id),targetEl:views.get(op.target),clipEl:views.get(op.clip),generation:generation(),
        sequence:'0',facts:undefined,admitted:false,observedPath:new Set(),pendingEnds:null};
      b.scrolled=()=>checkGeometry(b);
      b.observer=new ResizeObserver(()=>checkGeometry(b));
      transformBindings.set(op.id,b);b.observer.observe(b.targetEl);b.observer.observe(b.clipEl);enqueueGeometry(b);
    },
    setHeightOwner(view=null) {
      const reply=request({op:view===null?'clear-height-owner':'height-owner',view:view??0,property:'height',now:now()});
      if(reply.accepted!==true) return false;
      if(reply.batch) applyBatch(reply.batch);
      return true;
    },
    begin(view,property) {
      const el=views.get(view); if(!eligible(el)) return null;
      const value=sample(el,property); if(!value?.every(Number.isFinite)) return null;
      return adopt(view,property,call('begin',{view,property},value));
    },
    move(h,value) {
      if(!local(h)) return false;
      const t=now(),reply=call('move',h,value,t); if(reply.accepted!==true) return false;
      h.t=t;
      h.value=value; writeValue(h);
      if(reply.batch) applyBatch(reply.batch);
      return true;
    },
    // velocity 'measured': the engine's own estimate over the held values,
    // where the platform gives none (LLP 1057.001 §3).
    end(h,velocity=[0,0],cancel=false) {
      if(!local(h)) return false;
      const reply=call(cancel?'cancel':velocity==='measured'?'release-measured':'release',h,velocity==='measured'?[0,0]:velocity);
      if(!local(h)) return false;
      if(reply.accepted!==true) {
        // A receipt may have cancelled Rust's token before its binding removal
        // reaches the DOM. An explicit stale reply retires this exact overlay;
        // a validation error must leave a still-live hold intact.
        if(reply.accepted===false) { held.delete(key(h.view,h.property)); restore(h.view); }
        return false;
      }
      // Flush held presentation before restoring the latest easing/target.
      // A spring batch below installs its first frame before this turn paints.
      h.el.getBoundingClientRect(); held.delete(key(h.view,h.property)); restore(h.view);
      if(reply.batch) applyBatch(reply.batch);
      return true;
    },
    finish(h,value,velocity,commit=false,cancel=false) {
      if(local(h)&&!eligible(h.el)) { api.end(h,[0,0],true); return false; }
      if(!live(h)||!api.move(h,value)) return false;
      // The presented offset's sign says which swipe it was: right or left.
      if(commit) { const reply=call('action',h,value); if(reply.batch) applyBatch(reply.batch); }
      // The action may delete the held node. That makes this a harmless no-op.
      api.end(h,velocity,cancel); return true;
    },
    // @ref LLP 1057 §10.6 — a pan's pointer samples, at each event's own
    // timestamp, and its release velocity from the engine's tracker.
    panSample(id,x,y,t,first) { request({op:'pan-sample',view:id,token:first?1:0,x,y,now:t}); },
    panVelocity(id,t) { const r=request({op:'pan-velocity',view:id,now:t}); return [r.vx??0,r.vy??0]; },
    // Only live gestures/holds are visited, never all mounted swipe handlers.
    // Cancel may synchronously apply another batch; retire once before reentry.
    commit() {
      if(reconciling) return;
      reconciling=true;
      try {
        for(const b of transformBindings.values())checkGeometry(b);
        for(const [id,stop] of [...active]) if(!eligible(views.get(id))||(stop.valid&&!stop.valid())) stop();
        for(const h of [...held.values()]) if(local(h)&&!eligible(h.el)) api.end(h,[0,0],true);
      } finally { reconciling=false; }
    },
    style(id,text) {
      const el=views.get(id); if(!el) return;
      if(authored.has(id)) authored.set(id,text);
      el.style.cssText=carry(el,text); overlay(id);
    },
    animate(op) {
      const {id,property}=op, k=key(id,property), prior=animations.get(k);
      // The started op for a held spring pins the browser's own animation, which keeps running. Its duration is a
      // difference of the engine's times, so it can differ from the held op's in the last bits.
      const near=(a,b)=>Math.abs(a-b)<=1e-6*Math.max(1,Math.abs(a),Math.abs(b));
      const same=w=>w&&near(w.duration,op.duration)&&w.values.length===op.values.length
        &&w.values.every((v,i)=>[v].flat().every((x,j)=>near(x,[op.values[i]].flat()[j])));
      if(!op.held&&Number.isFinite(op.at)&&prior&&same(waitingShape.get(prior))) {
        waitingShape.delete(prior);
        const record=followers.get(id);
        for(const a of [prior,...(record?.driver===prior?record.animations.map(f=>f.animation):[])]) {
          a.effect.updateTiming({delay:op.delay});
          a.startTime=performance.now()-now()+op.at;
        }
        return;
      }
      cancelProperty(id,property);
      if(!op.values.length || held.has(k)) return;
      const el=views.get(id); if(!el) return;
      const animation=el.animate(op.values.map(value=>cssValues(el,property,Array.isArray(value)?value:[value])),
        {delay:op.delay,duration:op.duration,easing:'linear',fill:'backwards'});
      // Started where the engine lowered it (`at`, the host's clock), not
      // when the browser next commits a pending animation, two frames later
      // after a release: then the page shows the engine's value, and a catch
      // mid-spring adopts what is on screen. The agent's clock seeks it
      // instead.
      if(Number.isFinite(op.at))animation.startTime=performance.now()-now()+op.at;
      animations.set(k,animation);
      // A spring a commit began waits for the frame that shows it (LLP 1003.001 D9): the browser starts it at its
      // ready time, which the engine takes as the curve's start, and the started op that follows pins it there. If
      // none came by `due`, the engine starts it at its commit and says so the same way.
      if(op.held) {
        waitingShape.set(animation,{duration:op.duration,values:op.values});
        const told=t=>{if(animations.get(k)!==animation)return;const r=request({op:'present',view:id,property,x:t,now:now()});if(r.batch)applyBatch(r.batch);};
        animation.ready.then(a=>{if(a.startTime!==null)told(a.startTime-(performance.now()-now()));},()=>{});
        if(Number.isFinite(op.due))setTimeout(()=>{if(animations.get(k)!==animation)return;const r=request({op:'release-overdue',view:id,property,now:now()});if(r.batch)applyBatch(r.batch);},Math.max(0,op.due-now())+1);
      }
      animation.finished.then(()=>{if(animations.get(k)===animation) animations.delete(k);},()=>{});
      if(property==='translate'&&el.style.getPropertyValue('--exact-drag-timeline'))follow(id,el,op,animation);
    },
    // Authored eligibility can disappear without a dirty Engine frame. Retire
    // only this property, restoring current authoring and other held overlays.
    retire(id,property,token=null,runtime=null) {
      const h=held.get(key(id,property));
      if(token!==null&&(!local(h)||h.token!==token||h.runtime!==runtime))return;
      cancelProperty(id,property);
      held.delete(key(id,property));
      restore(id);
    },
    destroy(id) {
      drags.get(id)?.(); drags.delete(id);
      for(const [handle,b] of [...heightBindings]) if(handle===id||b.target===id) { drags.get(handle)?.(); heightBindings.delete(handle); }
      for(const b of [...transformBindings.values()])if(b.id===id||b.target===id||b.clip===id)detachTransform(b);
      // Detaching cancels CSS transitions. Only our retained WAAPI animations
      // need explicit cancellation; querying getAnimations here flushes styles
      // once per retired list row while the DOM batch is still being applied.
      for(const property of properties) { cancelProperty(id,property,null); held.delete(key(id,property)); }
      raised.delete(id);authored.delete(id);holds().delete(views.get(id));
    },
    reset() {
      for(const stop of drags.values()) stop(); drags.clear();
      heightBindings.clear();
      for(const b of [...transformBindings.values()])detachTransform(b);
      geometryDirty.clear();if(geometryFrame!==null)cancelAnimationFrame(geometryFrame);geometryFrame=null;
      for(const animation of animations.values()) animation.cancel(); animations.clear();
      for(const record of followers.values())cancelFollowers(record); followers.clear();
      handedToCss.clear();
      const ids=[...authored.keys()]; held.clear();raised.clear(); for(const id of ids) restore(id); authored.clear();
    },
    // Pan and pinch on the photo pair (LLP 1057.001 §4): up to two pointers,
    // a trackpad's ctrl+wheel, Safari's gesture events. Every sample is the
    // pair anchored at its focal point, re-anchored whenever the contact set
    // changes; one release while both tokens are live.
    attachTransformDrag(el,id,on) {
      let drag=null,suppressClick=false;
      // A control at or inside the handle keeps the contact; one around it, a draggable button's, does not.
      const interactive=e=>{const c=e.target.closest('button,a,input,textarea,select,[contenteditable]');return !!c&&el.contains(c);};
      const pairLocal=d=>d.pair?.every(local)&&transformLocal(d.binding)&&d.binding.admitted&&d.sequence===d.binding.sequence;
      const finiteTerminal=v=>pixel(v[0])&&pixel(v[1])&&positiveScale(v[2])&&v.slice(3).every(Number.isFinite);
      function clearContact(d) {
        d.unwatch?.();
        for(const pointer of d.pointers.keys()){if(el.hasPointerCapture(pointer))el.releasePointerCapture(pointer);releaseInteraction(pointer);}
        clearTimeout(d.idle);
      }
      function stop(defer=false) {
        const d=drag;drag=null;active.delete(id);
        if(!d)return;
        if(d.pair) {
          suppressClick=true;
          if(defer)d.binding.pendingEnds=d.pair;
          else for(const h of d.pair)api.end(h,[0,0],true);
        }
        clearContact(d);
      }
      stop.suspend=()=>stop(true);
      stop.valid=()=>!drag||transformLocal(drag.binding)&&drag.binding.admitted&&(!drag.pair||pairLocal(drag));
      drags.set(id,stop);
      // The contact's focal point (client px) and, with two pointers, its spread.
      const focal=d=>{
        if(d.gesture)return d.gesture;
        const points=[...d.pointers.values()],n=points.length;
        return {x:points.reduce((a,p)=>a+p[0],0)/n,y:points.reduce((a,p)=>a+p[1],0)/n,
          spread:n===2?Math.hypot(points[0][0]-points[1][0],points[0][1]-points[1][1]):0};
      };
      // Anchor at the pair's current value and the contact as it is now.
      function anchor(d) {
        const f=focal(d),r=d.binding.clipEl.getBoundingClientRect();
        d.anchor={value:d.value,x:f.x,y:f.y,spread:f.spread,factor:d.factor??1,cx:r.x+r.width/2,cy:r.y+r.height/2};
      }
      // Content under the anchored focus stays under the current one; scale
      // multiplies by the pinch, so translate follows the centroid.
      function position(d) {
        const a=d.anchor,f=focal(d);
        const k=d.gesture||d.wheel?(d.factor??1)/a.factor:f.spread>0&&a.spread>0?f.spread/a.spread:1;
        const from=[a.x-a.cx,a.y-a.cy],to=[f.x-a.cx,f.y-a.cy];
        return [to[0]-k*(from[0]-a.value[0]),to[1]-k*(from[1]-a.value[1]),a.value[2]*k];
      }
      function present(d,v) {
        d.value=v;d.pair[0].value=v.slice(0,2);d.pair[1].value=[v[2],v[2]];
        for(const h of d.pair)if(local(h))writeValue(h);
        if(d.binding.targetEl.style.getPropertyValue('--exact-drag-timeline'))followTimelines();
      }
      function arm(e,extra) {
        const b=transformBindings.get(id);if(!transformLocal(b))return null;
        stop();flushGeometry(b);
        if(!transformLocal(b)||!b.admitted||!sameGeometry(b.facts,transformSnapshot(b)))return null;
        drag={pointers:new Map(),binding:b,...extra};active.set(id,stop);
        return drag;
      }
      function begin(d) {
        flushGeometry(d.binding);
        if(drag!==d||!d.binding.admitted)return false;
        const snap=transformSnapshot(d.binding),t=now();
        if(!snap||!sameGeometry(d.binding.facts,snap)||!Number.isFinite(t)){stop();return false;}
        const reply=request(transformFacts(d.binding,'transform-begin',[...snap.value,0,0,0],null,t));
        if(reply.accepted!==true){if(reply.batch)applyBatch(reply.batch);stop();return false;}
        adoptPair(d.binding,reply,pair=>{d.pair=pair;d.sequence=d.binding.sequence;});
        if(drag!==d)return false;
        if(!pairLocal(d)){stop();return false;}
        d.value=[...d.pair[0].value,d.pair[1].value[0]];d.t=t;anchor(d);
        return true;
      }
      function follow(d) {
        checkGeometry(d.binding);
        if(drag!==d)return false;
        if(!stop.valid()){stop();return false;}
        const value=position(d),t=now();
        if(!finiteTerminal([...value,0,0,0])||!Number.isFinite(t)||t<d.t){stop();return false;}
        const reply=request(transformFacts(d.binding,'transform-move',[...value,0,0,0],d.pair,t));
        if(reply.accepted===true)present(d,value);
        if(reply.batch)applyBatch(reply.batch);
        if(drag!==d)return false;
        if(reply.accepted!==true||!pairLocal(d)||!transformSample(getComputedStyle(d.binding.targetEl))){stop();return false;}
        d.t=t;return true;
      }
      // Terminal preflight is whole: the final sample and time are checked
      // before the action. The engine measures the release velocity.
      function release(d) {
        checkGeometry(d.binding);if(drag!==d)return;
        if(!pairLocal(d)){stop();return;}
        const v=position(d),t=now(),values=[...v,0,0,0];
        if(!finiteTerminal(values)||!Number.isFinite(t)||t<d.t){stop();return;}
        drag=null;active.delete(id);suppressClick=true;
        const reply=request(transformFacts(d.binding,'transform-action',values,d.pair,t));
        if(reply.accepted===true)present(d,v);
        if(reply.batch)applyBatch(reply.batch);
        const cancel=reply.accepted!==true||reply.committed!==true;
        const velocity=reply.velocity?.length===3&&reply.velocity.every(Number.isFinite)?reply.velocity:[0,0,0];
        // An action/receipt may replace exactly one property. Independently end
        // each original; local/token checks never retire its replacement.
        api.end(d.pair[0],velocity.slice(0,2),cancel);
        api.end(d.pair[1],[velocity[2],velocity[2]],cancel);
        clearContact(d);
      }
      on('pointerdown',e=>{
        if(e.button!==0||interactive(e))return;
        const second=drag&&!drag.wheel&&!drag.gesture&&drag.pointers.size===1&&!drag.pointers.has(e.pointerId);
        if(!second&&!e.isPrimary)return;
        if(!second&&(pressable(e,el)||lifts(e,el)))return;
        const d=second?drag:arm(e,{x:e.clientX,y:e.clientY,id,el,deferred:contacts().get(e.pointerId)==='pending'});if(!d)return;
        d.pointers.set(e.pointerId,[e.clientX,e.clientY]);
        if(second&&d.deferred){d.deferred=false;d.unwatch?.();for(const pointer of d.pointers.keys())el.setPointerCapture(pointer);}
        if(!second&&d.deferred)d.unwatch=watchEnd(el,finish);
        if(!d.deferred)el.setPointerCapture(e.pointerId);e.preventDefault();
        // A second finger is a pinch: recognized at once, then re-anchored.
        if(second){if(!d.pair&&!begin(d))return;if(drag===d)anchor(d);}
      });
      const move=e=>{
        const d=drag;if(!d||!d.pointers.has(e.pointerId))return false;
        if(e.pointerType==='mouse'&&e.buttons===0){stop();return false;}
        d.pointers.set(e.pointerId,[e.clientX,e.clientY]);
        if(deferred(d))return false;
        checkGeometry(d.binding);
        if(drag!==d)return false;
        if(!stop.valid()){stop();return false;}
        if(!d.pair) {
          if(Math.hypot(e.clientX-d.x,e.clientY-d.y)<gesture().slop)return false;
          if(!begin(d))return false;
          e.preventDefault();e.stopPropagation();return true;
        }
        if(!follow(d))return false;
        e.preventDefault();e.stopPropagation();return true;
      };
      on('pointermove',move);
      const finish=e=>{
        const d=drag;if(!d||!d.pointers.has(e.pointerId))return;
        if(e.type==='lostpointercapture'&&e.target!==el)return;
        if(e.type!=='pointerup'||!d.pair){stop();return;}
        d.pointers.set(e.pointerId,[e.clientX,e.clientY]);
        if(d.pointers.size>1) {
          // One finger lifts: its partner pans on from where the pinch left it.
          if(!follow(d))return;
          d.pointers.delete(e.pointerId);anchor(d);
          if(el.hasPointerCapture(e.pointerId))el.releasePointerCapture(e.pointerId);
          releaseInteraction(e.pointerId);
        } else release(d);
        e.preventDefault();e.stopPropagation();
      };
      for(const event of ['pointerup','pointercancel','lostpointercapture'])on(event,finish);
      // A trackpad pinch: Chromium and Firefox send ctrl+wheel (the listener is
      // not passive, so the page does not zoom too); it ends when it goes quiet.
      // Without ctrl, a wheel over a zoomed photo pans it (two-finger scroll,
      // as macOS and Preview); unzoomed it stays the page's scroll.
      on('wheel',e=>{
        if(drag&&!drag.wheel)return;
        const b=transformBindings.get(id);if(!transformLocal(b)||!b.admitted)return;
        const unit=e.deltaMode===1?16:e.deltaMode===2?innerHeight:1,dx=e.deltaX*unit,dy=e.deltaY*unit;
        let d=drag;
        if(!d&&!e.ctrlKey&&!(transformSample(getComputedStyle(b.targetEl))?.[2]>1.001))return;
        e.preventDefault();
        if(!d){d=arm(e,{wheel:true,factor:1,pan:[0,0]});if(!d)return;d.gesture={x:e.clientX,y:e.clientY,spread:0};if(!begin(d))return;}
        // A switch between zooming and panning re-anchors where the pair is.
        if(d.zooming!==e.ctrlKey){d.zooming=e.ctrlKey;anchor(d);d.pan=[0,0];}
        if(e.ctrlKey){d.factor*=Math.exp(-dy/100);d.gesture={x:e.clientX,y:e.clientY,spread:0};}
        else{d.pan[0]-=dx;d.pan[1]-=dy;d.gesture={x:d.anchor.x+d.pan[0],y:d.anchor.y+d.pan[1],spread:0};}
        if(!follow(d))return;
        clearTimeout(d.idle);d.idle=setTimeout(()=>{if(drag===d)release(d);},150);
      });
      // Safari's trackpad and touch pinch: cumulative scale about the gesture.
      on('gesturestart',e=>{
        if(drag)return;e.preventDefault();
        const d=arm(e,{factor:1});if(!d)return;
        d.gesture={x:e.clientX,y:e.clientY,spread:0};begin(d);
      });
      on('gesturechange',e=>{
        const d=drag;if(!d?.gesture)return;e.preventDefault();
        if(!(e.scale>0))return;
        d.factor=e.scale;d.gesture={x:e.clientX,y:e.clientY,spread:0};follow(d);
      });
      on('gestureend',e=>{const d=drag;if(!d?.gesture)return;e.preventDefault();release(d);});
      on('dragstart',e=>{if(e.isTrusted!==false&&transformLocal(transformBindings.get(id))&&!interactive(e)&&!e.target.closest?.('[draggable="true" i]'))e.preventDefault();});// a draggable node's own drag is the page's (LLP 1094.000 D6)
      on('click',e=>{if(suppressClick){suppressClick=false;e.preventDefault();e.stopPropagation();}});
    },
    attachHeightDrag(el,id,on) {
      let drag=null,suppressClick=false;
      const position=d=>sample(d.binding.targetEl,'height')?.[0];
      function stop() {
        const d=drag; drag=null; active.delete(id);
        if(!d) return;
        d.unwatch?.();
        if(d.h) { suppressClick=true; api.end(d.h,[0,0],true); }
        if(el.hasPointerCapture(d.pointer)) el.releasePointerCapture(d.pointer);
        releaseInteraction(d.pointer);
      }
      stop.valid=()=>!drag||bindingLive(drag.binding)&&(!drag.h||local(drag.h));
      drags.set(id,stop);
      on('pointerdown',e=>{
        const binding=heightBindings.get(id);
        const control=e.target.closest('button,a,input,textarea,select,[contenteditable]');
        if(!e.isPrimary||e.button!==0||!bindingLive(binding)||control&&el.contains(control)||lifts(e,el)) return;
        stop(); drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,binding,id,el,deferred:contacts().get(e.pointerId)==='pending'}; active.set(id,stop);
        if(drag.deferred)drag.unwatch=watchEnd(el,finish);
        // A fast first move can already leave a narrow header. Retain delivery
        // while intent is pending; motion takeover still waits for recognition.
        if(!drag.deferred)el.setPointerCapture(e.pointerId); e.preventDefault();
      });
      const move=e=>{
        if(!drag||drag.pointer!==e.pointerId) return false;
        if(e.type==='pointermove'&&e.pointerType==='mouse'&&e.buttons===0){stop();return false;}
        if(deferred(drag)) return false;
        if(!stop.valid()) { stop(); return false; }
        const current=drag;
        const dx=e.clientX-drag.x,dy=e.clientY-drag.y,slop=gesture().slop;
        if(!drag.h) {
          if(Math.abs(dx)>slop&&Math.abs(dx)>=Math.abs(dy)) { stop(); return false; }
          if(Math.abs(dy)<=slop||Math.abs(dy)<=Math.abs(dx)) return false;
          const value=position(drag);
          if(!Number.isFinite(value)||value<0) { stop(); return false; }
          const reply=request({op:'height-begin',view:id,property:'height',token:drag.binding.handleKey,x:value,y:0,now:now()});
          if(!reply.token||reply.target!==drag.binding.target) { stop(); return false; }
          adopt(reply.target,'height',reply,h=>{current.h=h;});
          if(drag!==current) return false;
          if(!drag.h) { stop(); return false; }
          drag.origin=e.clientY; drag.base=drag.h.value[0];
          el.setPointerCapture(e.pointerId);
        }
        const value=Math.max(0,Math.min(3.4028234663852886e38,drag.base-(e.clientY-drag.origin)));
        if(!api.move(drag.h,[value,0])) { stop(); return false; }
        if(drag!==current) return false;
        // CSS min/max may clamp a held sample. Release velocity follows actual
        // displayed height, never the finger's speed beyond that constraint:
        // the shown height goes into the engine's hold at the move's instant.
        const shown=position(drag);
        if(!Number.isFinite(shown)) { stop(); return false; }
        if(shown!==value) call('track',drag.h,[shown,0],drag.h.t);
        e.preventDefault(); if(e.type==='pointermove') e.stopPropagation(); return true;
      };
      on('pointermove',move);
      const finish=e=>{
        if(!drag||drag.pointer!==e.pointerId) return;
        if(e.type==='lostpointercapture'&&e.target!==el)return;
        if(e.type!=='pointerup'||!drag.h) { stop(); return; }
        if(!move(e)) return;
        const d=drag; drag=null; active.delete(id); suppressClick=true;
        const shown=position(d);
        // Final constrained sample precedes the synchronous authored snap. The
        // host checks this handle/target/token again before dispatching it,
        // at the engine's velocity over the heights shown (LLP 1057.001 §3).
        if(bindingLive(d.binding)&&live(d.h)&&api.move(d.h,[shown,0])) {
          const reply=request({op:'height-action',view:id,property:'height',token:d.h.token,x:shown,y:0,now:now()});
          if(reply.batch) applyBatch(reply.batch);
          api.end(d.h,'measured',reply.accepted!==true);
        } else api.end(d.h,[0,0],true);
        if(el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
        releaseInteraction(e.pointerId);
      };
      on('pointerup',finish); on('pointercancel',finish); on('lostpointercapture',finish);
      on('click',e=>{if(suppressClick){suppressClick=false;e.preventDefault();e.stopPropagation();}});
    },
    attachSwipe(el,id,on) {
      let drag=null,suppressClick=false;
      const {knee,resistance}=gesture();
      const rubber=x=>Math.abs(x)<=knee?x:Math.sign(x)*(knee+(Math.abs(x)-knee)*resistance);
      const inverse=x=>Math.abs(x)<=knee?x:Math.sign(x)*(knee+(Math.abs(x)-knee)/resistance);
      // `swiperight`, `swipeleft` or both (Charlie, 2026-11-10): the screen's
      // directions, a right-to-left layout's too, as on the native hosts.
      const ways=()=>{const on=el.exactHandlers??el.dataset.exactOn?.split(' ')??[];return [on.includes('swiperight'),on.includes('swipeleft')];};
      const progressOf=x=>{const [right,left]=ways();return Math.max(0,Math.min(1,(right&&left?Math.abs(x):left?-x:x)/knee));};
      // A swiped card may drive a drag timeline (LLP 1057.003 D4's list):
      // its consumers follow in this event, as the transform drag's `present`.
      const track=(h,value)=>{
        if(!api.move(h,value))return false;
        if(h.property==='translate'&&h.el.style.getPropertyValue('--exact-drag-timeline'))followTimelines();
        return true;
      };
      function stop() {
        const ended=drag; drag=null; active.delete(id);
        if(ended) {
          ended.unwatch(); ended.unhear();
          contacts().delete(ended.pointer);
          if(ended.holds) suppressClick=true;
          for(const h of ended.holds??[]) api.end(h,[0,0],true);
          if(el.hasPointerCapture(ended.pointer)) el.releasePointerCapture(ended.pointer);
          releaseInteraction(ended.pointer);
        }
      }
      drags.set(id,stop);
      on('pointerdown',e=>{
        if(!e.isPrimary||e.button!==0||!eligible(el)||e.target.closest('input,textarea,[contenteditable]')||pressable(e,el))return;
        stop(); drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,mouse:e.pointerType==='mouse'}; active.set(id,stop);
        contacts().set(e.pointerId,'pending');
        drag.unwatch=watchEnd(el,finish);
        // The drag may be a draggable ancestor's, dispatched outside this node, and the move it decides by may land
        // outside the node too (Chromium sends it to the element now under the pointer), so both are heard on the document.
        const doc=el.ownerDocument,contact=drag;
        const moved=e=>{if(drag===contact&&e.pointerId===contact.pointer&&!contact.holds){contact.lastX=e.clientX;contact.lastY=e.clientY;}};
        doc.addEventListener('dragstart',dragstart,true); doc.addEventListener('pointermove',moved,true);
        drag.unhear=()=>{doc.removeEventListener('dragstart',dragstart,true);doc.removeEventListener('pointermove',moved,true);};
      });
      // @ref LLP 1094.000 D8 — a swipe beside the browser's own drag. The browser starts a draggable node's drag
      // before the swipe can decide. A contact the swipe holds cancels it, and so does a mouse's whose movement so
      // far is sideways in a direction the swipe would take, or is not known yet (Firefox starts the drag before the
      // pointermove of a first move past its threshold), as rule 4 ranks the swipe first. A cancelled drag leaves
      // the pointer stream to the swipe. A finger lifts by resting, not by moving, so only a hold cancels its drag.
      // A drag that goes ends the swipe's contact.
      const dragstart=e=>{
        // Only a drag on this contact's path: begun inside the row or at a node around it. A script's is none.
        if(e.isTrusted===false||!drag||!(el.contains(e.target)||e.target.contains?.(el)))return;
        const [right,left]=ways(),shown=sample(el,'translate')?.[0]??0;
        const takes=dx=>dx>0?right||shown<0:left||shown>0;
        const dx=drag.lastX===undefined?null:drag.lastX-drag.x,dy=(drag.lastY??drag.y)-drag.y;
        const sideways=dx===null?right||left||shown!==0:Math.abs(dx)>Math.abs(dy)&&takes(dx);
        if(drag.holds||drag.mouse&&sideways){e.preventDefault();return;}
        // Read once the event has run, as another listener may still cancel it (a node that carries nothing).
        const contact=drag; setTimeout(()=>{if(!e.defaultPrevented&&drag===contact)stop();});
      };
      const move=e=>{
        if(!drag||e.pointerId!==drag.pointer)return false;
        if(e.type==='pointermove'&&e.pointerType==='mouse'&&e.buttons===0){stop();return false;}
        if(!eligible(el)){stop();return false;}
        const dx=e.clientX-drag.x,dy=e.clientY-drag.y;
        drag.lastX=e.clientX; drag.lastY=e.clientY;
        if(!drag.holds) {
          const slop=gesture().slop;
          if(Math.abs(dy)>slop&&Math.abs(dy)>=Math.abs(dx)){stop();return false;}
          if(Math.abs(dx)<=slop||Math.abs(dx)<=Math.abs(dy))return false;
          // Its own direction, or back toward rest from a hold caught away from it.
          const [right,left]=ways(),shown=sample(el,'translate')?.[0]??0;
          if(dx>0?!(right||shown<0):!(left||shown>0)){stop();return false;}
          const h=api.begin(id,'translate'); if(!h){stop();return false;}
          contacts().set(e.pointerId,'claimed'); globalThis.exact?.pressClaimed?.(e.pointerId);
          drag.holds=[h]; drag.origin=e.clientX; drag.base=[...h.value]; drag.raw=inverse(h.value[0]);
          // One authored companion, at most two additional property holds.
          const indicator=[...el.children].find(n=>n.getAttribute('swipeIndicator')==='true');
          if(indicator) for(const property of ['opacity','scale']) {
            const h=api.begin(Number(indicator.dataset.view),property); if(h)drag.holds.push(h);
          }
          for(const h of drag.holds) h.base=[...h.value];
          el.setPointerCapture(e.pointerId);
          drag.unwatch();
        }
        const h=drag.holds[0], displacement=e.clientX-drag.origin;
        const x=displacement===0?drag.base[0]:rubber(drag.raw+displacement);
        if(!track(h,[x,drag.base[1]])){stop();return false;}
        const progress=progressOf(x), caught=progressOf(drag.base[0]);
        for(const companion of drag.holds.slice(1)) {
          const base=companion.base[0];
          const value=progress===caught?base:progress<caught?base*progress/caught:base+(1-base)*(progress-caught)/(1-caught);
          track(companion,[value,companion.property==='scale'?value:0]);
        }
        e.preventDefault(); if(e.type==='pointermove') e.stopPropagation(); return true;
      };
      on('pointermove',move);
      const finish=e=>{
        if(!drag||drag.pointer!==e.pointerId)return;
        // Taking capture from a text child bubbles that child's capture loss here.
        if(e.type==='lostpointercapture'&&e.target!==el)return;
        if(!drag.holds){stop();return;}
        if(e.type==='pointerup'&&!move(e))return;
        const ended=drag; drag=null; active.delete(id); suppressClick=true;
        ended.unhear(); contacts().delete(ended.pointer);
        const [h,...companions]=ended.holds, cancel=e.type!=='pointerup';
        const [right,left]=ways(), past=right&&h.value[0]>=knee||left&&h.value[0]<=-knee;
        api.finish(h,h.value,'measured',!cancel&&past,cancel);
        for(const companion of companions) api.end(companion,'measured',cancel);
        if(el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
      };
      on('pointerup',finish); on('pointercancel',finish); on('lostpointercapture',finish);
      on('click',e=>{if(suppressClick){suppressClick=false;e.preventDefault();e.stopPropagation();}});
    },
  };
  return api;
}

// Android Chrome recognizes contextmenu at its platform long-press time;
// Safari needs the 500 ms fallback. Before recognition, let a quick swipe scroll.
// touch-action is fixed at pointerdown, so touchmove must cancel after the lift.
export function reorderPress(e, el, lift, abandon) {
  if (!['touch', 'pen'].includes(e.pointerType)) return { move: () => true, block() {}, clear() {} };
  const pansY = reorderPansY(e.target?.nodeType === 1 ? e.target : el);
  let active = false, stopped = false, last = e;
  const begin = () => {
    clearTimeout(timer);
    if (stopped || active) return;
    active = lift(last) === true;
    if (!active) abandon();
  };
  const timer = setTimeout(begin, 500);
  return {
    block(event) {
      if (!stopped && event.type === 'contextmenu') begin();
      if (active && !stopped) event.preventDefault();
    },
    move(v) {
      last = v;
      if (!active && v.timeStamp - e.timeStamp >= 500) begin();
      if (!active && Math.hypot(v.clientX - e.clientX, v.clientY - e.clientY) >= 8) {
        if (pansY) abandon();
        else { active = true; clearTimeout(timer); }
      }
      return active;
    },
    clear() {
      stopped = true; clearTimeout(timer);
    },
  };
}

// One physical Arrange contact and its settling source; Common owns logical keys.
// A grip whose list has a `reorderGroup` is `group-glue.js`'s (LLP 1094): the
// ghost, the target lists, the hold and the keys; `grouped` is its controller.
export function arrangeController({views,collections,motion,request,applyBatch,now,generation,inert,ready=()=>true,grouped=null,root=null,viewOf,log}) {
  const bindings=new Map(),groups=new Map();let current=null,edge=null,edgeTime=null,busy=false,pending=null;
  const group=grouped?.({views,collections,request,applyBatch,now,ready,inert,root,viewOf,log,gripOf:view=>[...bindings.values()].find(b=>b.wrapper===view)?.el});
  const live=b=>b&&b.generation===generation()&&views.get(b.id)===b.el&&views.get(b.wrapper)===b.row&&b.el.isConnected;
  function mapping(b,y) {
    if(!live(b)||b.el.closest('[disabled]')||inert(b.el)||!b.el.getClientRects().length)return null;
    for(let el=b.el;el;el=el.parentElement) {
      const cs=getComputedStyle(el),translate=cs.translate==='none'?[0,0]:cs.translate.split(/\s+/).map(parseFloat);
      if(cs.visibility!=='visible'||cs.transform!=='none'||cs.perspective!=='none'||!['none','0deg'].includes(cs.rotate)
        ||!['none','1'].includes(cs.scale)||!['1','normal',''].includes(cs.zoom)||el!==b.row&&translate.some(v=>v!==0))return null;
      for(const a of el.getAnimations())if(a.effect?.target===el&&!['idle','finished'].includes(a.playState)) {
        const forbidden=['scale','--exact-scale','--exact-scale-y','--exact-press-factor','rotate','transform','perspective','zoom',...(el===b.row?[]:['translate'])];
        if(forbidden.includes(a.transitionProperty)||a.effect.getKeyframes().some(f=>forbidden.some(p=>p in f)))return null;
      }
    }
    return collections.reorderMapping(b.list,y);
  }
  const facts=(d,op,extra={})=>({...d.binding,...d.map,op,token:d.token??0,x:d.value?.[0]??0,y:d.value?.[1]??0,now:now(),...extra});
  const call=(d,op,extra)=>request(facts(d,op,extra));
  function adoptReply(d,r,captured=[]) {
    if(r.accepted!==true)return false;
    d.token=r.token??d.token;d.frame=r.frame??d.frame;d.terminal=r.terminal??d.terminal;
    motion.adoptReorder(d.frame??[],captured,d.binding.runtime);
    if(r.batch)applyBatch(r.batch);return current===d;
  }
  function stopEdge(){if(edge!==null)cancelAnimationFrame(edge);edge=null;edgeTime=null;}
  function clearContact(d) {
    d.clearPress?.();stopEdge();if(d.binding.el.hasPointerCapture(d.pointer))d.binding.el.releasePointerCapture(d.pointer);
    for(const [el,name,fn] of d.listeners??[])el.removeEventListener(name,fn);
    d.listeners=[];
  }
  function finish(d) {
    if(current!==d)return;
    const r=call(d,'reorder-finish');if(r.accepted!==true)return;
    // Remove identity before applying a receipt or promise can reenter.
    current=null;clearContact(d);motion.raiseReorder(d.binding.wrapper,false);
    collections.releaseRetainedInteraction(d.lease);if(r.batch)applyBatch(r.batch);
  }
  function terminal(d,cancel=false) {
    if(current!==d||d.phase!=='active')return;
    d.phase='terminalizing';clearContact(d);busy=true;
    try {
      const captured=motion.captureReorder(d.frame??[]);
      // The release velocity is the engine's (LLP 1057.001 §3).
      let r=call(d,cancel?'reorder-cancel':'reorder-terminal',{rows:captured});
      if(r.accepted!==true&&!cancel)r=call(d,'reorder-cancel',{rows:captured});
      if(!adoptReply(d,r,captured)){d.phase='active';return;}
      const old=new Map(captured.map(s=>[s.key,s]));
      const survivors=(d.frame??[]).filter(row=>row.hold!=='0'&&old.has(row.key)).map(row=>({...old.get(row.key),...row}));
      const rebased=motion.rebaseReorder(survivors);
      r=call(d,'reorder-rebase',{rows:rebased});
      if(r.accepted!==true){d.phase='terminalizing';return;}
      motion.releaseReorder(rebased);d.phase='settling';
      if(r.batch)applyBatch(r.batch);
      motion.settleReorder(d.binding.wrapper,()=>finish(d),()=>current===d&&d.phase==='settling');
    } finally {busy=false;}
  }
  function sampleMove(d,x,y) {
    if(current!==d||d.phase!=='active')return false;
    d.x=x;d.y=y;const m=mapping(d.binding,y);if(current!==d||d.phase!=='active'||m===undefined)return false;if(!m){terminal(d,true);return false;}
    d.map=m;d.x=x;d.y=y;d.value=[d.base[0],d.base[1]+y-d.originY+m.raw-d.originRaw];
    const source=d.frame?.find(r=>r.key===d.binding.wrapperKey);
    const captured=source?[{...source,value:d.value,el:d.binding.row}]:[];
    // The existing hold is already adopted: use the fixed packet to update Rust,
    // then update the same DOM overlay without an extra clock/lowering call.
    const r=call(d,'reorder-preview');if(!adoptReply(d,r,captured)){terminal(d,true);return false;}
    motion.presentReorder(d.binding.wrapper,source?.hold,d.value);return true;
  }
  function edgeRange(d) {
    const m=d.map,offset=d.y-m.portTop,direction=offset<32?-1:offset>m.portHeight-32?1:0;
    // Translate contributes to browser scroll overflow. Never chase the held
    // source beyond the collection's certified untransformed content extent.
    return {m,direction,available:Math.max(0,direction<0?m.raw:m.totalExtent-m.portHeight-m.raw)};
  }
  function edges(d) {
    if(current!==d||d.phase!=='active')return;
    const range=edgeRange(d);if(!range.direction||!range.available){stopEdge();return;}
    if(edge!==null)return;
    edge=requestAnimationFrame(at=>{edge=null;
      if(current!==d||d.phase!=='active'||!ready()||!Number.isFinite(at)){stopEdge();return;}
      // 720 CSS px/s, with at most 32ms of catch-up after a delayed frame.
      // The first frame after idle establishes a fresh rAF clock origin.
      const dt=edgeTime===null?0:Math.min(32,Math.max(0,at-edgeTime));edgeTime=at;
      const {m,direction,available}=edgeRange(d);
      if(!direction||!available){stopEdge();return;}
      if(!dt){edges(d);return;}
      const before=m.port.scrollTop;m.port.scrollTop+=direction*Math.min(available,720*dt/1000);
      if(m.port.scrollTop!==before&&sampleMove(d,d.x,d.y))edges(d);else stopEdge();
    });
  }
  function down(b,e) {
    if(!ready()||!e.isPrimary||e.button!==0||e.target.closest('input,textarea,select,[contenteditable]'))return;
    if(group&&(groups.get(b.id)?.group||groups.get(b.id)?.section)){group.down(b,e,groups.get(b.id));return;}
    let reservation=null,returning=current?.phase==='settling'&&current.binding.wrapper===b.wrapper?current:null;
    // A tap or horizontal refusal is not a takeover. Keep the old Terminal
    // and its return/pin owner until replacement recognition actually succeeds.
    if(current&&!returning){
      if(current.phase==='active')terminal(current,true);
      if(current?.phase==='settling'){
        if(current.binding.wrapper===b.wrapper){
          reservation=collections.transferRetainedInteraction(current.lease,b.row,e.pointerId);
          if(!reservation)return; // Keep the still-visible old source on refusal.
        }
        finish(current);
      }
      if(current)return;
    }
    pending?.();b=bindings.get(b.id);if(!b){collections.releaseRetainedInteraction(reservation);return;}
    if(!reservation&&!returning)collections.reorderContact(b.el,e.pointerId);
    let contact={x:e.clientX,y:e.clientY},drag=null;
    const events=[],on=(el,name,fn)=>{el.addEventListener(name,fn);events.push([el,name,fn]);};
    const cleanup=()=>{press?.clear();for(const [el,name,fn]of events)el.removeEventListener(name,fn);if(pending===cleanup)pending=null;if(!drag){if(reservation)collections.releaseRetainedInteraction(reservation);else collections.releaseInteraction(e.pointerId);}};
    cleanup.handle=b.id;
    pending=cleanup;
    let press;
    const moved=(v,held=false)=>{
      if(v.pointerId!==e.pointerId||!held&&!press.move(v))return;
      if(!drag){
        const dx=v.clientX-contact.x,dy=v.clientY-contact.y;
        if(!held&&Math.abs(dx)>8&&Math.abs(dx)>Math.abs(dy)){cleanup();return;}
        if(!held&&Math.abs(dy)<8)return;
        if(returning){
          if(current!==returning||!mapping(b,v.clientY)){cleanup();return;}
          reservation=collections.transferRetainedInteraction(returning.lease,b.row,e.pointerId);
          if(!reservation)return;
          finish(returning);returning=null;
          if(current){cleanup();return;}
          b=bindings.get(b.id);if(!b){cleanup();return;}
        }
        const m=mapping(b,v.clientY);
        const lease=m&&(reservation?collections.transferRetainedInteraction(reservation,b.el,e.pointerId):collections.retainInteraction(b.el,e.pointerId));
        if(reservation&&m!==null&&!lease)return; // Await another sample/feedback; pointerup releases this one reservation.
        if(!m||!lease){cleanup();return;}
        if(reservation)reservation=lease;
        const captured=motion.captureReorder([{view:b.wrapper,key:b.wrapperKey,hold:'0'}]);
        if(captured.length!==1){collections.releaseRetainedInteraction(lease);cleanup();return;}
        const d={binding:b,map:m,lease,pointer:e.pointerId,phase:'active',value:captured[0].value,base:captured[0].value,
          originY:v.clientY,originRaw:m.raw,x:v.clientX,y:v.clientY,listeners:events,clearPress:()=>press.clear()};
        current=d;busy=true;let ok;
        try{ok=adoptReply(d,call(d,'reorder-begin'),captured);}finally{busy=false;}
        if(!ok){current=null;collections.releaseRetainedInteraction(lease);cleanup();return;}
        drag=d;pending=null;motion.raiseReorder(b.wrapper,true);b.el.setPointerCapture(v.pointerId);
        on(m.port,'scroll',()=>{if(!busy&&sampleMove(d,d.x,d.y))edges(d);});
      }
      if(sampleMove(drag,v.clientX,v.clientY)){v.preventDefault();v.stopPropagation();edges(drag);}
    };
    b.press=press=reorderPress(e,b.el,v=>{moved(v,true);return !!drag;},cleanup);
    on(b.el.ownerDocument,'pointermove',moved);
    on(b.el.ownerDocument.defaultView,'blur',()=>{cleanup();if(drag)terminal(drag,true);});
    // A touch is implicitly captured by the element it lands on, often the
    // grip's text child; taking capture to the grip bubbles that child's
    // capture loss here, which is not the contact ending (habits F10).
    const up=v=>{if(v.pointerId!==e.pointerId||v.type==='lostpointercapture'&&v.target!==b.el)return;cleanup();if(!drag)return;
      const cancel=v.type!=='pointerup';if(!cancel&&!sampleMove(drag,v.clientX,v.clientY)){terminal(drag,true);return;}
      terminal(drag,cancel);};
    for(const name of ['pointerup','pointercancel','lostpointercapture'])on(b.el.ownerDocument,name,up);
  }
  function destroy(id) {
    const b=bindings.get(id);if(!b)return;group?.release(b);
    b.el.removeAttribute('data-exact-reorder-grip');
    b.el.removeEventListener('pointerdown',b.down);b.el.removeEventListener('touchmove',b.block);b.el.removeEventListener('contextmenu',b.block);bindings.delete(id);
    if(pending?.handle===id)pending();
    // The completed batch supplies the terminal frame and surviving source
    // wrapper. Preserve that hold/pin until commit can capture and rebase it.
  }
  return {
    binding(op) {
      const old=bindings.get(op.id);
      if(old&&['runtime','handleKey','listKey','wrapperKey','rootKey','rowEpoch'].every(k=>old[k]===op[k])&&live(old))return;
      destroy(op.id);
      if(op.list===null||!views.has(op.id)||!views.has(op.wrapper))return;
      const b={...op,el:views.get(op.id),row:views.get(op.wrapper),generation:generation()};
      b.down=e=>down(b,e);b.block=e=>b.press?.block(e);
      // The wasm host replaces cssText when the authored style changes.
      const doc=b.el.ownerDocument;
      if(!doc.getElementById('exact-reorder-grips'))doc.head.append(Object.assign(doc.createElement('style'),{
        id:'exact-reorder-grips',textContent:'[data-exact-reorder-grip]{-webkit-user-select:none;user-select:none;-webkit-touch-callout:none}',
      }));
      b.el.setAttribute('data-exact-reorder-grip','');
      // Chromium decides whether touchmove can cancel scrolling before pointerdown.
      b.el.addEventListener('touchmove',b.block,{passive:false});b.el.addEventListener('contextmenu',b.block);
      bindings.set(op.id,b);b.el.addEventListener('pointerdown',b.down);
      if(groups.has(op.id))group?.bind(b,groups.get(op.id));
    },
    cancel(id) {
      if (current && views.get(current.binding.list)?.id === id) terminal(current, true);
      group?.cancel(id);
    },
    // A grip's group and whether the keys may drive it (LLP 1094 D1, D9).
    group(op) {groups.set(op.id,op);const b=bindings.get(op.id);if(b)group?.bind(b,op);},
    destroy,
    state(op) {if(op.grouped){group?.state(op);return;}
      if(current&&op.runtime===current.binding.runtime&&op.token===current.token){current.frame=op.frame;current.terminal=op.terminal;}},
    commit() {
      group?.commit();
      if(busy||!current||collections.reporting())return;const d=current;busy=true;let invalid=false;
      try{if(d.phase==='active'){
        const m=d.terminal?null:mapping(d.binding,d.y);invalid=m===null;
        if(m&&['raw','portWidth','portHeight','rowWidth','scrollSequence'].some(k=>m[k]!==d.map[k]))sampleMove(d,d.x,d.y);
      }}finally{busy=false;}
      if(invalid)terminal(d,true);if(current!==d)return;
      if(d.phase==='active'){motion.raiseReorder(d.binding.wrapper,true);edges(d);}
      if(d.phase==='settling'&&motion.reorderSettled(d.binding.wrapper))finish(d);
    },
    reset() {
      group?.reset();
      if(current){if(current.phase==='active')terminal(current,true);if(current?.phase==='settling')finish(current);}
      if(current){clearContact(current);collections.releaseRetainedInteraction(current.lease);motion.raiseReorder(current.binding.wrapper,false);current=null;}
      for(const b of bindings.values()){b.el.removeAttribute('data-exact-reorder-grip');b.el.removeEventListener('pointerdown',b.down);b.el.removeEventListener('touchmove',b.block);b.el.removeEventListener('contextmenu',b.block);}
      pending?.();pending=null;bindings.clear();stopEdge();
    },
  };
}

if (globalThis.exact) globalThis.exact.motionGlue = { motionBytes, motionController, arrangeController };
