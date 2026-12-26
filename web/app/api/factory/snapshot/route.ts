
import {NextRequest,NextResponse} from 'next/server';
export const dynamic='force-dynamic';
export async function GET(req:NextRequest){
 const host=req.headers.get('host')||'';
 if(!/^(127\.0\.0\.1|localhost)(:\d+)?$/.test(host))return NextResponse.json({error:'forbidden'},{status:403});
 const token=process.env.BRIDGE_API_TOKEN;
 if(!token)return NextResponse.json({error:'token_unavailable'},{status:503});
 const port=process.env.BRIDGE_API_PORT||'18765';
 const q=new URLSearchParams();
 for(const k of ['projectId','taskId','afterEpoch','afterSeq','offset']){const v=req.nextUrl.searchParams.get(k);if(v)q.set(k,v);}
 try{
  const r=await fetch('http://127.0.0.1:'+port+'/api/v1/factory/snapshot?'+q,{headers:{Authorization:'Bearer '+token},cache:'no-store',signal:AbortSignal.timeout(8000)});
  const body=await r.text();
  return new NextResponse(body,{status:r.status,headers:{'Content-Type':'application/json','Cache-Control':'no-store'}});
 }catch{return NextResponse.json({error:'backend_unavailable'},{status:502});}
}