function $calendarDiff(a,b,unit){
  function read(s){
    if(!/^\d{4}-\d\d-\d\d$/.test(s))return null;
    const d=new Date(s);
    return Number.isFinite(+d)&&d.toISOString().slice(0,10)===s?d:null;
  }
  const x=read(a),y=read(b);
  if(!x||!y)return null;
  if(unit==='days')return (y-x)/86400000;
  const years=y.getUTCFullYear()-x.getUTCFullYear();
  const months=unit==='months',i=months?8:5;
  const n=months?years*12+y.getUTCMonth()-x.getUTCMonth():years;
  return n-Math.sign(n)*(n>0?b.slice(i)<a.slice(i):a.slice(i)<b.slice(i));
}
