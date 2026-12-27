'use client';
import {createContext,useCallback,useContext,useEffect,useRef,useState,type KeyboardEvent} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
import {useFactoryStore, type Snapshot, type Counts, type Event} from '../../lib/store';
type Drawer='task'|'alerts'|'settings'|'communication'|'metric'|null;
const labels:Record<string,string>={fresh:'实时',stale:'过期',unavailable:'不可得',off:'关闭',Pending:'待办',InProgress:'进行中',Completed:'已完成',Cancelled:'已取消',Delivered:'已送达',Unknown:'未知',Parked:'已隔离'};
const state=(s?:string)=>s?labels[s]??s:'未知';
const fmt=(v:number)=>v.toFixed(1)+'%';
function Num({value,format,animate=true}:{value?:number|null;format?:(v:number)=>string;animate?:boolean}){
 const stale=useFactoryStore(s=>s.stale),reset=useFactoryStore(s=>s.epochReset);
 return <AnimatedNumber value={value} format={format} animate={animate&&!stale} reset={reset}/>;
}
type MetricSource='taskMetrics'|'communication'|'channel'|'system'|'patrol';
type MetricDefinition={label:string;source:MetricSource;read:(s:Snapshot)=>number|null|undefined;meaning:string;format?:(v:number)=>string};
const metricDefs={
 completed:{label:'完成',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completed,meaning:'当前已完成任务数'},
 inProgress:{label:'进行中',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.inProgress,meaning:'当前进行中的任务数'},
 pendingTasks:{label:'待办',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.pending,meaning:'当前待办任务数'},
 completionRate:{label:'完成率',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completionRate==null?null:s.taskMetrics.completionRate*100,meaning:'已完成 / 非取消任务',format:fmt},
 completedToday:{label:'今日完成 UTC',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completedTodayUtc,meaning:'UTC 当天完成的任务数'},
 cancelled:{label:'取消',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.cancelled,meaning:'已取消任务数'},
 dorOk:{label:'DoR 通过',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dor?.pass,meaning:'通过的 DoR 检查项数'},
 dodOk:{label:'DoD 通过',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dod?.pass,meaning:'通过的 DoD 检查项数'},
 dorReady:{label:'DoR 就绪',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorReadyTasks,meaning:'已定义且全部通过 DoR 的任务数'},
 dorNotReady:{label:'DoR 未就绪',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorNotReadyTasks,meaning:'已定义但未全部通过 DoR 的任务数'},
 dorUnspecified:{label:'DoR 未定义',source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorUnspecifiedTasks,meaning:'未定义 DoR 的任务数'},
 published:{label:'发布确认',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'published'),meaning:'双向 JetStream 发布确认数'},
 delivered:{label:'已确认送达',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'delivered'),meaning:'双向实际确认送达数，不含催办'},
 ack:{label:'Broker ACK',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'ack'),meaning:'双向 broker 消费确认数，不等于会话送达'},
 pending:{label:'待消费',source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'pending'),meaning:'两个目标的 broker 待消费数量'},
 ackPending:{label:'待 ACK',source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'ackPending'),meaning:'两个目标的 broker 未确认数量，不等于发送中'},
 failed:{label:'明确失败尝试',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'failed'),meaning:'双向明确失败的实际发送尝试数'},
 unknown:{label:'Unknown',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'unknown'),meaning:'双向进入未知送达状态的观测次数'},
 parked:{label:'Parked',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'parked'),meaning:'双向已隔离处置次数，不等于送达'},
 nudgeDelivered:{label:'催办送达',source:'communication',read:(s:Snapshot)=>s.communication?.value?.nudgeDelivered,meaning:'已确认送达的催办次数，独立于正常通信'},
 cpu:{label:'本机 CPU',source:'system',read:(s:Snapshot)=>s.system?.value?.cpuPct,meaning:'本机全局 CPU 使用率',format:fmt},
 memory:{label:'本机内存',source:'system',read:(s:Snapshot)=>s.system?.value?.memPct,meaning:'本机全局内存使用率',format:fmt},
 gptPatrol:{label:'GPT 巡检',source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.gpt?.patrolRounds,meaning:'GPT 真实巡检完成轮数'},
 musePatrol:{label:'Muse 巡检',source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.muse?.patrolRounds,meaning:'Muse 真实巡检完成轮数'},
 patrolOk:{label:'巡检成功',source:'patrol',read:(s:Snapshot)=>sum(s.patrol?.value??undefined,'patrolOk'),meaning:'双向巡检成功次数'},
 patrolFail:{label:'巡检失败',source:'patrol',read:(s:Snapshot)=>sum(s.patrol?.value??undefined,'patrolFail'),meaning:'双向巡检失败次数'},
} satisfies Record<string,MetricDefinition>;
type MetricId=keyof typeof metricDefs;
type SceneId='gpt'|'muse'|'channel'|'heartbeat'|'gpt-line'|'muse-line';
type Selection={kind:'metric';id:MetricId}|{kind:'scene';id:SceneId}|{kind:'overview'};
const OpenDetail=createContext<(selection:Selection)=>void>(()=>{});
function metricValue(s:Snapshot|null,def:MetricDefinition):number|null{
 if(!s)return null;
 if(def.source!=='taskMetrics'&&(!s[def.source]||['off','unavailable'].includes(s[def.source].state)))return null;
 const v=def.read(s);return typeof v==='number'&&Number.isFinite(v)?v:null;
}
function Metric({id}:{id:MetricId}){
 const def:MetricDefinition=metricDefs[id],open=useContext(OpenDetail);
 const value=useFactoryStore(s=>metricValue(s.snapshot,def));
 const animate=useFactoryStore(s=>def.source==='taskMetrics'||s.snapshot?.[def.source]?.state==='fresh');
 return <button type="button" className="metric" onClick={()=>open({kind:'metric',id})} aria-label={def.label+'详情'}><span>{def.label}</span><Num value={value} format={def.format} animate={animate}/></button>;
}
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
 return <section className="card"><h2>研发指标</h2><div className="metrics"><Metric id="completed"/><Metric id="inProgress"/><Metric id="pendingTasks"/><Metric id="completionRate"/><Metric id="completedToday"/><Metric id="cancelled"/><Metric id="dorOk"/><Metric id="dodOk"/><Metric id="dorReady"/><Metric id="dorNotReady"/><Metric id="dorUnspecified"/></div></section>
}
const toX=(t?:string)=>t==='gpt'?100:520;
// Central SVG geometry verbatim from Bridge 1.0
// workbench/components/digital-factory/FactoryDashboard.tsx (bl-map)
// + workbench/lib/live-board.ts (gridPaths/ringRadii/stationLayers/
// baseLayers/diagramPhase/packetPos/roleDefs), adapted only to
// 2.0 real events and a single Muse session (no muse2 station).
const gridPaths:string[]=Array.from({length:24},(_,i)=>`M${i*50-800} 0l940 540 M${i*50+200} 0l-940 540`);
const ringRadii=[110,152,194,252,303] as const;
const stationLayers=[3,2,1,0] as const;
const baseLayers=[4,3,2,1,0] as const;
const roleDefs=[
 {id:'murphy',name:'Murphy',duty:'需求与业务决策',x:137,y:151,color:'#f7bd73'},
 {id:'gpt',name:'GPT',duty:'架构设计和技术裁决',x:583,y:151,color:'#70caff'},
 {id:'muse',name:'Muse',duty:'主会话 · 开发、验收与协调',x:137,y:418,color:'#4cf8ca'},
] as const;
function Scene({open}:{open:()=>void}){
 const inspect=useContext(OpenDetail);
 const activate=(id:SceneId)=>()=>inspect({kind:'scene',id});
 const keyboard=(id:SceneId)=>(e:KeyboardEvent<SVGElement>)=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();activate(id)();}};
 const events=useFactoryStore(s=>s.pulses),epoch=useFactoryStore(s=>s.snapshot?.epoch),hb=useFactoryStore(s=>s.snapshot?.heartbeat),agent=useFactoryStore(s=>s.snapshot?.agents),chan=useFactoryStore(s=>s.snapshot?.channel);
 useEffect(()=>{if(!events.length)return;const t=setTimeout(()=>useFactoryStore.getState().clearPulses(),500);return()=>clearTimeout(t);},[events]);
 const phase={packetT:0.5};
 const active=(id:string)=>events.some(e=>e.target===id||e.source===id);
 return <section className="card scene"><h2>中央协作 <button className="quiet" onClick={open}>通信详情</button></h2>
 <svg className="bl-map" viewBox="0 0 720 540" role="group" aria-label="GPT、Rust PM、Muse 实际通信线路">
  <defs>
   <filter id="light" x="-150%" y="-150%" width="400%" height="400%"><feGaussianBlur stdDeviation="5"/></filter>
   <linearGradient id="holo" x2="0" y2="1"><stop stopColor="#1cafff" stopOpacity="0"/><stop offset="1" stopColor="#28d6ff" stopOpacity=".32"/></linearGradient>
   <radialGradient id="base"><stop stopColor="#123b60"/><stop offset="1" stopColor="#061427"/></radialGradient>
  </defs>
  {gridPaths.map((d,i)=><path key={i} d={d} stroke="#468fca" opacity=".09"/>)}
  <g transform="translate(360 290) scale(1 .63)">
   {ringRadii.map(r=><circle key={r} r={r} fill="none" stroke="#308ac5" opacity=".4" strokeDasharray={r===303?'2 9':'none'}/>)}
   <g className="bl-rot">
    <circle r="240" fill="none" stroke="#61dfff" strokeWidth="3" strokeDasharray="80 297" opacity=".65"/>
    <circle r="165" stroke="#38acf8" fill="none" strokeWidth="6" strokeDasharray="3 14"/>
   </g>
   {events.some(e=>e.kind==='heartbeat'||e.kind.startsWith('patrol_'))&&<g className="bl-sweep">
    <path d="M0 0L297 0A297 297 0 0 0 210 -210Z" fill="#1cceff" opacity=".09"/>
    <path d="M0 0H297" stroke="#49d8ff" opacity=".7" strokeWidth="2"/>
   </g>}
   {events.some(e=>e.kind==='heartbeat'||e.kind.startsWith('patrol_'))&&<circle className="bl-pulse" r="210" fill="none" stroke="#51fafa" strokeWidth="3" opacity=".5"/>}
  </g>
  {roleDefs.map(role=>{
   const on=active(role.id);
   const packet={cx:360+(role.x-360)*phase.packetT,cy:290+(role.y-290)*phase.packetT};
   return <g key={role.id}>
    <path d={`M360 290L${role.x} ${role.y}`} stroke={role.color} opacity=".3" strokeWidth="2"/>
    <g transform={`translate(${role.x} ${role.y})`}>
     {stationLayers.map(j=><path key={j} transform={`translate(0 ${j*5})`} d="M-73 0L0 -33L73 0L0 33Z" stroke={role.color} strokeOpacity={on?1:.45} fill="#0f2641"/>)}
     <g stroke={role.color} strokeWidth="3" fill="#113c59"><circle cy="-23" r="11"/><path d="M-20 3Q-20 -11 0 -9Q20 -11 20 3Z"/></g>
    </g>
    <text x={role.x} y={role.y+62} textAnchor="middle" fill="#e8f6ff" fontSize="15" fontWeight="700">{role.name}</text>
    <text x={role.x} y={role.y+80} textAnchor="middle" fill="#a3b7ca" fontSize="11">{role.duty}</text>
   </g>;})}
  <g transform="translate(360 292)">
   {baseLayers.map(j=><ellipse key={j} cy={j*8} rx={108-j*4} ry="47" fill="url(#base)" stroke="#2ea6e9" strokeWidth="2" opacity=".92"/>)}
   <ellipse rx="95" ry="38" stroke="#53edff" strokeWidth="10" filter="url(#light)" fill="none"/>
   <ellipse rx="94" ry="38" stroke="#6efaff" strokeWidth="2" fill="none"/>
   <path d="M-79 -148V0Q0 60 79 0V-148Z" fill="url(#holo)"/>
   <ellipse cy="-104" rx="79" ry="28" fill="none" stroke="#2da2db" strokeDasharray="4 5"/>
   <ellipse rx="64" ry="23" fill="#1494d3" opacity=".55"/>
   <text y="-70" textAnchor="middle" fill="#e8f6ff" fontSize="19" fontWeight="700">Rust PM</text>
  </g>
  <g aria-hidden="true"><rect x="282" y="232" width="156" height="40" rx="9" fill="#0B2A44" stroke="#53b5ff" strokeWidth="1.5"/><circle cx="300" cy="252" r="5" fill={chan?.state==='fresh'?'#52f2ae':chan?.state==='stale'?'#ffd36a':'#8fa6ba'}/><text x="368" y="249" textAnchor="middle" fill="#E6EDF5" fontSize="13" fontWeight="700">Message Channel</text><text x="368" y="264" textAnchor="middle" fill="#A3B5C7" fontSize="10">NATS JetStream · {state(chan?.state)}</text></g>
  <g aria-hidden="true"><rect x="285" y="445" width="150" height="68" rx="10" fill="#102234" stroke="#ffd36a" strokeWidth="1.5"/><path d="M305 472h18l6-12 10 24 7-12h24" fill="none" stroke="#ffd36a" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round"/><text x="360" y="500" textAnchor="middle" fill="#E6EDF5" fontSize="13" fontWeight="700">Heartbeat · {state(hb?.state)}</text></g>
  {events.map(e=>{
   const src=roleDefs.find(r=>r.id===e.source),tgt=roleDefs.find(r=>r.id===e.target);
   let d:string|null=null,color='#76ddff';
   if(e.kind==='published'&&src){d=`M${src.x} ${src.y}L360 290`;color='#53b5ff';}
   else if((e.kind==='attempt'||e.kind==='nudge_attempt')&&tgt){d=`M360 290L${tgt.x} ${tgt.y}`;color=e.kind==='nudge_attempt'?'#ffa65b':'#76ddff';}
   else if(e.kind==='ack'&&tgt){d=`M${tgt.x} ${tgt.y}L360 290`;color='#c9a7ff';}
   else if(['delivered','nudge_delivered'].includes(e.kind)&&tgt){d=`M${tgt.x} ${tgt.y}L360 290`;color=e.kind==='nudge_delivered'?'#ffa65b':'#52f2ae';}
   else if(['unknown','parked','failed','nudge_unknown','nudge_parked','nudge_failed'].includes(e.kind)&&tgt){d=`M360 290L${tgt.x} ${tgt.y}`;color='#ff6c79';}
   else if(e.kind==='heartbeat'){d='M360 380L360 470';color='#ffd36a';}
   if(!d)return null;
   return <path key={epoch+':'+e.kind+':'+e.seq+':'+e.target} className="electric" d={d} stroke={color} strokeWidth="5" fill="none" strokeLinecap="round" pathLength="100"/>;})}
  {([{id:'gpt-line',name:'GPT 侧通信线路',x:400,y:170,w:120,h:90},{id:'muse-line',name:'Muse 侧通信线路',x:200,y:300,w:120,h:90},{id:'gpt',name:'GPT 角色',x:500,y:90,w:166,h:160},{id:'muse',name:'Muse 角色',x:54,y:357,w:166,h:160},{id:'channel',name:'Message Channel',x:282,y:232,w:156,h:40},{id:'heartbeat',name:'Heartbeat',x:285,y:445,w:150,h:68}] as const).map(({id,name,x,y,w,h})=><rect key={id} className="scene-hit" x={x} y={y} width={w} height={h} rx="8" fill="transparent" stroke="transparent" tabIndex={0} role="button" aria-label={name+'详情'} onClick={activate(id)} onKeyDown={keyboard(id)}><title>{name}详情</title></rect>)}
 </svg>
 <p className="muted">真实事件驱动 / 角色连线表示本轮协作 / 无证据不连线</p>
 <div className="toolbar"><span>Agent 观测：{state(agent?.state)}</span><span>心跳：{state(hb?.state)} <Num value={hb?.value?.sequence}/></span></div></section>
}
function Current({onOpen}:{onOpen:(id:string)=>void}){
 const d=useFactoryStore(s=>s.snapshot?.currentTask),rec=useFactoryStore(s=>s.snapshot?.recommendedTaskId);
 return <section className="card"><h2>当前任务</h2>{d?.id?<><button className="tasklink" onClick={()=>onOpen(d.id)}>{d.id} · {d.title}</button><p>{state(d.status)} · {d.assignee??'未指派'}</p><p>{d.blocker??'无已记录阻塞'}</p><p className="muted">登记至{d.completedAt?'完成':'当前'}：{(()=>{const a=Date.parse(d.createdAt),b=d.completedAt?Date.parse(d.completedAt):Date.now();return Number.isFinite(a)&&Number.isFinite(b)&&b>=a?Math.round((b-a)/60000)+' 分钟':'—'})()} · {(()=>{const f=(k:string)=>{const a=(d.checks??[]).filter(c=>c.kind===k);return a.length?a.filter(c=>c.result==='Pass').length+'/'+a.length:'未指定'};return 'DoR '+f('DoR')+' · DoD '+f('DoD')})()}</p><div className="checks">{(d.checks??[]).map(c=><div key={c.id}>{c.kind} · {c.result} · {c.text}</div>)}</div></>:<p className="muted">无当前进行中任务</p>}<p className="muted">推荐：{rec??'无'}</p></section>
}
function sum(c:Record<string,Counts>|undefined,key:keyof Counts){const a=c?.gpt?.[key],b=c?.muse?.[key];return typeof a==='number'&&typeof b==='number'?a+b:null;}
function Communication({open}:{open:()=>void}){
 const comm=useFactoryStore(s=>s.snapshot?.communication);
 const c=comm?.value?.counts;
 return <section className="card"><h2>通信指标 <button className="quiet" onClick={open}>近10条</button></h2><span className="muted">全局 · 本运行实例 · {state(comm?.state)}</span><div className="metrics"><Metric id="published"/><Metric id="delivered"/><Metric id="ack"/><Metric id="pending"/><Metric id="ackPending"/><Metric id="failed"/><Metric id="unknown"/><Metric id="parked"/><Metric id="nudgeDelivered"/></div><p className="muted">Muse→GPT 送达 {c?.gpt?.delivered??'—'} · Unknown {c?.gpt?.unknown??'—'}；GPT→Muse 送达 {c?.muse?.delivered??'—'} · Unknown {c?.muse?.unknown??'—'}</p></section>
}
function Runtime(){
 const sys=useFactoryStore(s=>s.snapshot?.system),p=useFactoryStore(s=>s.snapshot?.patrol),c=useFactoryStore(s=>s.snapshot?.channel),k=useFactoryStore(s=>s.snapshot?.knowledge),shell=useFactoryStore(s=>s.snapshot?.shell),skill=useFactoryStore(s=>s.snapshot?.skill);
 return <section className="card"><h2>运行与系统</h2><div className="metrics two"><Metric id="cpu"/><Metric id="memory"/><Metric id="gptPatrol"/><Metric id="musePatrol"/><Metric id="patrolOk"/><Metric id="patrolFail"/></div><p className="muted">系统 {state(sys?.state)} · 巡检 {state(p?.state)} · Channel {state(c?.state)}</p><p>Shell {state(shell?.state)} · Skill {state(skill?.state)}</p><p>知识：{k?.value?k.value.exists?'已存在':'未找到':state(k?.state)}</p></section>
}
const sceneNames:Record<SceneId,string>={gpt:'GPT 角色',muse:'Muse 角色',channel:'Message Channel',heartbeat:'Heartbeat','gpt-line':'GPT 侧通信线路','muse-line':'Muse 侧通信线路'};
const timeText=(ms?:number|null)=>typeof ms==='number'&&Number.isFinite(ms)?new Date(ms).toLocaleString():'—';
const shown=(x:unknown)=>typeof x==='number'&&Number.isFinite(x)?String(x):typeof x==='boolean'?(x?'是':'否'):'—';
function SampleFact({name,sample,stale}:{name:string;sample?:{state:string;source:string;sampledAtMs:number|null};stale:boolean}){
 return <p className="muted">{name} · {state(stale&&sample?.state==='fresh'?'stale':sample?.state)} · 来源 {sample?.source??'—'} · 采样 {timeText(sample?.sampledAtMs)}</p>;
}
function eventMatches(e:Event,selection:Selection){
 if(selection.kind==='overview')return true;
 if(selection.kind==='metric'){
  const def:MetricDefinition=metricDefs[selection.id];
  if(def.source==='patrol')return e.kind.startsWith('patrol_')&&(selection.id!=='gptPatrol'||e.target==='gpt')&&(selection.id!=='musePatrol'||e.target==='muse')&&(selection.id!=='patrolOk'||e.kind==='patrol_ok')&&(selection.id!=='patrolFail'||e.kind==='patrol_fail');
  if(def.source==='channel')return ['published','publish_fail','ack','channel_ok','channel_fail'].includes(e.kind);
  if(def.source==='communication')return e.kind===({published:'published',delivered:'delivered',ack:'ack',failed:'failed',unknown:'unknown',parked:'parked',nudgeDelivered:'nudge_delivered'} as Partial<Record<MetricId,string>>)[selection.id];
  return false;
 }
 const id=selection.id;
 if(id==='heartbeat')return e.kind==='heartbeat';
 if(id==='channel')return ['published','publish_fail','ack','channel_ok','channel_fail'].includes(e.kind);
 if(id==='gpt'||id==='muse')return e.target===id||e.source===id;
 const target=id==='gpt-line'?'gpt':'muse';
 return e.kind==='published'?e.source===target:e.target===target&&['attempt','delivered','failed','unknown','parked','ack','nudge_attempt','nudge_delivered','nudge_failed','nudge_unknown','nudge_parked'].includes(e.kind);
}
function MetricDetail({selection}:{selection:Selection}){
 const snap=useFactoryStore(s=>s.snapshot),stale=useFactoryStore(s=>s.stale);
 if(!snap)return <p>快照未取得</p>;
 const events=snap.events.filter(e=>eventMatches(e,selection));
 let facts;
 if(selection.kind==='metric'){
  const def:MetricDefinition=metricDefs[selection.id],v=metricValue(snap,def);
  const sample=def.source==='taskMetrics'?{state:snap.taskMetrics?'fresh':'unavailable',source:'snapshot.taskMetrics · 项目任务投影',sampledAtMs:snap.taskMetrics?snap.generatedAtMs:null}:snap[def.source];
  facts=<article><h3>{def.label}</h3><p className="num">{v==null?'—':def.format?def.format(v):v.toLocaleString()}</p><p>{def.meaning}</p><SampleFact name="指标" sample={sample} stale={stale}/></article>;
 }else if(selection.kind==='scene'){
  const id=selection.id;
  if(id==='heartbeat'){
   const v=snap.heartbeat.value;
   facts=<article><h3>{sceneNames[id]}</h3><p>运行 {shown(v?.running)} · 序列 {shown(v?.sequence)} · 周期 {shown(v?.periodSecs)} 秒</p><p>最近触发距采样 {shown(v?.lastTickAgoMs)} ms</p><SampleFact name="Heartbeat" sample={snap.heartbeat} stale={stale}/></article>;
  }else if(id==='channel'){
   facts=<article><h3>{sceneNames[id]}</h3>{(['gpt','muse'] as const).map(t=><p key={t}>发往 {t==='gpt'?'GPT':'Muse'}：待消费 {shown(snap.channel.value?.[t]?.pending)} · 待 ACK {shown(snap.channel.value?.[t]?.ackPending)}</p>)}<SampleFact name="消息通道" sample={snap.channel} stale={stale}/></article>;
  }else if(id==='gpt'||id==='muse'){
   const agent=snap.agents.value?.[id],patrol=snap.patrol.value?.[id];
   facts=<article><h3>{sceneNames[id]}</h3><p>读取有效 {shown(agent?.agentValid)} · 最近读取 {timeText(agent?.lastObservedMs)} · 最近活动 {timeText(agent?.lastChangedMs)}</p><p>巡检 {shown(patrol?.patrolRounds)} · 成功 {shown(patrol?.patrolOk)} · 失败 {shown(patrol?.patrolFail)}</p><SampleFact name="Agent" sample={snap.agents} stale={stale}/><SampleFact name="巡检" sample={snap.patrol} stale={stale}/></article>;
  }else{
   const target=id==='gpt-line'?'gpt':'muse',other=target==='gpt'?'muse':'gpt',v=snap.communication.value?.counts[target],out=snap.communication.value?.counts[other],q=snap.channel.value?.[target];
   facts=<article><h3>{sceneNames[id]}</h3><p>{target==='gpt'?'GPT→Muse':'Muse→GPT'} · 向 Channel 发布 {shown(out?.published)}</p><p>{target==='gpt'?'Muse→GPT':'GPT→Muse'} · 从 Channel 送达 {shown(v?.delivered)} · ACK {shown(v?.ack)}</p><p>Unknown {shown(v?.unknown)} · Parked {shown(v?.parked)} · 待消费 {shown(q?.pending)} · 待 ACK {shown(q?.ackPending)}</p><SampleFact name="通信" sample={snap.communication} stale={stale}/><SampleFact name="消息通道" sample={snap.channel} stale={stale}/></article>;
  }
 }else{
  facts=<>{(['heartbeat','agents','patrol','channel','communication','system'] as const).map(k=><SampleFact key={k} name={k} sample={snap[k]} stale={stale}/>)}</>;
 }
 return <>{facts}<h3>本批相关增量事件</h3>{events.length?events.map(e=><article key={e.seq}><strong>{e.seq} · {e.kind}</strong><p>{e.source} → {e.target??'—'}</p><small>{timeText(e.atMs)} · {e.correlationId??'—'} · {e.reasonCode??'—'}</small></article>):<p>本批无相关增量事件</p>}{snap.cursorGap&&<p>事件游标断档，此处不是完整历史。</p>}</>;
}
function buildInitPrompt(role:string,p:{name:string;repository?:string}|undefined,project:string){
 if(!project||!p||!p.repository)return '关键项目定位缺失：请先选择已登记且含仓库地址的项目，再生成初始化提示词。';
 return ['INIT：你是本项目的 '+role+' 协作Agent；项目名称 '+p.name+'，正式项目ID '+project+'，项目仓库 '+(p.repository||'请查证')+'，开发分支请从项目规则/实际checkout核实。单GPT与单Muse主会话。按项目AGENTS.md、最新用户裁决确认各自角色（GPT偏需求/设计/审查裁决；Muse偏实现/测试/本地工具/部署；具体权限由项目定义）。',
 '先从官方产品仓库 murphylan/bridge-2.0 的已确认ref（首版 bridge2.0）获取 skills/bridge/SKILL.md；支持原生Skill则使用，否则直接读取并遵循完整文档；然后读取本项目AGENTS.md、正式设计/当前任务文档及按需 bridge/KNOWLEDGE.md。真实任务以已部署SQLite/REST权威为准，查最新任务、PR、HEAD、测试与部署事实，不从旧记忆推定完成，不重复登记，不创建TASKS.json。新项目仅在用户明确授权时通过现有项目与批量任务API一次接入。',
 '通信优先Bridge：GPT发给Muse使用独立行BRIDGE-BEGIN-MUSE / BRIDGE-END-MUSE；Muse发给GPT使用独立行BRIDGE-BEGIN-GPT / BRIDGE-END-GPT；正文≤500字，详细资料走GitHub，PR作必要备援，Unknown不盲重发，不将ACK当实际送达。收到“继续”执行REFRESH，按需恢复并做首个未完成动作，不重复催办、重做已完成工作。通信或另一Agent离线仍先用合法可用渠道初始化，缺能力如实报未验证。',
 role==='GPT'?'GPT执行真实仓库/设计/PR读取及下一步本职工作；没有可用能力则明确阻塞，不宣称成功，不修改未经授权分支、生产或队列。':'Muse验证实际授权本机工具和正式Bridge Shell请求（pwd与requestId回执、退出码、项目cwd，必要时核对git/cargo/node/npm）；没有可用能力则明确阻塞，不宣称成功，不修改未经授权分支、生产或队列。',
 '输出项目、角色、当前真实任务及版本、实际能力证据、首个阻塞或下一步；无阻塞立即NEXT。仅按角色和场景做最小所需验证，无需机械全量自检。'].join('\n');
}
type PmStatus={available:boolean;savedNudgeEnabled:boolean|null;effectiveNudgeEnabled:boolean|null;runtimeState:'off'|'observed'|'unknown';restartRequired:boolean|null};
const pmMode=(value:boolean|null|undefined)=>value===true?'PM 巡检 + 跟催':value===false?'PM 巡检':'不可确认';
function PmSettings(){
 const [status,setStatus]=useState<PmStatus|null>(null),[choice,setChoice]=useState<boolean|null>(null);
 const [pending,setPending]=useState(true),[message,setMessage]=useState(''),[reload,setReload]=useState(0);
 const session=useRef<AbortController|null>(null);
 useEffect(()=>{
  const controller=new AbortController();session.current=controller;
  setPending(true);setStatus(null);setChoice(null);setMessage('');
  fetch('/api/factory/settings/pm',{cache:'no-store',signal:controller.signal})
   .then(async r=>{if(!r.ok)throw Error(String(r.status));return await r.json() as PmStatus;})
   .then(s=>{if(!controller.signal.aborted){setStatus(s);setChoice(s.savedNudgeEnabled);}})
   .catch(()=>{if(!controller.signal.aborted)setMessage('读取配置失败，请重新读取。');})
   .finally(()=>{if(!controller.signal.aborted)setPending(false);});
  return()=>{controller.abort();session.current=null;};
 },[reload]);
 async function save(){
  const controller=session.current;
  if(!controller||controller.signal.aborted||pending||!status?.available||choice===null||choice===status.savedNudgeEnabled)return;
  setPending(true);setMessage('');
  try{
   const r=await fetch('/api/factory/settings/pm',{method:'PATCH',headers:{'Content-Type':'application/json'},body:JSON.stringify({nudgeEnabled:choice}),signal:controller.signal,cache:'no-store'});
   if(!r.ok)throw Error(String(r.status));
   const saved:PmStatus=await r.json();
   if(!saved.available||saved.savedNudgeEnabled!==choice)throw Error('unconfirmed');
   if(!controller.signal.aborted){setStatus(saved);setChoice(saved.savedNudgeEnabled);setMessage('已确认保存配置。'+(saved.restartRequired===false?'当前生效模式与保存一致。':'请手动执行 bridge restart 生效。'));}
  }catch{
   if(!controller.signal.aborted){setStatus(null);setChoice(null);setMessage('保存结果未确认，请重新读取配置后再试。');}
  }finally{if(!controller.signal.aborted)setPending(false);}
 }
 const disabled=pending||!status?.available;
 return <section aria-label="PM 管理"><h3>PM 管理</h3>
  <p>已保存：{pmMode(status?.savedNudgeEnabled)}</p>
  <p>当前生效：{status?.runtimeState==='off'?'运行已关闭（诊断状态）':pmMode(status?.effectiveNudgeEnabled)}</p>
  <fieldset disabled={disabled}><legend>工作模式</legend>
   <p><label><input type="radio" name="pm-mode" checked={choice===false} onChange={()=>setChoice(false)}/> PM 巡检</label></p>
   <p><label><input type="radio" name="pm-mode" checked={choice===true} onChange={()=>setChoice(true)}/> PM 巡检 + 跟催</label></p>
  </fieldset>
  <p className="muted">{status?.restartRequired===true?'已保存设置待重启生效。':status?.restartRequired===false?'已保存与当前生效模式一致。':'当前生效状态不可确认。'} 保存不会停止巡检或自动重启；修改后手动执行 <code>bridge restart</code>。</p>
  <div className="toolbar"><button type="button" disabled={disabled||choice===null||choice===status?.savedNudgeEnabled} onClick={save}>保存</button><button type="button" disabled={pending} onClick={()=>setReload(v=>v+1)}>重新读取</button></div>
  <p role="status">{pending?'处理中…':message||(!status?.available?'配置不可得或不可写。':'')}</p>
 </section>;
}
type ClearDirection={target:string;cleared:number;retainedTaken:number;remaining:number;newAfterCutoff:number};
type ClearReport={status:'complete'|'complete_with_retained'|'partial'|'unknown'|'busy'|'refused';reason:string|null;cutoff:number;directions:ClearDirection[];clearedTotal:number;retainedTakenTotal:number;remainingTotal:number;newAfterCutoffTotal:number};
function ClearPending(){
 const [stage,setStage]=useState<'idle'|'confirm'|'pending'>('idle');
 const [report,setReport]=useState<ClearReport|null>(null);
 const [message,setMessage]=useState('');
 async function run(){
  if(stage!=='confirm')return;
  setStage('pending');setReport(null);setMessage('');
  try{
   const r=await fetch('/api/factory/channel/clear-pending',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({confirm:true}),cache:'no-store'});
   const data=await r.json().catch(()=>null);
   if((r.status!==200&&r.status!==409)||!data||typeof data.status!=='string'||!Array.isArray(data.directions))throw Error(String(r.status));
   setReport(data as ClearReport);
  }catch{
   setMessage('清空结果未确认，请查看待消费计数后再决定是否重试。');
  }finally{setStage('idle');}
 }
 const name=(t:string)=>t==='gpt'?'发往 GPT':'发往 Muse';
 const headline=!report?'':report.status==='complete_with_retained'
  ?'未取出待处理已清空；已取出/在途消息保留，未宣称全部待处理清空。'
  :report.status==='complete'?'待处理消息已全部清空。'
  :report.status==='partial'?'部分清空，仍有未清除待处理消息。'
  :report.status==='busy'?'正在处理中，本次未执行清空。'
  :report.status==='refused'?'前置条件不满足，已拒绝且零删除。'
  :'清空结果未知，请以待消费计数回读为准。';
 return <section aria-label="消息队列"><h3>消息队列</h3>
  <p className="muted">一次清空 GPT 与 Muse 两个方向尚未取出的待处理消息；已取出/在途、已送达历史与清空后新消息保留。不自动执行。</p>
  {stage==='confirm'
   ?<><p>确认清空两个方向的待处理消息？</p><div className="toolbar">
     <button type="button" onClick={run}>确认清空</button>
     <button type="button" onClick={()=>setStage('idle')}>取消</button></div></>
   :<div className="toolbar"><button type="button" disabled={stage==='pending'} onClick={()=>{setReport(null);setMessage('');setStage('confirm');}}>全部清空</button></div>}
  <p role="status">{stage==='pending'?'清空中…':message}</p>
  {report&&<><p>{headline}</p>
   {report.directions.map(d=><p key={d.target}>{name(d.target)}：已清除 {d.cleared} · 保留已取出/在途 {d.retainedTaken} · 剩余 {d.remaining} · 清空后新消息 {d.newAfterCutoff}</p>)}
   <p>合计：已清除 {report.clearedTotal} · 保留 {report.retainedTakenTotal} · 剩余 {report.remainingTotal} · 新消息 {report.newAfterCutoffTotal}{report.reason?' · '+report.reason:''}</p></>}
 </section>;
}
function Detail({type,task,project,close,selection}:{type:Drawer;task:string;project:string;close:()=>void;selection:Selection}){
 const snap=useFactoryStore(s=>s.snapshot),alerts=useFactoryStore(s=>s.snapshot?.alerts),recent=useFactoryStore(s=>s.snapshot?.recentCommunications),d=useFactoryStore(s=>s.snapshot?.currentTask),projects=useFactoryStore(s=>s.snapshot?.projects);
 if(!type)return null;const p=projects?.find(x=>x.id===project);
 return <aside className="drawer" role="dialog" aria-label="详细信息"><div className="toolbar"><h2>{{task:'任务详情',alerts:'告警',communication:'最近通信',settings:'设置',metric:'指标详情'}[type]}</h2><button onClick={close}>关闭</button></div><p className="muted">快照生成 {snap?new Date(snap.generatedAtMs).toLocaleString():"—"} · 本批事件 {snap?.events.length??"—"}</p> {type==='alerts'?(!alerts?<p>告警数据未取得</p>:alerts.length?alerts.map((a,i)=><p key={i}>{a}</p>):<p>当前无已记录告警</p>):type==='communication'?(!recent?<p>通信数据未取得</p>:recent.length?recent.map(r=><article key={r.id}><strong>{r.kind==='nudge'?'PM→'+r.target:(r.target==='gpt'?'Muse→GPT':'GPT→Muse')} · {state(r.state)}</strong><p>{r.preview}</p><small>{new Date(r.atMs).toLocaleString()} · {r.reasonCode??r.kind}</small></article>):<p>本运行实例暂无记录</p>):type==='metric'?<MetricDetail selection={selection}/>:type==='settings'?<><p>{p?.name??'未选择项目'}</p><p>{p?.repository}</p><PmSettings/><ClearPending/>{['GPT','Muse'].map(role=>{const prompt=buildInitPrompt(role,p,project);return <div key={role}><h4>{role} 初始化提示词</h4><textarea readOnly rows={10} style={{width:'100%'}} value={prompt} aria-label={role+' 初始化提示词'}/><button disabled={!project||!p?.repository} onClick={()=>navigator.clipboard.writeText(prompt).then(()=>alert('已复制 '+role+' INIT 提示词')).catch(()=>alert('复制失败，请手动复制上方正文'))}>复制 {role} 初始化提示词</button></div>})}</>:d?.id===task?<><h3>{d.id} · {d.title}</h3><p>{d.description}</p><p>{state(d.status)} · {d.assignee??'未指派'} · revision {d.revision}</p><p>分支 {d.branch??'—'} · PR {d.prNumber??'—'}</p>{(d.checks??[]).map(c=><article key={c.id}>{c.kind} · {c.result}<p>{c.text}</p><small>{c.evidence}</small></article>)}</>:<p>等待任务数据</p>}</aside>
}
export default function Factory(){
 const [project,setProject]=useState(''),[task,setTask]=useState(''),[offset,setOffset]=useState(0),[drawer,setDrawer]=useState<Drawer>(null),[selection,setSelection]=useState<Selection>({kind:'overview'});
 const projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale),alertCount=useFactoryStore(s=>s.snapshot?.alerts.length);
 const select=useCallback((id:string)=>{useFactoryStore.getState().clearProject();setProject(id);setTask('');setOffset(0);if(id)try{localStorage.setItem('bridge.factory.project',id)}catch{}},[]);
 const clearTask=useCallback(()=>setTask(''),[]);
 useRefresh(project,task,offset,select,clearTask);
 const openMetric=useCallback((s:Selection)=>{setSelection(s);setDrawer('metric');},[]);
 const onTask=(id:string)=>{setTask(id);setDrawer('task');};
 const close=()=>{setDrawer(null);setTask('');};
 return <OpenDetail.Provider value={openMetric}><main className="factory"><style>{`
 .factory{min-height:100vh;background:#08131F;color:#E6EDF5;font:14px "PingFang SC","Microsoft YaHei","Noto Sans CJK SC",-apple-system,system-ui;padding:10px 16px;box-sizing:border-box}
 .factory *{box-sizing:border-box}.factory button,.factory select{font:inherit;color:#E6EDF5;background:#102234;border:1px solid #274057;border-radius:6px;padding:5px 10px;cursor:pointer}.factory button:hover{background:#17324D}.factory button:focus-visible,.factory select:focus-visible{outline:2px solid #53b5ff;outline-offset:2px}.factory button:disabled{opacity:.45;cursor:default}
 .header,.toolbar{display:flex;align-items:center;gap:8px;flex-wrap:wrap}.header{margin-bottom:8px}.header h1{font-size:22px;font-weight:700;margin:0 auto 0 0}
 .grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}.card{min-width:0;background:#102234;border:1px solid #274057;border-radius:10px;padding:8px 12px;min-height:200px}.card h2,.drawer h2{font-size:16px;font-weight:600;margin:0 0 8px;display:flex;align-items:center;justify-content:space-between;gap:8px}.card h2 .num{font-size:17px}.muted,.legend,small{color:#A3B5C7;font-size:12px}.metrics{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}.metrics.two{grid-template-columns:repeat(2,minmax(0,1fr))}.metric{display:flex;flex-direction:column;gap:2px;min-width:0}.factory .metric{background:transparent;border:1px solid transparent;text-align:left;padding:3px;align-items:flex-start}.factory .metric:hover,.factory .metric:focus-visible{border-color:#53b5ff;background:#17324D}.metric>span:first-child{font-size:12px;color:#A3B5C7}.scene-hit{cursor:pointer}.scene-hit:hover,.scene-hit:focus{stroke:#53b5ff;stroke-width:2;outline:none}.num{display:inline-block;font-variant-numeric:tabular-nums;font-size:26px;font-weight:700;line-height:1.2;color:#E6EDF5}.num>span{display:inline-block}.toolbar .num{font-size:14px}.blocks{display:grid;align-content:end;gap:5px;min-height:120px;max-height:220px;overflow:auto}.factory .block{font-size:10px;font-weight:700;color:#fff;aspect-ratio:1;min-width:0;max-height:42px;padding:0;border:0;border-radius:4px}.block.Completed{background:#15803D}.block.InProgress{background:#2563EB}.block.Pending{background:#94a3b8}.block.Cancelled{background:#64748B}.block.Recommended{background:#7c3aed}.legend{margin-top:8px}.scene{background:radial-gradient(ellipse at 50% 45%,#173f68,#0a1c30 75%);color:#e5eff9;border-color:#254762}.scene h2{color:#e5eff9}.scene .muted{color:#a3b7ca}.scene .num{color:#ffd36a}.bl-rot{transform-origin:0 0;animation:blrot 40s linear infinite}.bl-sweep{transform-origin:0 0;animation:blrot 5s linear infinite}.bl-pulse{animation:blpulse 5s linear infinite}@keyframes blrot{to{transform:rotate(360deg)}}@keyframes blpulse{0%{opacity:.9}100%{opacity:0}}.scene svg{width:100%;display:block}.quiet{font-size:12px!important}.checks{max-height:120px;overflow:auto;font-size:12px;color:#A3B5C7}.tasklink{text-align:left}.drawer{position:fixed;inset:0 0 0 auto;width:min(440px,95vw);padding:16px;background:#0D1E31;color:#E6EDF5;border-left:1px solid #274057;box-shadow:-10px 0 40px #0003;z-index:5;overflow:auto}.drawer article{border-top:1px solid #274057;padding:10px 0;overflow-wrap:anywhere}.drawer .toolbar{justify-content:space-between}.drawer .toolbar h2{margin:0}.drawer p{overflow-wrap:anywhere}.electric{pointer-events:none;stroke-dasharray:22 78;animation:flow .45s linear both;filter:drop-shadow(0 0 5px currentColor)}@keyframes flow{from{stroke-dashoffset:100;opacity:0}20%{opacity:1}to{stroke-dashoffset:0;opacity:0}}@keyframes bu{0%{transform:scaleY(.92)}40%{transform:translateY(-8px)}70%{transform:translateY(2px)}100%{transform:none}}@keyframes bd{0%{transform:none}40%{transform:translateY(5px)}100%{transform:none}}.bounce-up{animation:bu .42s ease}.bounce-down{animation:bd .42s ease}@media(max-width:980px){.grid{grid-template-columns:repeat(2,minmax(0,1fr))}}@media(max-width:650px){.grid{grid-template-columns:1fr}.factory{padding:8px}}.block{transition:transform .15s}.block:hover{transform:translateY(-2px) scale(1.06)}.drawer button{margin:4px 6px 4px 0}.drawer textarea,.drawer input{background:#08131F;color:#E6EDF5;border:1px solid #274057;border-radius:8px;padding:8px}.drawer code{color:#7dd3fc}@media(prefers-reduced-motion:reduce){.bounce-up,.bounce-down{animation:none}.electric{display:none}}
 `}</style><header className="header"><h1>Bridge 数字工厂</h1><select aria-label="项目" value={project} onChange={e=>select(e.target.value)}><option value="">选择项目</option>{projects?.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select><span className="muted">{stale?'数据过期':projects?'快照已连接':'加载中'}</span><button onClick={()=>setDrawer('alerts')}>告警 {alertCount??'—'}</button><button onClick={()=>openMetric({kind:'overview'})}>指标详情</button><button onClick={()=>setDrawer('settings')}>设置</button></header><div className="grid"><Tasks onTask={onTask} offset={offset} setOffset={setOffset}/><Scene open={()=>setDrawer('communication')}/><Research/><Current onOpen={onTask}/><Communication open={()=>setDrawer('communication')}/><Runtime/></div><Detail selection={selection} type={drawer} project={project} task={task} close={close}/></main></OpenDetail.Provider>
}

