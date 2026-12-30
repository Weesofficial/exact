// The rows of the list `id` that show at least `threshold` of their area (`scroll.visibleKeys`).
// The tree reports a row that a turn or a scroll mounts, moves or reuses. The browser then reports
// what shows after layout, all rows at once, and only that report changes the answer.
// `kind` is the declared type of a key. The compiler cannot compare it with a list whose id is computed.
function visibleRows(id,threshold,kind/*development{*/,mismatch/*}else{*//*}development*/){
  /*item*/
  const watch={keys:null},rows=new Map(),shown=new Set(),flat=new Set();
  let list=null,order=[]/*development{*/,warned=false/*}else{*//*}development*/;
  const answer=keys=>{
    if(JSON.stringify(keys)===JSON.stringify(watch.keys))return;
    watch.keys=keys;
    visibleRows.turn=(visibleRows.turn||0)+1;
    platformSample();
  };
  // A row whose edge only touches the port does not show. With a threshold of zero the browser
  // would report the touch and not the next pixel.
  const least=threshold||1e-6;
  const seen=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting,intersectionRatio,boundingClientRect:{width,height}} of entries)
      if(isIntersecting&&width*height>0&&intersectionRatio>=least)shown.add(target);
      else shown.delete(target);
    if(!list)return;
    const keys=order.filter(row=>shown.has(row)).map(row=>{
      const key=windowItemKey(rows.get(row));
      return JSON.parse(key.slice(0,key.lastIndexOf(':')));
    }),fits=keys.filter(key=>typeof key===kind);
    /*development{*/if(fits.length<keys.length&&!warned){
      warned=true;
      console.warn(mismatch);
    }
    /*}else{*//*}development*/answer(fits);
  },{threshold:least});
  const ask=node=>{seen.unobserve(node);seen.observe(node);};
  // A row without area has a ratio of one, so the browser does not report that a whole row lost
  // its area or got it back.
  const sizes=new ResizeObserver(entries=>{
    for(const {target,borderBoxSize:[{blockSize,inlineSize}]} of entries){
      const empty=!(blockSize*inlineSize);
      if(empty===flat.has(target))continue;
      if(empty)flat.add(target);else flat.delete(target);
      ask(target);
    }
  });
  const forget=row=>{seen.unobserve(row);sizes.unobserve(row);rows.delete(row);shown.delete(row);flat.delete(row);};
  const read=changes=>{
    /*repeated{*/// In a page of an outlet or a row, a fixed `id` has its site and keys after it, as in `words@7:%5B...%5D`.
    const name=CSS.escape(id);
    const lists=[...r.querySelectorAll('#'+name+',[id^='+name+'\\@][id$="%5D"]')];
    // The open page comes after the pages that it covers.
    const node=lists.findLast(n=>!n.closest('[inert]'))??lists.at(-1);
    /*}else{*/const node=r.querySelector('#'+CSS.escape(id));/*}repeated*/
    const rail=node?.firstElementChild,box=rail?.dataset.k==='window-rail'?rail:node;
    if(node===list&&changes&&!changes.some(c=>c.target===box||c.target.parentNode===box))return;
    if(node!==list){[...rows.keys()].forEach(forget);if(list)seen.unobserve(list);list=node;}
    if(!list)return answer(null);
    order=[...box.children].filter(row=>row.dataset.k);
    // Published rows get their keys with the first turn that is accepted.
    if(!order.length&&!rows.size&&box.children.length)return;
    const left=new Set(rows.keys());
    for(const row of order){
      const key=row.dataset.k.replace(/^w:/,'');
      left.delete(row);
      if(rows.get(row)===key)continue;
      // A reused row reports again under its new key.
      shown.delete(row);
      rows.set(row,key);
      sizes.observe(row);
      ask(row);
    }
    left.forEach(forget);
    // The list itself asks for a report when rows only left or changed places.
    ask(list);
  };
  const tree=new MutationObserver(read);
  watch.stop=()=>{tree.disconnect();sizes.disconnect();seen.disconnect();};
  (visibleRows.all||=[]).push(watch);
  queueMicrotask(()=>{
    if(hidden)return;
    tree.observe(r,{childList:true,subtree:true,attributes:true,attributeFilter:['data-k','id'/*repeated{*/,'inert'/*}else{*//*}repeated*/]});
    read();
  });
  return watch;
}
