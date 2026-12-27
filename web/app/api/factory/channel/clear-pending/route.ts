import {NextRequest,NextResponse} from 'next/server';
export const dynamic='force-dynamic';
const bad=(status:number,error:string)=>NextResponse.json({error},{status,headers:{'Cache-Control':'no-store'}});
const num=(v:unknown)=>typeof v==='number'&&Number.isSafeInteger(v)&&v>=0;

// Issue42: strict same-origin proxy for the one global clear action.
// Body must be exactly {"confirm":true}; no target/stream parameters,
// no client token, no implicit retry. Backend busy/refused reports
// pass through as 409; partial/unknown are shown as-is.
export async function POST(req:NextRequest){
 const host=req.headers.get('host')||'';
 const origin=req.headers.get('origin');
 const site=req.headers.get('sec-fetch-site');
 if(!/^(127\.0\.0\.1|localhost)(:\d{1,5})?$/.test(host))return bad(403,'forbidden');
 if(origin!=='http://'+host||(site&&site!=='same-origin'))return bad(403,'cross_origin');
 if(req.nextUrl.search)return bad(400,'invalid_query');
 const token=process.env.BRIDGE_API_TOKEN;
 if(!token)return bad(503,'token_unavailable');
 const port=process.env.BRIDGE_API_PORT||'18765';
 if(!/^\d{1,5}$/.test(port)||Number(port)<1||Number(port)>65535)return bad(503,'backend_config');
 if(!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(req.headers.get('content-type')||''))return bad(415,'json_required');
 let body='';
 try{
  const reader=req.body?.getReader();
  if(!reader)return bad(400,'invalid_body');
  const decoder=new TextDecoder('utf-8',{fatal:true});
  let size=0;
  for(;;){
   const {done,value}=await reader.read();
   if(done)break;
   size+=value.byteLength;
   if(size>1024){await reader.cancel();return bad(413,'too_large');}
   body+=decoder.decode(value,{stream:true});
  }
  body+=decoder.decode();
  const b=JSON.parse(body);
  if(!b||typeof b!=='object'||Array.isArray(b)||Object.keys(b).length!==1||b.confirm!==true)return bad(400,'invalid_body');
 }catch{return bad(400,'invalid_body');}
 try{
  const r=await fetch('http://127.0.0.1:'+port+'/api/v1/channel/clear-pending',{
   method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},
   body,cache:'no-store',signal:AbortSignal.any([req.signal,AbortSignal.timeout(35000)])
  });
  if(r.status!==200&&r.status!==409)return bad(r.status===503?503:502,'clear_backend_rejected');
  const data=await r.json();
  const dirs=data?.directions;
  if(!data||!['complete','complete_with_retained','partial','unknown','busy','refused'].includes(data.status)||
   !(data.reason===null||typeof data.reason==='string')||!num(data.cutoff)||
   !Array.isArray(dirs)||dirs.length!==2||
   !dirs.every((d:any,i:number)=>d&&d.target===['gpt','muse'][i]&&num(d.cleared)&&num(d.retainedTaken)&&num(d.remaining)&&num(d.newAfterCutoff))||
   !num(data.clearedTotal)||!num(data.retainedTakenTotal)||!num(data.remainingTotal)||!num(data.newAfterCutoffTotal)||
   (r.status===409)!==['busy','refused'].includes(data.status))
   return bad(502,'invalid_clear_response');
  return NextResponse.json(data,{status:r.status,headers:{'Cache-Control':'no-store'}});
 }catch{return bad(502,'backend_unavailable');}
}
