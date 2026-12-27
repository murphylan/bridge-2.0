'use client';
import {useEffect,useState} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
import {useFactoryStore, type Snapshot, type Counts, type Event} from '../../lib/store';
type Drawer='task'|'alerts'|'settings'|'communication'|'metric'|null;
const labels:Record<string,string>={fresh:'实时',stale:'过期',unavailable:'不可得',off:'关闭',Pending:'待办',InProgress:'进行中',Completed:'已完成',Cancelled:'已取消',Delivered:'已送达',Unknown:'未知',Parked:'已隔离'};
const state=(s?:string)=>s?labels[s]??s:'未知';
const fmt=(v:number)=>v.toFixed(1)+'%';
function Num({value,format}:{value?:number|null;format?:(v:number)=>string}){
 const stale=useFactoryStore(s=>s.stale),reset=useFactoryStore(s=>s.epochReset);
 return <AnimatedNumber value={value} format={format} animate={!stale} reset={reset}/>;
}
function Metric({label,value,format}:{label:string;value?:number|null;format?:(v:number)=>string}){return <div className="metric" role="button" tabIndex={0} onKeyDown={e=>{if(e.key==="Enter")window.dispatchEvent(new CustomEvent("bridge-metric",{detail:label}))}} onClick={()=>window.dispatchEvent(new CustomEvent("bridge-metric",{detail:label}))}><span>{label}</span><Num value={value} format={format}/></div>}
function useRefresh(project:string,task:string,offset:number,select:(p:string)=>void,clearTask:()=>void){
 useEffect(()=>{
  let stopped=false,busy=false,baseline=true,fail=0,timer:ReturnType<typeof setTimeout>|undefined,controller:AbortController|undefined;
  const store=useFactoryStore.getState;
  function schedule(ms:number){clearTimeout(timer);if(!stopped&&!document.hidden)timer=setTimeout(load,ms);}
  async function load(){
   if(stopped||busy||document.hidden)return;busy=true;
   const c=new AbortController();controller=c;
   const deadline=setTimeout(()=>c.abort(),8000);
   try{
    const q=new URLSearchParams();
    if(project){q.set('projectId',project);q.set('offset',String(offset));if(task)q.set('taskId',task);}
    const old=store().snapshot;
    if(!baseline&&old){q.set('afterEpoch',old.epoch);q.set('afterSeq',String(old.eventCursor));}
    const r=await fetch('/api/factory/snapshot?'+q,{cache:'no-store',signal:c.signal});
    if(stopped||document.hidden)return;
    if(r.status===404&&task){clearTask();return;}
    if(r.status===404&&project){store().clearProject();select('');return;}
    if(!r.ok)throw Error(String(r.status));
    const j:Snapshot=await r.json();
    if(stopped||c.signal.aborted||document.hidden)return;
    if(!j||typeof j.epoch!=='string'||!Number.isSafeInteger(j.eventCursor)||!Array.isArray(j.projects)||!Array.isArray(j.events)||j.selectedProjectId!==(project||null))throw Error('invalid snapshot');
    if(old&&old.epoch===j.epoch&&old.generatedAtMs>j.generatedAtMs)throw Error('old snapshot');
    store().apply(j,baseline);baseline=false;fail=0;
    if(!project&&j.projects.length){let saved='';try{saved=localStorage.getItem('bridge.factory.project')??'';}catch{}select(j.projects.find(p=>p.id===saved)?.id??j.projects[0].id);}
   }catch{if(!stopped&&!document.hidden){store().markStale();fail++;}}
   finally{clearTimeout(deadline);busy=false;schedule(Math.min(30000,5000*2**fail));}
  }
  const visibility=()=>{clearTimeout(timer);baseline=true;store().clearPulses();if(document.hidden){store().markStale();controller?.abort();}else if(!busy)void load();};
  document.addEventListener('visibilitychange',visibility);void load();
  return()=>{stopped=true;clearTimeout(timer);controller?.abort();document.removeEventListener('visibilitychange',visibility);};
 },[project,task,offset,select,clearTask]);
}
function Tasks({onTask,offset,setOffset}:{onTask:(id:string)=>void;offset:number;setOffset:(x:number)=>void}){
 const tasks=useFactoryStore(s=>s.snapshot?.tasks),recommended=useFactoryStore(s=>s.snapshot?.recommendedTaskId);
 const items=tasks?.items??[],ordered=[...items].sort((a,b)=>['Pending','Cancelled','InProgress','Completed'].indexOf(a.status)-['Pending','Cancelled','InProgress','Completed'].indexOf(b.status));
 return <section className="card"><h2>任务全貌 <Num value={tasks?.total}/></h2><div className="blocks" style={{gridTemplateColumns:'repeat('+Math.max(4,Math.ceil(Math.sqrt(items.length*1.65)))+', minmax(0,1fr))'}}>
 {ordered.map(t=><button key={t.id} data-task-id={t.id} className={'block '+(recommended===t.id?'Recommended':t.status)} title={t.id+' '+t.title+' '+state(t.status)} aria-label={t.id+' '+t.title+' '+state(t.status)} onClick={()=>onTask(t.id)}>{t.id.split('-').at(-1)}</button>)}
 </div>{!items.length&&<p className="muted">{tasks?'暂无任务':'等待项目数据'}</p>}<p className="muted">逐任务 DoR 橙边：当前任务列表无逐任务检查投影，不可得，不凭聚合推断。</p><div className="legend">绿 完成 · 蓝 进行 · 紫 推荐 · 灰 待办</div>
 {tasks&&tasks.total>tasks.limit&&<div className="toolbar"><button disabled={offset===0} onClick={()=>setOffset(Math.max(0,offset-tasks.limit))}>上一页</button><span>{tasks.offset+1}–{tasks.offset+items.length} / {tasks.total}</span><button disabled={offset+tasks.limit>=tasks.total} onClick={()=>setOffset(offset+tasks.limit)}>下一页</button></div>}</section>
}
function Research(){
 const m=useFactoryStore(s=>s.snapshot?.taskMetrics);
 return <section className="card"><h2>研发指标</h2><div className="metrics"><Metric label="完成" value={m?.completed}/><Metric label="进行中" value={m?.inProgress}/><Metric label="待办" value={m?.pending}/><Metric label="完成率" value={m?.completionRate==null?null:m.completionRate*100} format={fmt}/><Metric label="今日完成 UTC" value={m?.completedTodayUtc}/><Metric label="取消" value={m?.cancelled}/><Metric label="DoR 通过" value={m?.dor?.pass}/><Metric label="DoD 通过" value={m?.dod?.pass}/><Metric label="DoR 就绪" value={m?.dorReadyTasks}/><Metric label="DoR 未就绪" value={m?.dorNotReadyTasks}/><Metric label="DoR 未定义" value={m?.dorUnspecifiedTasks}/></div></section>
}
const toX=(t?:string)=>t==='gpt'?100:520;
function pulse(e:Event){
 const x=toX(e.target),y=100;
 if(e.kind==='heartbeat')return {d:'M 310 112 L 310 176',color:'#ffd36a'};
 if(e.kind==='published')return {d:'M '+toX(e.source)+' '+y+' L 310 '+y,color:'#53b5ff'};
 if(e.kind==='attempt'||e.kind==='nudge_attempt')return {d:'M 310 '+y+' L '+x+' '+y,color:e.kind==='nudge_attempt'?'#ffa65b':'#76ddff'};
 if(e.kind==='ack')return {d:'M '+x+' 122 L 310 122',color:'#c9a7ff'}; if(['delivered','unknown','parked','failed','nudge_delivered'].includes(e.kind))return {d:'M '+x+' 100 L 310 100',color:['unknown','parked','failed'].includes(e.kind)?'#ff6c79':e.kind==='nudge_delivered'?'#ffa65b':'#52f2ae'};
 return null;
}
function Scene({open}:{open:()=>void}){
 const events=useFactoryStore(s=>s.pulses),epoch=useFactoryStore(s=>s.snapshot?.epoch),hb=useFactoryStore(s=>s.snapshot?.heartbeat),agent=useFactoryStore(s=>s.snapshot?.agents);
 useEffect(()=>{if(!events.length)return;const t=setTimeout(()=>useFactoryStore.getState().clearPulses(),500);return()=>clearTimeout(t);},[events]);
 return <section className="card scene"><h2>中央协作 <button className="quiet" onClick={open}>通信详情</button></h2><svg onClick={()=>window.dispatchEvent(new CustomEvent("bridge-metric",{detail:"GPT-Muse"}))} viewBox="0 0 620 220" role="button" aria-label="GPT、Channel、Muse 实际通信线路">
 <defs><radialGradient id="core"><stop stopColor="#245ca0"/><stop offset="1" stopColor="#071e3c"/></radialGradient></defs>
 <path d="M100 100 H520 M310 112 V176" stroke="#264a70" strokeWidth="3" fill="none"/>
 <circle cx="100" cy="100" r="58" fill="none" stroke="#4baaff33" strokeWidth="10"/><circle cx="520" cy="100" r="58" fill="none" stroke="#46dcb033" strokeWidth="10"/><g fill="url(#core)" stroke="#4baaff" strokeWidth="2"><circle cx="100" cy="100" r="52"/><circle cx="310" cy="100" r="43"/></g><circle cx="520" cy="100" r="52" fill="url(#core)" stroke="#46dcb0" strokeWidth="2"/><g fill="#bfe3ff"><circle cx="86" cy="88" r="5"/><circle cx="114" cy="88" r="5"/></g><path d="M86 112 Q100 122 114 112" stroke="#bfe3ff" fill="none" strokeWidth="3" strokeLinecap="round"/><g fill="#c8ffe9"><circle cx="506" cy="88" r="5"/><circle cx="534" cy="88" r="5"/></g><path d="M506 112 Q520 122 534 112" stroke="#c8ffe9" fill="none" strokeWidth="3" strokeLinecap="round"/><circle cx="310" cy="100" r="30" fill="none" stroke="#53b5ff" strokeDasharray="6 8"/>
 <g fill="#e8f6ff" textAnchor="middle" fontWeight="700" fontSize="19"><text x="100" y="142" fontSize="15">GPT</text><text x="310" y="106" fontSize="15">Channel</text><text x="520" y="142" fontSize="15">Muse</text><text x="310" y="199" fill="#ffd36a" fontSize="13">Heartbeat</text></g>
 {events.map(e=>{const p=pulse(e);return p&&<path key={epoch+':'+e.kind+':'+e.seq+':'+e.target} className="electric" d={p.d} stroke={p.color} strokeWidth="5" fill="none" strokeLinecap="round" pathLength="100"/>})}
 </svg><div className="toolbar"><span>Agent 观测：{state(agent?.state)}</span><span>心跳：{state(hb?.state)} <Num value={hb?.value?.sequence}/></span></div></section>
}
function Current({onOpen}:{onOpen:(id:string)=>void}){
 const d=useFactoryStore(s=>s.snapshot?.currentTask),rec=useFactoryStore(s=>s.snapshot?.recommendedTaskId);
 return <section className="card"><h2>当前任务</h2>{d?.id?<><button className="tasklink" onClick={()=>onOpen(d.id)}>{d.id} · {d.title}</button><p>{state(d.status)} · {d.assignee??'未指派'}</p><p>{d.blocker??'无已记录阻塞'}</p><p className="muted">登记至{d.completedAt?'完成':'当前'}：{(()=>{const a=Date.parse(d.createdAt),b=d.completedAt?Date.parse(d.completedAt):Date.now();return Number.isFinite(a)&&Number.isFinite(b)&&b>=a?Math.round((b-a)/60000)+' 分钟':'—'})()} · {(()=>{const f=(k:string)=>{const a=(d.checks??[]).filter(c=>c.kind===k);return a.length?a.filter(c=>c.result==='Pass').length+'/'+a.length:'未指定'};return 'DoR '+f('DoR')+' · DoD '+f('DoD')})()}</p><div className="checks">{(d.checks??[]).map(c=><div key={c.id}>{c.kind} · {c.result} · {c.text}</div>)}</div></>:<p className="muted">无当前进行中任务</p>}<p className="muted">推荐：{rec??'无'}</p></section>
}
function sum(c:Record<string,Counts>|undefined,key:keyof Counts){const a=c?.gpt?.[key],b=c?.muse?.[key];return typeof a==='number'&&typeof b==='number'?a+b:null;}
function Communication({open}:{open:()=>void}){
 const comm=useFactoryStore(s=>s.snapshot?.communication),channel=useFactoryStore(s=>s.snapshot?.channel);
 const c=comm?.value?.counts, q=channel?.value;
 return <section className="card"><h2>通信指标 <button className="quiet" onClick={open}>近10条</button></h2><span className="muted">全局 · 本运行实例 · {state(comm?.state)}</span><div className="metrics"><Metric label="发布确认" value={sum(c,'published')}/><Metric label="已确认送达" value={sum(c,'delivered')}/><Metric label="Broker ACK" value={sum(c,'ack')}/><Metric label="待消费" value={sum(q??undefined,'pending')}/><Metric label="待 ACK" value={sum(q??undefined,'ackPending')}/><Metric label="明确失败尝试" value={sum(c,'failed')}/><Metric label="Unknown" value={sum(c,'unknown')}/><Metric label="Parked" value={sum(c,'parked')}/><Metric label="催办送达" value={comm?.value?.nudgeDelivered}/></div><p className="muted">Muse→GPT 送达 {c?.gpt?.delivered??'—'} · Unknown {c?.gpt?.unknown??'—'}；GPT→Muse 送达 {c?.muse?.delivered??'—'} · Unknown {c?.muse?.unknown??'—'}</p></section>
}
function Runtime(){
 const sys=useFactoryStore(s=>s.snapshot?.system),p=useFactoryStore(s=>s.snapshot?.patrol),c=useFactoryStore(s=>s.snapshot?.channel),k=useFactoryStore(s=>s.snapshot?.knowledge),shell=useFactoryStore(s=>s.snapshot?.shell),skill=useFactoryStore(s=>s.snapshot?.skill);
 return <section className="card"><h2>运行与系统</h2><div className="metrics two"><Metric label="本机 CPU" value={sys?.value?.cpuPct} format={fmt}/><Metric label="本机内存" value={sys?.value?.memPct} format={fmt}/><Metric label="GPT 巡检" value={p?.value?.gpt?.patrolRounds}/><Metric label="Muse 巡检" value={p?.value?.muse?.patrolRounds}/><Metric label="巡检成功" value={sum(p?.value??undefined,'patrolOk')}/><Metric label="巡检失败" value={sum(p?.value??undefined,'patrolFail')}/></div><p className="muted">系统 {state(sys?.state)} · 巡检 {state(p?.state)} · Channel {state(c?.state)}</p><p>Shell {state(shell?.state)} · Skill {state(skill?.state)}</p><p>知识：{k?.value?k.value.exists?'已存在':'未找到':state(k?.state)}</p></section>
}
function MetricDetail({sel}:{sel?:string}){const snap=useFactoryStore(s=>s.snapshot);if(!snap)return <p>快照未取得</p>;const rows:[string,any][]=[['Heartbeat',snap.heartbeat],['Agent',snap.agents],['巡检',snap.patrol],['Channel',snap.channel],['通信',snap.communication],['系统',snap.system]];return <><p>所选：{sel||"—"}</p>{rows.map(([n,v])=><article key={n}><strong>{n}</strong><p>状态 {state(v?.state)} · 来源 {v?.source??'—'} · 采样 {v?.sampledAtMs?new Date(v.sampledAtMs).toLocaleString():'—'}</p></article>)}<h3>本批增量事件</h3>{snap.events.length?snap.events.map(e=><p key={e.seq}>{e.seq} {e.kind} {e.source}→{e.target??'—'}</p>):<p>本批无增量事件</p>}</>}
function Detail({type,task,project,close,sel}:{type:Drawer;task:string;project:string;close:()=>void;sel?:string}){
 const snap=useFactoryStore(s=>s.snapshot),alerts=useFactoryStore(s=>s.snapshot?.alerts),recent=useFactoryStore(s=>s.snapshot?.recentCommunications),d=useFactoryStore(s=>s.snapshot?.currentTask),projects=useFactoryStore(s=>s.snapshot?.projects);
 if(!type)return null;const p=projects?.find(x=>x.id===project);
 return <aside className="drawer" role="dialog" aria-label="详细信息"><div className="toolbar"><h2>{{task:'任务详情',alerts:'告警',communication:'最近通信',settings:'设置',metric:'指标详情'}[type]}</h2><button onClick={close}>关闭</button></div><p className="muted">来源 telemetry · 生成 {snap?new Date(snap.generatedAtMs).toLocaleString():"—"} · 本批事件 {snap?.events.length??"—"}</p> {type==='alerts'?(!alerts?<p>告警数据未取得</p>:alerts.length?alerts.map((a,i)=><p key={i}>{a}</p>):<p>当前无已记录告警</p>):type==='communication'?(!recent?<p>通信数据未取得</p>:recent.length?recent.map(r=><article key={r.id}><strong>{r.kind==='nudge'?'PM→'+r.target:(r.target==='gpt'?'Muse→GPT':'GPT→Muse')} · {state(r.state)}</strong><p>{r.preview}</p><small>{new Date(r.atMs).toLocaleString()} · {r.reasonCode??r.kind}</small></article>):<p>本运行实例暂无记录</p>):type==='metric'?<MetricDetail sel={sel}/>:type==='settings'?<><p>{p?.name??'未选择项目'}</p><p>{p?.repository}</p><p className="muted">PM 实际/已保存模式：当前快照无权威字段，不可得（来源缺口）；本页只读，配置写入与清队列待后续专项。</p>{['GPT','Muse'].map(role=><button key={role} onClick={()=>navigator.clipboard.writeText('INIT\n角色：'+role+'\n项目：'+(p?.name??'未知')+'（'+project+'）\n仓库：'+(p?.repository??'不可得，请向负责人确认')+'\n分支/root：快照无权威字段，请以仓库实际 checkout 为准，勿猜测。\n请获取正式 Skill：skills/bridge/SKILL.md，读取 bridge/KNOWLEDGE.md，执行 INIT 并回读当前任务、HEAD 与下一步验证。').then(()=>alert('已复制 '+role+' INIT 提示词')).catch(()=>alert('复制失败，请手动复制'))}>复制 {role} 初始化提示词</button>)}</>:d?.id===task?<><h3>{d.id} · {d.title}</h3><p>{d.description}</p><p>{state(d.status)} · {d.assignee??'未指派'} · revision {d.revision}</p><p>分支 {d.branch??'—'} · PR {d.prNumber??'—'}</p>{(d.checks??[]).map(c=><article key={c.id}>{c.kind} · {c.result}<p>{c.text}</p><small>{c.evidence}</small></article>)}</>:<p>等待任务数据</p>}</aside>
}
import {useCallback} from 'react';
export default function Factory(){
 const [project,setProject]=useState(''),[task,setTask]=useState(''),[offset,setOffset]=useState(0),[drawer,setDrawer]=useState<Drawer>(null),[sel,setSel]=useState("");
 const projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale),alertCount=useFactoryStore(s=>s.snapshot?.alerts.length);
 const select=useCallback((id:string)=>{useFactoryStore.getState().clearProject();setProject(id);setTask('');setOffset(0);if(id)try{localStorage.setItem('bridge.factory.project',id)}catch{}},[]);
 const clearTask=useCallback(()=>setTask(''),[]);
 useRefresh(project,task,offset,select,clearTask);useEffect(()=>{const f=(e:any)=>{setSel(e.detail);setDrawer("metric")};window.addEventListener("bridge-metric",f);return()=>window.removeEventListener("bridge-metric",f)},[]);
 const onTask=(id:string)=>{setTask(id);setDrawer('task');};
 const close=()=>{setDrawer(null);setTask('');};
 return <main className="factory"><style>{`
 .factory{min-height:100vh;background:radial-gradient(ellipse at 50% 0%,#15385c,#071522 65%);color:#e5eff9;font:14px system-ui;padding:20px;box-sizing:border-box}
 .factory *{box-sizing:border-box}.factory button,.factory select{font:inherit;color:inherit;background:#132c45;border:1px solid #385778;border-radius:6px;padding:7px 10px;cursor:pointer}.factory button:disabled{opacity:.45;cursor:default}
 .header,.toolbar{display:flex;align-items:center;gap:12px;flex-wrap:wrap}.header{margin-bottom:18px}.header h1{font-size:23px;margin:0 auto 0 0;letter-spacing:.03em}
 .grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:14px}.card{min-width:0;background:linear-gradient(140deg,#102840,#0a1c30);border:1px solid #254762;border-radius:12px;padding:17px;min-height:220px}.card h2,.drawer h2{font-size:16px;margin:0 0 14px;display:flex;align-items:center;justify-content:space-between;gap:8px}.card h2 .num{font-size:19px}.muted,.legend,small{color:#a3b7ca;font-size:12px}.metrics{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px}.metrics.two{grid-template-columns:repeat(2,minmax(0,1fr))}.metric{display:flex;flex-direction:column;gap:3px;min-width:0}.metric>span:first-child{font-size:12px;color:#a3b7ca}.num{display:inline-block;font-variant-numeric:tabular-nums;font-size:26px;font-weight:700;line-height:1.2}.num>span{display:inline-block}.toolbar .num{font-size:15px}.blocks{display:grid;align-content:end;gap:5px;min-height:135px;max-height:230px;overflow:auto}.factory .block{font-size:10px;font-weight:700;color:#092237;aspect-ratio:1;min-width:0;max-height:42px;padding:0;border:0;border-radius:4px}.block.Completed{background:#59dba0}.block.InProgress{background:#55a6f9}.block.Pending{background:#a3b1bf}.block.Cancelled{background:#607285}.block.Recommended{background:#bcabff}.legend{margin-top:12px}.scene svg{width:100%;display:block}.quiet{font-size:12px!important}.checks{max-height:120px;overflow:auto;font-size:12px;color:#a3b7ca}.tasklink{text-align:left}.drawer{position:fixed;inset:0 0 0 auto;width:min(440px,95vw);padding:22px;background:#0d2238;border-left:1px solid #375675;box-shadow:-10px 0 40px #0008;z-index:5;overflow:auto}.drawer article{border-top:1px solid #29465e;padding:12px 0;overflow-wrap:anywhere}.drawer .toolbar{justify-content:space-between}.drawer .toolbar h2{margin:0}.drawer p{overflow-wrap:anywhere}.electric{stroke-dasharray:22 78;animation:flow .45s linear both;filter:drop-shadow(0 0 5px currentColor)}@keyframes flow{from{stroke-dashoffset:100;opacity:0}20%{opacity:1}to{stroke-dashoffset:0;opacity:0}}@keyframes bu{0%{transform:scaleY(.92)}40%{transform:translateY(-8px)}70%{transform:translateY(2px)}100%{transform:none}}@keyframes bd{0%{transform:none}40%{transform:translateY(5px)}100%{transform:none}}.bounce-up{animation:bu .42s ease}.bounce-down{animation:bd .42s ease}@media(max-width:980px){.grid{grid-template-columns:repeat(2,minmax(0,1fr))}}@media(max-width:650px){.grid{grid-template-columns:1fr}.factory{padding:12px}}.card{box-shadow:0 10px 30px #0006,inset 0 1px 0 #ffffff14}.card:hover{border-color:#35648f}.block{transition:transform .15s}.block:hover{transform:translateY(-2px) scale(1.06)}.scene{background:radial-gradient(ellipse at 50% 45%,#173f68,#0a1c30 72%)}.drawer button{margin:4px 6px 4px 0}@media(prefers-reduced-motion:reduce){.bounce-up,.bounce-down{animation:none}.electric{display:none}}
 `}</style><header className="header"><h1>Bridge 数字工厂</h1><select aria-label="项目" value={project} onChange={e=>select(e.target.value)}><option value="">选择项目</option>{projects?.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select><span className="muted">{stale?'数据过期':projects?'快照已连接':'加载中'}</span><button onClick={()=>setDrawer('alerts')}>告警 {alertCount??'—'}</button><button onClick={()=>setDrawer('metric')}>指标详情</button><button onClick={()=>setDrawer('settings')}>设置</button></header><div className="grid"><Tasks onTask={onTask} offset={offset} setOffset={setOffset}/><Scene open={()=>setDrawer('communication')}/><Research/><Current onOpen={onTask}/><Communication open={()=>setDrawer('communication')}/><Runtime/></div><Detail sel={sel} type={drawer} project={project} task={task} close={close}/></main>
}
