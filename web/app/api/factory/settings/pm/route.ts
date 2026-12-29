import {NextRequest,NextResponse} from 'next/server';
export const dynamic='force-dynamic';
const bad=(status:number,error:string)=>NextResponse.json({error},{status,headers:{'Cache-Control':'no-store'}});

async function proxy(req:NextRequest,write:boolean){
 const host=req.headers.get('host')||'';
 const origin=req.headers.get('origin');
 const site=req.headers.get('sec-fetch-site');
 if(!/^(127\.0\.0\.1|localhost)(:\d{1,5})?$/.test(host))return bad(403,'forbidden');
 if((write&&origin!=='http://'+host)||(origin&&origin!=='http://'+host)||(site&&site!=='same-origin'&&(write||site!=='none')))return bad(403,'cross_origin');
 if(req.nextUrl.search)return bad(400,'invalid_query');
 const token=process.env.BRIDGE_API_TOKEN;
 if(!token)return bad(503,'token_unavailable');
 const port=process.env.BRIDGE_API_PORT||'18765';
 if(!/^\d{1,5}$/.test(port)||Number(port)<1||Number(port)>65535)return bad(503,'backend_config');
 let body:string|undefined;
 if(write){
  if(!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(req.headers.get('content-type')||''))return bad(415,'json_required');
  const reader=req.body?.getReader();
  if(!reader)return bad(400,'invalid_body');
  try{
   const decoder=new TextDecoder('utf-8',{fatal:true});
   let size=0;body='';
   for(;;){
    const {done,value}=await reader.read();
    if(done)break;
    size+=value.byteLength;
    if(size>1024){await reader.cancel();return bad(413,'too_large');}
    body+=decoder.decode(value,{stream:true});
   }
   body+=decoder.decode();
   const b=JSON.parse(body);
   if(!b||typeof b!=='object'||Array.isArray(b)||Object.keys(b).length!==1||typeof b.nudgeEnabled!=='boolean')return bad(400,'invalid_body');
  }catch{return bad(400,'invalid_body');}
  finally{reader.releaseLock();}
 }
 try{
  // Forward exact JSON; the Rust strict decoder also rejects duplicate fields.
  const r=await fetch('http://127.0.0.1:'+port+'/api/v1/settings/pm',{
   method:write?'PATCH':'GET',headers:{Authorization:'Bearer '+token,...(write?{'Content-Type':'application/json'}:{})},
   body,cache:'no-store',signal:AbortSignal.any([req.signal,AbortSignal.timeout(8000)])
  });
  if(!r.ok)return bad(r.status,'pm_backend_rejected');
  const data=await r.json();
  if(!data||typeof data.available!=='boolean'||!['off','observed','unknown'].includes(data.runtimeState)||
   ![true,false,null].includes(data.savedNudgeEnabled)||![true,false,null].includes(data.effectiveNudgeEnabled)||
   ![true,false,null].includes(data.restartRequired)||data.available!==(data.savedNudgeEnabled!==null)||
   (write&&(!data.available||data.savedNudgeEnabled!==JSON.parse(body!).nudgeEnabled)))return bad(502,'invalid_pm_response');
  return NextResponse.json({available:data.available,savedNudgeEnabled:data.savedNudgeEnabled,
   effectiveNudgeEnabled:data.effectiveNudgeEnabled,runtimeState:data.runtimeState,restartRequired:data.restartRequired},
   {headers:{'Cache-Control':'no-store'}});
 }catch{return bad(502,'backend_unavailable');}
}

export const GET=(req:NextRequest)=>proxy(req,false);
export const PATCH=(req:NextRequest)=>proxy(req,true);
