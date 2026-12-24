// Reads over live sources (LLP 1016.004). A quiet ask never becomes the row's active
// request, so the page does not show it as pending. This state is outside the turn's
// snapshot: a refused turn does not undo an ask.
const feeds=new Map();
/*writes{*/let feedWrites=[];/*}else{*//*}writes*/
function feedWait(f,ms){
  clearTimeout(f.timer);
  f.timer=setTimeout(()=>{if(feedStart(f))release();},ms);
}
// A set timer marks a feed that is due. On a hidden page it stays due until the page returns.
function feedStart(f){
  const row=resources[f.index];
  f.entry=null;
  f.timer||=-1;
  if(hidden||document.hidden||!r.isConnected)return false;
  clearTimeout(f.timer);
  f.timer=0;
  f.entry={resource:f.index,request:/*request*/,forced:true};
  return true;
}
// The quiet asks that belong in the request book after a turn.
function feedAsks(){
  /*writes{*/const writes=mutations.flatMap(m=>m.active),sent=writes.some(e=>!feedWrites.includes(e)),
    settled=!sent&&feedWrites.some(e=>!writes.includes(e)),
    // The next queued write leaves in this task, so an ask made now would be replaced.
    queued=mutations.some(m=>m.waiting.length&&m.stalled===null);
  feedWrites=writes;
  /*}else{*//*}writes*/resources.forEach((row,index)=>{
    const f=feeds.get(index);
    if(row.entries||!row.enabled||![/*live*/].includes(row.family??index)){
      clearTimeout(f?.timer);
      feeds.delete(index);
      return;
    }
    if(row.active){
      /*writes{*/if(settled&&row.active.capability)row.active={...row.active,capability:null,forced:true};
      /*}else{*//*}writes*/if(f?.open===row.active)return;
      clearTimeout(f?.timer);
      feeds.set(index,{index,open:row.active,failures:0});
    }else if(!f){
      // The page was built with this answer.
      const built={index,failures:0};
      feeds.set(index,built);
      feedStart(built);
    }/*writes{*/else if(settled&&!queued&&(f.timer||f.entry))feedStart(f);
    else if((sent||settled)&&f.entry){
      f.entry=null;
      feedWait(f,1000);
    }/*}else{*//*}writes*/
  });
  return [...feeds.values()].flatMap(f=>f.entry||[]);
}
function feedRetry(f){feedWait(f,Math.min(1000*2**f.failures++,30000));}
// The page could not show an answer. The next one may be no different, so back off.
function feedRefused(entry){
  const f=/*writes{*/entry.mutation===undefined&&/*}else{*//*}writes*/feeds.get(entry.resource);
  if(!f?.timer)return;
  f.failures=f.before;
  feedRetry(f);
}
// Decode a reply and schedule the next ask. Undefined when the page already shows the
// answer, or when the failure is the first in a row and an answer is on screen.
function feedAnswer(entry,reply){
  const f=/*writes{*/entry.mutation===undefined&&/*}else{*//*}writes*/feeds.get(entry.resource);
  if(!f)return decodeReply(entry,reply);
  const row=resources[entry.resource],quiet=f.entry===entry,{kind,status}=reply,ok=!kind&&status>=200&&status<300;
  f.entry=null;
  f.before=f.failures;
  const answer=decodeReply(entry,reply);
  if(!answer.failure){
    const changed=JSON.stringify(answer.value)!==JSON.stringify(row.value);
    f.failures=0;
    feedWait(f,quiet&&changed?250:1000);
    return !quiet||changed||row.failed?answer:undefined;
  }
  if(kind?kind!=='Refused':ok||status>=500||status===408||status===429){
    feedRetry(f);
    if(quiet&&f.failures===1)return;
  }
  return answer;
}
document.addEventListener('visibilitychange',()=>{
  if(!document.hidden&&[...feeds.values()].filter(f=>(f.timer||f.entry)&&feedStart(f)).length)release();
});
