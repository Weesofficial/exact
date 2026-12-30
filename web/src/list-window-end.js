// Bit 1 of `hold` opens the list at its end. Bit 2 keeps a reader who is at the end there.
const windowEnd=({port})=>port.scrollHeight-port.clientHeight;
// A new offset comes from the reader, a reveal or a restored visit, unless a shorter list clamped it.
function windowMoved(state){
  // Text that replaces other text can make its field small for a moment. The larger list then clamps the offset.
  if(state.edited)return;
  const {port,hold,seenAt,seenEnd}=state,y=port.scrollTop,end=windowEnd(state);
  if(y===seenAt||y<seenAt&&end<seenEnd&&y>=end-1)return;
  state.seenAt=y;
  state.opened=true;
  // Rows can arrive between two bands, so the end that the reader saw counts too.
  /*glides{*/
  // A smooth reveal can start at the end or pass it. The reader stays there only if it rests there.
  if(state.glide)state.stays=0;else
  /*}else{*//*}glides*/state.stays=hold&2&&y>=Math.min(seenEnd??end,end)-1;
}
// Places a list that stays at its end, and returns its offset.
function windowStay(state,rows){
  const {port,rail,hold,stays,offsetAt,rowAt}=state;
  if(stays){
    const total=offsetAt(rows.length);
    if(state.publish)state.publish(total,true);else rail.style.height=total+'px';
    const end=windowEnd(state);
    // A reader who moves less than a pixel at a time stays where they are until the end moves.
    if(end!==state.seenEnd||state.edited)port.scrollTo({top:end,behavior:'instant'});
  }
  state.edited=0;
  const end=state.seenEnd=windowEnd(state),y=state.seenAt=port.scrollTop,at=y-(state.inset??0);
  if(!state.opened&&rows.length){
    const last=Math.min(rows.length,rowAt(at+port.clientHeight)+1);
    let i=rowAt(Math.max(0,at));
    while(i<last&&state.measured?.(rows[i].key)!==false)i++;
    if(i>=last){
      state.opened=true;
      state.stays=hold&2&&(stays||end<=0);
    }
  }
  if(stays)return at;
}
// A reveal wins over the end. Only a reader whom it leaves there stays, so a smooth one starts first.
function windowReveal(state,top){
  const {port}=state,y=port.scrollTop;
  state.opened=true;
  state.stays=0;
  state.seenAt=Math.abs(y-Math.max(0,Math.min(top,windowEnd(state))))>1?y:NaN;
}
// A route places its scrollers for each visit. A saved offset wins. Without one the list opens again.
function windowVisit(state,saved){
  state.seenAt=saved?NaN:0;
  if(saved)return;
  state.opened=false;
  state.seenEnd=undefined;
  state.stays=state.hold&1;
  // Even a list that opens at its start needs a band, which sees whether it has an end to follow.
  state.queue();
  if(state.stays){
    state.seenAt=state.port.scrollTop;
    return true;
  }
}
