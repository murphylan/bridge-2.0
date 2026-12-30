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
  try{
   body=await req.text();
   if(body.length>1024)return bad(413,'too_large');
   const b=JSON.parse(body);
   if(!b||typeof b!=='object'||Array.isArray(b)||Object.keys(b).length!==1||!['start','stop'].includes(b.action))return bad(400,'invalid_body');
  }catch{return bad(400,'invalid_body');}
 }
 try{
  const r=await fetch('http://127.0.0.1:'+port+'/api/v1/collaboration',{
   method:write?'POST':'GET',headers:{Authorization:'Bearer '+token,...(write?{'Content-Type':'application/json'}:{})},
   body,cache:'no-store',signal:AbortSignal.any([req.signal,AbortSignal.timeout(8000)])
  });
  if(!r.ok)return bad(r.status,'collaboration_backend_rejected');
  const data=await r.json();
  if(!data||!['running','stopped'].includes(data.desired)||!['running','stopping','stopped'].includes(data.effective))return bad(502,'invalid_collaboration_response');
  return NextResponse.json({desired:data.desired,effective:data.effective},{headers:{'Cache-Control':'no-store'}});
 }catch{return bad(502,'backend_unavailable');}
}
export const GET=(req:NextRequest)=>proxy(req,false);
export const POST=(req:NextRequest)=>proxy(req,true);
