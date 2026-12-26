import {NextRequest,NextResponse} from 'next/server';
export const dynamic='force-dynamic';
const bad=(status:number,error:string)=>NextResponse.json({error},{status,headers:{'Cache-Control':'no-store'}});
export async function GET(req:NextRequest){
 const host=req.headers.get('host')||'';
 if(!/^(127\.0\.0\.1|localhost)(:\d{1,5})?$/.test(host))return bad(403,'forbidden');
 const origin=req.headers.get('origin');
 const fetchSite=req.headers.get('sec-fetch-site');
 if((origin&&origin!=='http://'+host)||(fetchSite&&fetchSite!=='same-origin'&&fetchSite!=='none'))return bad(403,'cross_origin');
 const token=process.env.BRIDGE_API_TOKEN;
 if(!token)return bad(503,'token_unavailable');
 const port=process.env.BRIDGE_API_PORT||'18765';
 if(!/^\d{1,5}$/.test(port)||Number(port)<1||Number(port)>65535)return bad(503,'backend_config');
 const q=new URLSearchParams();
 for(const [key,value] of req.nextUrl.searchParams){
  if(!['projectId','taskId','afterEpoch','afterSeq','offset'].includes(key)||q.has(key))return bad(400,'invalid_query');
  if(['projectId','taskId'].includes(key)&&!(/^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/.test(value)))return bad(400,'invalid_id');
  if(['afterSeq','offset'].includes(key)&&(!/^\d+$/.test(value)||!Number.isSafeInteger(Number(value))))return bad(400,'invalid_cursor');
  if(key==='afterEpoch'&&!/^[A-Za-z0-9-]{1,128}$/.test(value))return bad(400,'invalid_epoch');
  q.set(key,value);
 }
 try{
  const r=await fetch('http://127.0.0.1:'+port+'/api/v1/factory/snapshot?'+q,{headers:{Authorization:'Bearer '+token},cache:'no-store',signal:AbortSignal.any([req.signal,AbortSignal.timeout(8000)])});
  if(r.status>=500)return bad(r.status,'backend_unavailable');
  return new NextResponse(await r.text(),{status:r.status,headers:{'Content-Type':r.headers.get('content-type')||'application/json','Cache-Control':'no-store'}});
 }catch{return bad(502,'backend_unavailable');}
}
