'use client';
import {useEffect,useRef,useState} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
type Any=any;
export default function Factory(){
 const [snap,setSnap]=useState<Any>(null);
 const [project,setProject]=useState<string>('');
 const [stale,setStale]=useState(false);
 const cursor=useRef<{epoch?:string,seq?:number}>({});
 const [drawer,setDrawer]=useState<Any>(null);
 useEffect(()=>{
  let stop=false,timer:any,inflight=false,fails=0;
  async function load(){
   if(inflight)return;inflight=true;
   try{
    const q=new URLSearchParams();
    if(project)q.set('projectId',project);
    if(cursor.current.epoch){q.set('afterEpoch',cursor.current.epoch);q.set('afterSeq',String(cursor.current.seq??0));}
    const r=await fetch('/api/factory/snapshot?'+q,{cache:'no-store'});
    if(!r.ok)throw new Error(String(r.status));
    const j=await r.json();
    if(stop)return;
    cursor.current={epoch:j.epoch,seq:j.eventCursor};
    setSnap(j);setStale(false);fails=0;
    if(!project&&j.projects?.length)setProject(j.projects[0].id);
   }catch{if(!stop){setStale(true);fails++;}}
   finally{inflight=false;if(!stop)timer=setTimeout(load,Math.min(30000,5000*Math.pow(2,fails)));}
  }
  load();
  return ()=>{stop=true;clearTimeout(timer);};
 },[project]);
 const m=snap?.taskMetrics,tasks=snap?.tasks?.items??[],sys=snap?.system?.value,hb=snap?.heartbeat?.value;
 const counts=snap?.communication?.value?.counts??{};
 const color=(s:string)=>s==='Completed'?'#2ecc71':s==='InProgress'?'#3498db':s==='Cancelled'?'#7f8c8d':'#95a5a6';
 return <main className="factory">
  <style>{`
   .factory{min-height:100vh;background:radial-gradient(circle at 50% 30%,#123a6d,#04101f 70%);color:#eaf4ff;font-family:system-ui;padding:16px;box-sizing:border-box}
   .grid{display:grid;grid-template-columns:repeat(3,1fr);gap:14px}
   @media(max-width:980px){.grid{grid-template-columns:1fr}}
   .card{background:rgba(10,35,70,.75);border:1px solid #1f5fa8;border-radius:14px;padding:16px;min-height:150px}
   .num{display:inline-block;font-variant-numeric:tabular-nums;font-size:34px;font-weight:700}
   @keyframes bu{0%{transform:translateY(0) scaleY(.92)}40%{transform:translateY(-8px)}70%{transform:translateY(2px)}100%{transform:none}}
   @keyframes bd{0%{transform:translateY(0)}40%{transform:translateY(5px)}100%{transform:none}}
   .bounce-up{animation:bu .42s ease}.bounce-down{animation:bd .42s ease}
   @media(prefers-reduced-motion:reduce){.bounce-up,.bounce-down{animation:none}}
   .blocks{display:flex;flex-wrap:wrap;gap:6px}.block{width:34px;height:34px;border-radius:7px;border:0;cursor:pointer}
   .scene{display:flex;align-items:center;justify-content:space-around;font-size:20px}
   .agent{width:110px;height:110px;border-radius:50%;display:grid;place-items:center;border:3px solid}
   .drawer{position:fixed;right:0;top:0;height:100%;width:min(420px,90vw);background:#071a33;padding:20px;overflow:auto;box-shadow:-8px 0 30px #0008;z-index:5}
  `}</style>
  <header style={{display:'flex',gap:16,alignItems:'center'}}>
   <h1>Bridge 数字工厂</h1>
   <select value={project} onChange={e=>setProject(e.target.value)} aria-label="项目">
    {(snap?.projects??[]).map((p:Any)=><option key={p.id} value={p.id}>{p.name}</option>)}
   </select>
   <span>{stale?'数据过期':snap?'实时':'加载中'}</span>
   <span>告警 {(snap?.alerts??[]).length}</span>
  </header>
  <div className="grid">
   <section className="card"><h2>中央协作</h2><div className="scene">
    <div className="agent" style={{borderColor:'#3498db'}}>GPT</div>
    <div>{hb?.running?'● 心跳 '+hb.sequence:'心跳未知'}</div>
    <div className="agent" style={{borderColor:'#2ecc71'}}>Muse</div></div>
    <p>发布 GPT→ <AnimatedNumber value={counts.muse?.published}/> · Muse→ <AnimatedNumber value={counts.gpt?.published}/></p></section>
   <section className="card"><h2>任务方块</h2><div className="blocks">
    {tasks.map((t:Any)=><button key={t.id} className="block" title={t.id+' '+t.title+' '+t.status} aria-label={t.id+' '+t.status} style={{background:snap.recommendedTaskId===t.id?'#9b59b6':color(t.status)}} onClick={()=>setDrawer(t)}/>)}
    </div><p>共 <AnimatedNumber value={snap?.tasks?.total}/> 项</p></section>
   <section className="card"><h2>研发指标</h2>
    <p>完成 <AnimatedNumber value={m?.completed}/> / <AnimatedNumber value={m?.total}/></p>
    <p>完成率 <AnimatedNumber value={m?.completionRate==null?null:Math.round(m.completionRate*1000)/10} format={n=>n+'%'}/></p>
    <p>今日完成(UTC) <AnimatedNumber value={m?.completedTodayUtc}/> · DoR 通过 <AnimatedNumber value={m?.dor?.pass}/></p></section>
   <section className="card"><h2>通信</h2>
    <p>已确认送达 <AnimatedNumber value={(counts.gpt?.delivered??0)+(counts.muse?.delivered??0)}/></p>
    <p>Unknown <AnimatedNumber value={(counts.gpt?.unknown??0)+(counts.muse?.unknown??0)}/> · Parked <AnimatedNumber value={(counts.gpt?.parked??0)+(counts.muse?.parked??0)}/></p>
    <p>跟催尝试 <AnimatedNumber value={snap?.communication?.value?.nudgeAttempts}/> · 已确认 <AnimatedNumber value={snap?.communication?.value?.nudgeDelivered}/></p></section>
   <section className="card"><h2>当前任务</h2>
    {snap?.currentTask?<><p>{snap.currentTask.id} {snap.currentTask.title}</p><p>{snap.currentTask.status} · {snap.currentTask.assignee??'未指派'}</p></>:<p>无当前任务</p>}
    <p>推荐 {snap?.recommendedTaskId??'无'}</p></section>
   <section className="card"><h2>运行与系统</h2>
    <p>CPU <AnimatedNumber value={sys?.cpuPct==null?null:Math.round(sys.cpuPct*10)/10} format={n=>n+'%'}/> · 内存 <AnimatedNumber value={sys?.memPct==null?null:Math.round(sys.memPct*10)/10} format={n=>n+'%'}/></p>
    <p>巡检 GPT <AnimatedNumber value={counts.gpt?.patrolRounds}/> · Muse <AnimatedNumber value={counts.muse?.patrolRounds}/></p>
    <p>Shell/Skill 未接线（不可得）· 知识 {snap?.knowledge?.value?.exists?'已存在':'未找到'}</p></section>
  </div>
  <section className="card" style={{marginTop:14}}><h2>最近通信</h2>
   {(snap?.recentCommunications??[]).map((r:Any)=><p key={r.id}>{r.target} · {r.state} · {r.preview}</p>)}
   {!(snap?.recentCommunications?.length)&&<p>本运行实例暂无发送记录</p>}</section>
  {drawer&&<aside className="drawer"><button onClick={()=>setDrawer(null)}>关闭</button>
   <h2>{drawer.id}</h2><p>{drawer.title}</p><p>状态 {drawer.status}</p><p>负责人 {drawer.assignee??'—'}</p><p>分支 {drawer.branch??'—'} · PR {drawer.prNumber??'—'}</p></aside>}
 </main>;
}
