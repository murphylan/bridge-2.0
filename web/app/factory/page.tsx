'use client';
import {createContext,useCallback,useContext,useEffect,useRef,useState,type KeyboardEvent} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
import './factory.css';
import {Badge,Button,Card,RadioGroup,Select,Separator,TextArea} from '@radix-ui/themes';
import {useFactoryStore, type Snapshot, type Counts, type Event} from '../../lib/store';
type Drawer='task'|'tasks'|'alerts'|'settings'|'communication'|'message'|'metric'|null;
const labels:Record<string,string>={fresh:'实时',stale:'过期',unavailable:'不可得',off:'关闭',Pending:'待办',InProgress:'进行中',Completed:'已完成',Cancelled:'已取消',Delivered:'已送达',Unknown:'未知',Parked:'已隔离',Failed:'发送失败',failed:'发送失败',delivered:'已送达',unknown:'未知',parked:'已隔离'};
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
 return <Button type="button" variant="ghost" color="gray" className="metric" onClick={()=>open({kind:'metric',id})} aria-label={def.label+'详情'}><span>{def.label}</span><Num value={value} format={def.format} animate={animate}/></Button>;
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
const iconPaths={folder:'M2 19V5H9L12 8H22V19Z',bell:'M4 17H20L18 14V9A6 6 0 0 0 6 9V14ZM10 21H14M12 2V3',gear:'M12 2L15 5H19V9L22 12L19 15V19H15L12 22L9 19H5V15L2 12L5 9V5H9ZM15 12A3 3 0 1 1 9 12A3 3 0 1 1 15 12',full:'M3 9V3H9M15 3H21V9M3 15V21H9M15 21H21V15',grid:'M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 14H21V21H14Z',wave:'M2 13H7L10 4L14 20L17 11H22',net:'M9 3H15V9H9ZM12 9V13H5V16M12 13H19V16M2 16H8V22H2ZM16 16H22V22H16Z',target:'M21 12A9 9 0 1 1 12 3M16 12A4 4 0 1 1 12 8M12 12L21 3M17 3H21V7',cpu:'M5 5H19V19H5ZM9 9H15V15H9ZM9 2V5M15 2V5M9 19V22M15 19V22M2 9H5M2 15H5M19 9H22M19 15H22',chat:'M3 4H21V18H10L5 22V18H3ZM7 9H17M7 13H13'} as const;
function Icon({name}:{name:keyof typeof iconPaths}){return <svg aria-hidden="true" className="icon" viewBox="0 0 24 24" stroke="currentColor" strokeWidth="1.7" fill="none" strokeLinecap="round" strokeLinejoin="round"><path d={iconPaths[name]}/></svg>}
function Name({icon,title,action,onClick}:{icon:keyof typeof iconPaths;title:string;action?:string;onClick?:()=>void}){return <h2><Icon name={icon}/>{title}{action&&<button className="more" type="button" onClick={onClick}>{action}</button>}</h2>}
function useMetric(id:MetricId){return useFactoryStore(s=>metricValue(s.snapshot,metricDefs[id]))}
const percent=(n:number)=>Number.isFinite(n)?Math.max(0,Math.min(100,n)):0;
const eff=(s:string|undefined,stale:boolean)=>stale&&s==='fresh'?'stale':s;
function Tasks({onTask,open}:{onTask:(id:string)=>void;open:()=>void}){
 const tasks=useFactoryStore(s=>s.snapshot?.tasks),metrics=useFactoryStore(s=>s.snapshot?.taskMetrics),recommended=useFactoryStore(s=>s.snapshot?.recommendedTaskId);
 const entries=tasks?.items??[];
 const color=(t:{id:string;status:string})=>t.id===recommended&&t.status==='Pending'?'Recommended':t.status;
 const order=['Completed','InProgress','Recommended','Pending','Cancelled'];
 const visible=[...entries].sort((a,b)=>Number(!['InProgress','Recommended'].includes(color(a)))-Number(!['InProgress','Recommended'].includes(color(b)))).slice(0,48).sort((a,b)=>order.indexOf(color(a))-order.indexOf(color(b)));
 const rec=metrics&&recommended?1:0;
 return <section className="panel tasks-panel"><Name icon="grid" title="任务全貌" action="全部任务" onClick={open}/><div className="row"><span className="big"><Num value={metrics?.completed}/></span><em>/ {metrics?.total??'—'} 项完成</em><b className="push g rate"><Num value={metrics?.completionRate==null?null:metrics.completionRate*100} format={n=>n.toFixed(0)+'%'}/></b></div><div className="matrix">
 {visible.map(t=><button type="button" key={t.id} data-task-id={t.id} className={'block '+color(t)} title={t.id+' · '+t.title+' · '+state(t.status)} aria-label={t.id+' '+t.title+' '+state(t.status)} onClick={()=>onTask(t.id)}/>)}
 {!visible.length&&<span className="matrix-empty muted">{tasks?'暂无任务':'等待项目数据'}</span>}
 </div><div className="row legend"><span><i className="g"/>完成 {metrics?.completed??'—'}</span><span><i className="b"/>进行 {metrics?.inProgress??'—'}</span><span><i className="a"/>推荐 {metrics?rec:'—'}</span><span><i className="dim"/>待办 {metrics?.pending==null?'—':Math.max(0,metrics.pending-rec)}</span></div></section>
}
// Current 1.0-derived SVG shapes; final user layout: GPT left, Muse right, Heartbeat below.
// workbench/components/digital-factory/FactoryDashboard.tsx (bl-map)
// + workbench/lib/live-board.ts (gridPaths/ringRadii/stationLayers/
// baseLayers/diagramPhase/packetPos/roleDefs), adapted only to
// 2.0 real events and a single Muse session (no muse2 station).
const gridPaths:string[]=Array.from({length:24},(_,i)=>`M${i*50-800} 0l940 540 M${i*50+200} 0l-940 540`);
const ringRadii=[110,152,194,252,303] as const;
const stationLayers=[3,2,1,0] as const;
const baseLayers=[4,3,2,1,0] as const;
const roleDefs=[
 {id:'gpt',name:'GPT',duty:'架构设计和技术裁决',x:112,y:165,color:'#70caff'},
 {id:'muse',name:'Muse',duty:'主会话 · 开发、验收与协调',x:608,y:165,color:'#4cf8ca'},
] as const;
function Scene(){
 const inspect=useContext(OpenDetail);
 const activate=(id:SceneId)=>()=>inspect({kind:'scene',id});
 const keyboard=(id:SceneId)=>(e:KeyboardEvent<SVGElement>)=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();activate(id)();}};
 const events=useFactoryStore(s=>s.pulses),epoch=useFactoryStore(s=>s.snapshot?.epoch),hb=useFactoryStore(s=>s.snapshot?.heartbeat),agent=useFactoryStore(s=>s.snapshot?.agents),chan=useFactoryStore(s=>s.snapshot?.channel),stale=useFactoryStore(s=>s.stale);
 const eff=(x?:string)=>stale&&x==='fresh'?'stale':x;const chanState=eff(chan?.state),hbState=eff(hb?.state),agentState=eff(agent?.state);const shownEvents=stale?[]:events;
 useEffect(()=>{if(!events.length)return;const t=setTimeout(()=>useFactoryStore.getState().clearPulses(),500);return()=>clearTimeout(t);},[events]);
 const pending=useMetric('pending'),ack=useMetric('ackPending'),patrol=useFactoryStore(s=>s.snapshot?.patrol);
 const active=(id:string)=>shownEvents.some(e=>e.target===id||e.source===id);
 const route=(id:string,inbound:boolean)=>id==='gpt'?(inbound?'M185 165H215L278 140':'M278 140L215 165H185'):(inbound?'M535 165H505L442 140':'M442 140L505 165H535');
 return <section className="panel hero"><Name icon="net" title="协作网络" action="链路详情" onClick={activate('channel')}/><div className="scene old-scene">
 <svg className="bl-map" viewBox="0 0 720 390" role="group" aria-label="GPT、Rust PM、Muse、Heartbeat 实际通信线路">
  <defs>
   <filter id="light" x="-150%" y="-150%" width="400%" height="400%"><feGaussianBlur stdDeviation="5"/></filter>
   <linearGradient id="holo" x2="0" y2="1"><stop stopColor="#1cafff" stopOpacity="0"/><stop offset="1" stopColor="#28d6ff" stopOpacity=".32"/></linearGradient>
   <radialGradient id="base"><stop stopColor="#123b60"/><stop offset="1" stopColor="#061427"/></radialGradient>
  </defs>
  {gridPaths.map((d,i)=><path key={i} d={d} stroke="#468fca" opacity=".09"/>)}
  <g transform="translate(360 180) scale(1 .50)">
   {ringRadii.map(r=><circle key={r} r={r} fill="none" stroke="#308ac5" opacity=".4" strokeDasharray={r===303?'2 9':'none'}/>)}
   <g>
    <circle r="240" fill="none" stroke="#61dfff" strokeWidth="3" strokeDasharray="80 297" opacity=".65"/>
    <circle r="165" stroke="#38acf8" fill="none" strokeWidth="6" strokeDasharray="3 14"/>
   </g>
   {shownEvents.some(e=>e.kind==='heartbeat'||e.kind.startsWith('patrol_'))&&<g className="bl-sweep">
    <path d="M0 0L297 0A297 297 0 0 0 210 -210Z" fill="#1cceff" opacity=".09"/>
    <path d="M0 0H297" stroke="#49d8ff" opacity=".7" strokeWidth="2"/>
   </g>}
   {shownEvents.some(e=>e.kind==='heartbeat'||e.kind.startsWith('patrol_'))&&<circle className="bl-pulse" r="210" fill="none" stroke="#51fafa" strokeWidth="3" opacity=".5"/>}
  </g>
  {roleDefs.map(role=>{
   const on=active(role.id);
   return <g key={role.id}>
    <path d={route(role.id,true)} stroke={role.color} opacity={on?".55":".32"} strokeWidth="2"/>
    <g transform={`translate(${role.x} ${role.y})`}>
     {stationLayers.map(j=><path key={j} transform={`translate(0 ${j*5})`} d="M-73 0L0 -33L73 0L0 33Z" stroke={role.color} strokeOpacity={on?1:.45} fill="#0f2641"/>)}
     <g stroke={role.color} strokeWidth="3" fill="#113c59"><circle cy="-23" r="11"/><path d="M-20 3Q-20 -11 0 -9Q20 -11 20 3Z"/></g>
    </g>
    <text x={role.x} y={role.y+62} textAnchor="middle" fill="#e8f6ff" fontSize="15" fontWeight="700">{role.name}</text>
    <text x={role.x} y={role.y+80} textAnchor="middle" fill="#a3b7ca" fontSize="11">{role.duty}</text>
   </g>;})}
  <g transform="translate(360 180)">
   {baseLayers.map(j=><ellipse key={j} cy={j*8} rx={108-j*4} ry="47" fill="url(#base)" stroke="#2ea6e9" strokeWidth="2" opacity=".92"/>)}
   <ellipse rx="95" ry="38" stroke="#53edff" strokeWidth="10" filter="url(#light)" fill="none"/>
   <ellipse rx="94" ry="38" stroke="#6efaff" strokeWidth="2" fill="none"/>
   <path d="M-79 -148V0Q0 60 79 0V-148Z" fill="url(#holo)"/>
   <ellipse cy="-104" rx="79" ry="28" fill="none" stroke="#2da2db" strokeDasharray="4 5"/>
   <ellipse rx="64" ry="23" fill="#1494d3" opacity=".55"/>
   <text y="-70" textAnchor="middle" fill="#e8f6ff" fontSize="19" fontWeight="700">Rust PM</text>
  </g>
  <g aria-hidden="true"><rect x="278" y="118" width="164" height="44" rx="9" fill="#0B2A44" stroke={chanState==='fresh'?'#53b5ff':chanState==='stale'?'#c98a2d':'#5b7186'} strokeWidth="1.5"/><circle cx="296" cy="140" r="5.5" fill={chanState==='fresh'?'#52f2ae':chanState==='stale'?'#ffd36a':'#8fa6ba'}/><text x="370" y="138" textAnchor="middle" fill="#E6EDF5" fontSize="14" fontWeight="700">Message Channel</text><text x="370" y="154" textAnchor="middle" fill="#A3B5C7" fontSize="11.5">NATS JetStream · {state(chanState)}</text></g>
  <path d="M360 259V306" stroke="#ffd36a" opacity=".32" strokeWidth="2"/>
  <g aria-hidden="true"><rect x="282" y="306" width="156" height="68" rx="10" fill="#102234" stroke={hbState==='fresh'?'#ffd36a':hbState==='stale'?'#c98a2d':'#5b7186'} strokeWidth="1.5"/><path d="M305 333h18l6-12 10 24 7-12h24" fill="none" stroke={hbState==='fresh'?'#ffd36a':hbState==='stale'?'#c98a2d':'#8fa6ba'} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round"/><text x="360" y="362" textAnchor="middle" fill="#E6EDF5" fontSize="14" fontWeight="700">Heartbeat · {state(hbState)}</text></g>
  {shownEvents.map(e=>{
   const src=roleDefs.find(r=>r.id===e.source),tgt=roleDefs.find(r=>r.id===e.target);
   let d:string|null=null,color='#76ddff';
   if(e.kind==='published'&&src){d=route(src.id,true);color='#53b5ff';}
   else if((e.kind==='attempt'||e.kind==='nudge_attempt')&&tgt){d=route(tgt.id,false);color=e.kind==='nudge_attempt'?'#ffa65b':'#76ddff';}
   else if(e.kind==='ack'&&tgt){d=route(tgt.id,true);color='#c9a7ff';}
   else if(['delivered','nudge_delivered'].includes(e.kind)&&tgt){d=route(tgt.id,true);color=e.kind==='nudge_delivered'?'#ffa65b':'#52f2ae';}
   else if(['unknown','parked','failed','nudge_unknown','nudge_parked','nudge_failed'].includes(e.kind)&&tgt){d=route(tgt.id,false);color='#ff6c79';}
   else if(e.kind==='heartbeat'){d='M360 306V259';color='#ffd36a';}
   else if(e.kind.startsWith('patrol_')&&(tgt||src)){d=route((tgt??src)!.id,true);color=e.kind==='patrol_fail'?'#ff6c79':'#82cfff';}
   if(!d)return null;
   return <path key={epoch+':'+e.kind+':'+e.seq+':'+e.target} className="electric" d={d} stroke={color} strokeWidth="5" fill="none" strokeLinecap="round" pathLength="100"/>;})}
  {([{id:'gpt-line',name:'GPT 侧通信线路',x:185,y:135,w:93,h:37},{id:'muse-line',name:'Muse 侧通信线路',x:442,y:135,w:93,h:37},{id:'gpt',name:'GPT 角色',x:39,y:126,w:146,h:126},{id:'muse',name:'Muse 角色',x:535,y:126,w:146,h:126},{id:'channel',name:'Message Channel',x:278,y:118,w:164,h:44},{id:'heartbeat',name:'Heartbeat',x:282,y:306,w:156,h:68}] as const).map(({id,name,x,y,w,h})=><rect key={id} className="scene-hit" x={x} y={y} width={w} height={h} rx="8" fill="transparent" stroke="transparent" tabIndex={0} role="button" aria-label={name+'详情'} onClick={activate(id)} onKeyDown={keyboard(id)}><title>{name}详情</title></rect>)}
 </svg></div><div className="bottom"><button className={shownEvents.some(e=>e.kind==='heartbeat')?'event-flash':''} onClick={activate('heartbeat')}><em>心跳周期</em><b><Num value={hb?.value?.periodSecs} format={n=>n+' s'}/></b></button><button onClick={()=>inspect({kind:'metric',id:'pending'})}><em>待消费</em><b><Num value={pending}/></b></button><button onClick={()=>inspect({kind:'metric',id:'ackPending'})}><em>未 ACK</em><b><Num value={ack}/></b></button><button className={shownEvents.some(e=>e.kind.startsWith('patrol_'))?'event-flash':''} onClick={()=>inspect({kind:'metric',id:'patrolOk'})}><em>巡检</em><b className={eff(patrol?.state)==='fresh'?'g':'a'}>{state(eff(patrol?.state))}</b></button></div></section>
}
function Current({onOpen}:{onOpen:(id:string)=>void}){
 const detail=useFactoryStore(s=>s.snapshot?.currentTask),entries=useFactoryStore(s=>s.snapshot?.tasks?.items),generated=useFactoryStore(s=>s.snapshot?.generatedAtMs);
 const active=entries?.find(t=>t.status==='InProgress')??(detail?.status==='InProgress'?detail:undefined);
 const d=detail?.id===active?.id?detail:active;
 const checks=detail?.id===d?.id?detail?.checks:undefined;
 const counts=(kind:string)=>{const a=checks?.filter(c=>c.kind===kind);return a?.length?{yes:a.filter(c=>c.result==='Pass').length,total:a.length}:null;};
 const dor=counts('DoR'),dod=counts('DoD'),elapsed=d&&generated?Math.max(0,Math.floor((generated-Date.parse(d.createdAt))/1000)):NaN;
 const duration=Number.isFinite(elapsed)?[Math.floor(elapsed/3600),Math.floor(elapsed/60)%60,elapsed%60].map(n=>String(n).padStart(2,'0')).join(':'):'—';
 return <section className="panel current-panel"><Name icon="target" title="当前任务" action={d?'详情':undefined} onClick={()=>d&&onOpen(d.id)}/>{d?<div className="spread"><div className="pair"><small title={d.id}>{d.id}</small><span className="tag">{state(d.status)}</span></div><button className="task" title={d.title} onClick={()=>onOpen(d.id)}>{d.title}</button><div className="pair"><em>{d.assignee??'未指派'}</em><span>已用时 <span className="nowrap">{duration}</span></span></div><div className="pair"><span>DoR　{dor?dor.yes+' / '+dor.total:'—'}</span><span>DoD　{dod?dod.yes+' / '+dod.total:'—'}</span></div><div className="track" aria-label={dod?'DoD通过比例':'DoD未定义'}>{dod&&<i className="b" style={{width:percent(dod.yes/dod.total*100)+'%'}}/>}</div></div>:<div className="spread"><p className="muted">无当前进行中任务或数据未取得</p></div>}</section>
}
function sum(c:Record<string,Counts>|undefined,key:keyof Counts){const a=c?.gpt?.[key],b=c?.muse?.[key];return typeof a==='number'&&typeof b==='number'?a+b:null;}
function Communication({open}:{open:()=>void}){
 const comm=useFactoryStore(s=>s.snapshot?.communication),stale=useFactoryStore(s=>s.stale),delivered=useMetric('delivered'),nudge=useMetric('nudgeDelivered'),failed=useMetric('failed'),unknown=useMetric('unknown'),parked=useMetric('parked');
 const counts=comm?.state==='off'||comm?.state==='unavailable'?undefined:comm?.value?.counts;
 const inspect=useContext(OpenDetail);
 return <section className="panel communication-panel"><Name icon="wave" title="通信指标" action="本次运行" onClick={open}/><div className="spread"><div className="pair"><button className="main-delivered" onClick={()=>inspect({kind:'metric',id:'delivered'})}><small>已确认送达</small><span className="big"><Num value={delivered} format={n=>n.toLocaleString()}/></span></button><div className="mini-placeholder" title="当前快照不提供可靠历史时序"><small>历史趋势不可得</small></div></div><div className="pair direction-count"><span className="g dot">发往 GPT　<Num value={counts?.gpt?.delivered}/></span><span className="p dot">发往 Muse　<Num value={counts?.muse?.delivered}/></span></div><div className="row stats rule">{([{id:'nudgeDelivered',name:'催办送达',value:nudge},{id:'failed',name:'失败尝试',value:failed},{id:'unknown',name:'未知',value:unknown},{id:'parked',name:'隔离',value:parked}] as const).map(m=><button key={m.id} onClick={()=>inspect({kind:'metric',id:m.id})}><small>{m.name}</small><b className={m.id==='failed'&&m.value?'a':''}><Num value={m.value}/></b></button>)}</div>{stale&&<small className="a">数据过期</small>}</div></section>
}
function Runtime({open,openMode}:{open:()=>void;openMode:()=>void}){
 const sys=useFactoryStore(s=>s.snapshot?.system),ag=useFactoryStore(s=>s.snapshot?.agents),ch=useFactoryStore(s=>s.snapshot?.channel),stale=useFactoryStore(s=>s.stale);
 const cpu=useMetric('cpu'),mem=useMetric('memory'),inspect=useContext(OpenDetail);
 const health=(a:{state:string;value:Record<string,Counts>|null}|undefined,key:'agentValid'|'channelOk')=>{const e=eff(a?.state,stale);if(e!=='fresh')return state(e);const g=a?.value?.gpt?.[key],m=a?.value?.muse?.[key];return g===false||m===false?'异常':g===true&&m===true?'正常':'未知';};
 const session=health(ag,'agentValid'),channel=health(ch,'channelOk');
 return <section className="panel runtime-panel"><Name icon="cpu" title="运行与系统" action="巡检详情" onClick={open}/><div className="spread">{([{id:'cpu',label:'CPU',value:cpu,c:'b'},{id:'memory',label:'内存',value:mem,c:'p'}] as const).map(x=><button key={x.id} className="meter" onClick={()=>inspect({kind:'metric',id:x.id})}><span>{x.label}</span><div className="track">{x.value!==null&&<i className={x.c} style={{width:percent(x.value)+'%'}}/>}</div><b><Num value={x.value} format={fmt} animate={sys?.state==='fresh'}/></b></button>)}<div className="pair rule"><em>会话巡检</em><span className={'dot '+(session==='正常'?'g':'a')}>{session}</span></div><div className="pair"><em>通道巡检</em><span className={'dot '+(channel==='正常'?'g':'a')}>{channel}</span></div><div className="pair"><em>巡检模式</em><button className="plain" onClick={openMode}>查看详情 ›</button></div></div></section>
}
type Recent=Snapshot['recentCommunications'][number];
type Filter='all'|'gpt-muse'|'muse-gpt'|'exception';
const messageDirection=(r:Recent):[string,string]=>[r.kind==='nudge'?'PM':r.target==='gpt'?'Muse':r.target==='muse'?'GPT':'未知',r.target==='gpt'?'GPT':r.target==='muse'?'Muse':'未知'];
const messageState=(r:Recent)=>state(r.state),exception=(r:Recent)=>/unknown|parked|fail/i.test(r.state);
function MessageDirection({row}:{row:Recent}){const [from,to]=messageDirection(row);const cls=(n:string)=>n==='GPT'?'g':n==='Muse'?'p':'a';return <span className="row direction"><b className={cls(from)}>{from}</b><em>→</em><b className={cls(to)}>{to}</b></span>}
function MessageStatus({row}:{row:Recent}){return <span className={'dot '+(row.state.toLowerCase()==='delivered'?'g':exception(row)?'a':'muted')}>{messageState(row)}</span>}
function RecentCommunications({open,onMessage}:{open:()=>void;onMessage:(id:string)=>void}){
 const recent=useFactoryStore(s=>s.snapshot?.recentCommunications),stale=useFactoryStore(s=>s.stale);
 const [filter,setFilter]=useState<Filter>('all');
 const rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs).filter(r=>filter==='all'||filter==='exception'&&exception(r)||filter==='gpt-muse'&&r.kind!=='nudge'&&r.target==='muse'||filter==='muse-gpt'&&r.kind!=='nudge'&&r.target==='gpt').slice(0,4);
 return <section className="panel log"><h2><Icon name="chat"/>实时通信<div className="tabs" aria-label="通信筛选">{([{id:'all',label:'全部'},{id:'gpt-muse',label:'GPT → Muse'},{id:'muse-gpt',label:'Muse → GPT'},{id:'exception',label:'异常'}] as const).map(f=><button className={filter===f.id?'active':''} key={f.id} aria-pressed={filter===f.id} onClick={()=>setFilter(f.id)}>{f.label}</button>)}</div>{stale&&<small className="a">过期</small>}<button className="more" onClick={open}>全部记录</button></h2><div className="entry head"><span>时间</span><span>通信方向</span><span>消息摘要</span><span>关联任务</span><span>送达状态</span><span/></div><div className="message-rows">{rows.map(r=><button key={r.id} className="entry" onClick={()=>onMessage(r.id)}><span className="muted">{new Date(r.atMs).toLocaleTimeString('zh-CN',{hour12:false})}</span><MessageDirection row={r}/><span title={r.preview}>{r.preview||'—'}</span><span className="muted">—</span><MessageStatus row={r}/><span className="arrow">›</span></button>)}{!rows.length&&<div className="empty-row muted">{recent?'当前筛选暂无通信记录':'通信数据未取得'}</div>}</div></section>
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
  facts=<><h3>通信指标</h3><div className="metrics">{(['published','delivered','ack','pending','ackPending','failed','unknown','parked','nudgeDelivered'] as const).map(id=><Metric key={id} id={id}/>)}</div><h3>巡检与资源</h3><div className="metrics">{(['cpu','memory','gptPatrol','musePatrol','patrolOk','patrolFail'] as const).map(id=><Metric key={id} id={id}/>)}</div>{(['heartbeat','agents','patrol','channel','communication','system','shell','skill','knowledge'] as const).map(k=><SampleFact key={k} name={k} sample={snap[k]} stale={stale}/>)}</>;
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
  <fieldset><legend>工作模式</legend><RadioGroup.Root disabled={disabled} value={choice===null?undefined:String(choice)} onValueChange={v=>setChoice(v==='true')} aria-label="工作模式">
   <p><label><RadioGroup.Item value="false"/> PM 巡检</label></p>
   <p><label><RadioGroup.Item value="true"/> PM 巡检 + 跟催</label></p>
  </RadioGroup.Root></fieldset>
  <p className="muted">{status?.restartRequired===true?'已保存设置待重启生效。':status?.restartRequired===false?'已保存与当前生效模式一致。':'当前生效状态不可确认。'} 保存不会停止巡检或自动重启；修改后手动执行 <code>bridge restart</code>。</p>
  <div className="toolbar"><Button type="button" disabled={disabled||choice===null||choice===status?.savedNudgeEnabled} onClick={save}>保存</Button><Button type="button" variant="soft" color="gray" disabled={pending} onClick={()=>setReload(v=>v+1)}>重新读取</Button></div>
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
     <Button type="button" color="red" onClick={run}>确认清空</Button>
     <Button type="button" variant="soft" color="gray" onClick={()=>setStage('idle')}>取消</Button></div></>
   :<div className="toolbar"><Button type="button" variant="soft" color="red" disabled={stage==='pending'} onClick={()=>{setReport(null);setMessage('');setStage('confirm');}}>全部清空</Button></div>}
  <p role="status">{stage==='pending'?'清空中…':message}</p>
  {report&&<><p>{headline}</p>
   {report.directions.map(d=><p key={d.target}>{name(d.target)}：已清除 {d.cleared} · 保留已取出/在途 {d.retainedTaken} · 剩余 {d.remaining} · 清空后新消息 {d.newAfterCutoff}</p>)}
   <p>合计：已清除 {report.clearedTotal} · 保留 {report.retainedTakenTotal} · 剩余 {report.remainingTotal} · 新消息 {report.newAfterCutoffTotal}{report.reason?' · '+report.reason:''}</p></>}
 </section>;
}
function Detail({type,task,project,close,selection,offset,setOffset,onTask,onMessage,messageId,openList,openTasks}:{type:Drawer;task:string;project:string;close:()=>void;selection:Selection;offset:number;setOffset:(v:number)=>void;onTask:(id:string)=>void;onMessage:(id:string)=>void;messageId:string;openList:()=>void;openTasks:()=>void}){
 const snap=useFactoryStore(s=>s.snapshot),alerts=useFactoryStore(s=>s.snapshot?.alerts),recent=useFactoryStore(s=>s.snapshot?.recentCommunications),d=useFactoryStore(s=>s.snapshot?.currentTask),projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale);
 const dialog=useRef<HTMLDialogElement>(null),opened=!!type;
 useEffect(()=>{if(!opened||!dialog.current)return;const node=dialog.current,opener=document.activeElement;if(!node.open)node.showModal();return()=>{if(node.open)node.close();if(opener instanceof HTMLElement&&opener.isConnected)opener.focus();};},[opened]);
 if(!type)return null;
 const p=projects?.find(x=>x.id===project),rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs),message=rows.find(r=>r.id===messageId);
 return <dialog ref={dialog} className="drawer" aria-labelledby="drawer-title" onCancel={e=>{e.preventDefault();close();}} onClick={e=>{if(e.target===e.currentTarget&&e.clientX<e.currentTarget.getBoundingClientRect().left)close();}}>
 <div className="drawer-head"><h2 id="drawer-title">{{task:'任务详情',tasks:'项目任务',alerts:'告警中心',communication:'通信记录',message:'通信详情',settings:'设置',metric:'指标详情'}[type]}</h2><Badge variant="soft" color={stale?'amber':snap?'green':'gray'}>{stale?'数据过期':snap?'实时':'未取得'}</Badge><button className="drawer-close" aria-label="关闭" onClick={close}>×</button></div>
 <p className="muted">快照生成 {snap?new Date(snap.generatedAtMs).toLocaleString():'—'} · 本批事件 {snap?.events.length??'—'}</p><Separator size="4" my="2"/>
 {type==='alerts'?(!alerts?<p>告警数据未取得</p>:alerts.length?alerts.map((a,i)=><article key={i}>{a}</article>):<p>当前无已记录告警</p>)
 :type==='communication'?<><p className="muted">本运行实例 · 当前快照可取得的最近 {rows.length} 条（非完整历史）</p>{!recent?<p>通信数据未取得</p>:rows.length?rows.map(r=><button className="drawer-item" key={r.id} onClick={()=>onMessage(r.id)}><div className="pair"><MessageDirection row={r}/><MessageStatus row={r}/></div><p>{r.preview||'—'}</p><small>{timeText(r.atMs)} · {r.reasonCode??r.kind}</small></button>):<p>本运行实例暂无记录</p>}</>
 :type==='message'?<>{message?<><article><div className="pair"><em>时间</em>{timeText(message.atMs)}</div><div className="pair"><em>方向</em><MessageDirection row={message}/></div><div className="pair"><em>送达状态</em><MessageStatus row={message}/></div><div className="pair"><em>关联任务</em>—</div><div className="pair"><em>原因</em>{message.reasonCode??'—'}</div><h3>消息摘要</h3><p>{message.preview||'—'}</p><small>现有快照仅提供摘要，不代表完整正文或完整送达过程。</small></article></>:<p>该记录已不在当前快照范围内。</p>}<button className="drawer-item" onClick={openList}>查看通信记录 ›</button></>
 :type==='tasks'?<><h3>研发指标</h3><div className="metrics">{(['completed','inProgress','pendingTasks','completionRate','completedToday','cancelled','dorOk','dodOk','dorReady','dorNotReady','dorUnspecified'] as const).map(id=><Metric id={id} key={id}/>)}</div><h3>任务列表</h3>{snap?.tasks?.items.map(t=><button key={t.id} className="drawer-item" onClick={()=>onTask(t.id)}><small>{t.id} · {state(t.status)}{t.prNumber?' · PR '+t.prNumber:''}</small><p>{t.title}</p></button>)}{snap?.tasks&&snap.tasks.total>snap.tasks.limit&&<div className="pair"><Button size="1" disabled={offset===0} onClick={()=>setOffset(Math.max(0,offset-snap.tasks!.limit))}>上一页</Button><small>{snap.tasks.offset+1}–{snap.tasks.offset+snap.tasks.items.length} / {snap.tasks.total}</small><Button size="1" disabled={offset+snap.tasks.limit>=snap.tasks.total} onClick={()=>setOffset(offset+snap.tasks!.limit)}>下一页</Button></div>}</>
 :type==='metric'?<MetricDetail selection={selection}/>
 :type==='settings'?<><p>{p?.name??'未选择项目'}</p><p>{p?.repository}</p><PmSettings/><ClearPending/>{['GPT','Muse'].map(role=>{const prompt=buildInitPrompt(role,p,project);return <div key={role}><h4>{role} 初始化提示词</h4><TextArea readOnly rows={10} style={{width:'100%'}} value={prompt} aria-label={role+' 初始化提示词'}/><Button variant="soft" disabled={!project||!p?.repository} onClick={()=>navigator.clipboard.writeText(prompt).then(()=>alert('已复制 '+role+' INIT 提示词')).catch(()=>alert('复制失败，请手动复制上方正文'))}>复制 {role} 初始化提示词</Button></div>})}</>
 :d?.id===task?<><h3>{d.id} · {d.title}</h3><p>{d.description}</p><p>{state(d.status)} · {d.assignee??'未指派'} · revision {d.revision}</p><p>分支 {d.branch??'—'} · PR {d.prNumber??'—'}</p><p>阻塞：{d.blocker??'无已记录阻塞'}</p>{(d.checks??[]).map(c=><article key={c.id}>{c.kind} · {c.result}<p>{c.text}</p><small>{c.evidence}</small></article>)}<button className="drawer-item" onClick={openTasks}>查看全部任务 ›</button></>:<p>等待任务数据</p>}
 </dialog>
}
function Clock(){const [now,setNow]=useState('—');useEffect(()=>{const tick=()=>setNow(new Date().toLocaleTimeString('zh-CN',{hour12:false}));tick();const t=setInterval(tick,1000);return()=>clearInterval(t);},[]);return <time>{now}</time>}
export default function Factory(){
 const [project,setProject]=useState(''),[task,setTask]=useState(''),[offset,setOffset]=useState(0),[drawer,setDrawer]=useState<Drawer>(null),[selection,setSelection]=useState<Selection>({kind:'overview'}),[messageId,setMessageId]=useState('');
 const projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale),alertCount=useFactoryStore(s=>s.snapshot?.alerts.length);
 const select=useCallback((id:string)=>{useFactoryStore.getState().clearProject();setProject(id);setTask('');setOffset(0);if(id)try{localStorage.setItem('bridge.factory.project',id)}catch{}},[]);
 const clearTask=useCallback(()=>setTask(''),[]);
 useRefresh(project,task,offset,select,clearTask);
 const openMetric=useCallback((s:Selection)=>{setSelection(s);setDrawer('metric');},[]);
 const onTask=(id:string)=>{setTask(id);setDrawer('task');};
 const close=()=>{setDrawer(null);setTask('');};
 const onMessage=(id:string)=>{setMessageId(id);setDrawer('message');};
 const openTasks=()=>{setTask('');setDrawer('tasks');};
 const openList=()=>setDrawer('communication');
 const toggleFull=async()=>{try{if(document.fullscreenElement)await document.exitFullscreen();else await document.documentElement.requestFullscreen();}catch{alert('当前环境不支持全屏，请使用浏览器的全屏功能。');}};
 return <OpenDetail.Provider value={openMetric}><div className="factory"><header className="header"><div className="row brand-wrap"><svg className="logo" viewBox="0 0 48 42" aria-hidden="true"><defs><linearGradient id="factory-logo-blue"><stop stopColor="#52edfa"/><stop offset="1" stopColor="#4077ff"/></linearGradient></defs><path fill="none" stroke="url(#factory-logo-blue)" strokeWidth="4" d="M3 34V17L14 8v26M34 34V8l11 9v17M0 26H48M14 10Q24 30 34 10M24 20v6"/></svg><div className="brand">Bridge <small>2.0</small></div></div><strong>数字工厂</strong><Select.Root value={project||undefined} onValueChange={select}><Select.Trigger className="project" aria-label="项目" placeholder="选择项目"/><Select.Content>{projects?.map(p=><Select.Item key={p.id} value={p.id}>{p.name}</Select.Item>)}</Select.Content></Select.Root><small className={'push '+(stale?'a':'muted')}>{stale?'数据过期':projects?'快照已连接':'加载中'}</small><Clock/><button title="告警" className="header-icon" aria-label={'告警 '+(alertCount??'未知')} onClick={()=>setDrawer('alerts')}><Icon name="bell"/>{!!alertCount&&<sup/>}</button><button title="设置" className="header-icon" aria-label="设置" onClick={()=>setDrawer('settings')}><Icon name="gear"/></button><button title="全屏" className="header-icon" aria-label="切换全屏" onClick={toggleFull}><Icon name="full"/></button></header><main className="factory-grid"><Tasks onTask={onTask} open={openTasks}/><Scene/><Communication open={()=>openMetric({kind:'overview'})}/><Current onOpen={onTask}/><Runtime open={()=>openMetric({kind:'overview'})} openMode={()=>setDrawer('settings')}/><RecentCommunications open={openList} onMessage={onMessage}/></main><Detail selection={selection} type={drawer} project={project} task={task} close={close} offset={offset} setOffset={setOffset} onTask={onTask} onMessage={onMessage} messageId={messageId} openList={openList} openTasks={openTasks}/></div></OpenDetail.Provider>
}
