'use client';
import {createContext,useCallback,useContext,useEffect,useRef,useState,type ReactNode} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
import './factory.css';
import {Badge,Button,RadioGroup,Select,Tabs,TextArea} from '@radix-ui/themes';
import {useFactoryStore, type Snapshot, type Counts, type Event} from '../../lib/store';
import {pendingLevel,pendingLevelText,heartbeatCountdown,trackQueue,type QueueTrack} from '../../lib/alarm';
import {validCount,isGptReadFailEvent,readStateNote,isRecovered,recoveryNote,newestFirst} from '../../lib/readfail';
import {deriveStatuses,type StatusItem} from '../../lib/status';
type Drawer='task'|'tasks'|'alerts'|'settings'|'communication'|'message'|'metric'|null;
const labels:Record<string,string>={waiting:'等待',attempting:'转发中',recoverable:'对账中',fresh:'实时',stale:'过期',unavailable:'不可得',off:'关闭',Pending:'待办',InProgress:'进行中',Completed:'已完成',Cancelled:'已取消',Delivered:'已送达',Unknown:'未知',Parked:'已隔离',Failed:'发送失败',failed:'发送失败',delivered:'已送达',unknown:'未知',parked:'已隔离'};
const state=(s?:string)=>s?labels[s]??s:'未知';
const fmt=(v:number)=>v.toFixed(1)+'%';
// 0116: metrics/alarm/bottom-bar derived only from the real snapshot.
// No backend/PM change, no simulated heartbeat or business data.
type Target='gpt'|'muse';
const targetName=(t:Target)=>t==='gpt'?'GPT':'Muse';
// Consecutive read failures are maintained by backend telemetry on
// each real read result (valid success 0, real failure +1, normal
// Busy unchanged, unknown unavailable) and projected via snapshot;
// the page never derives them from cumulative-counter deltas.
// Independent per-direction, per-queue (pending AND ackPending)
// no-progress duration alarms (30s yellow, 60s red), never mixed.
// Stale/missing channel data resets timing, shows unavailable.
// Clock starts at first fresh observation; earlier blockage is
// not fabricated.
const queueTrack:Record<Target,{pending:QueueTrack;ack:QueueTrack}>={gpt:{pending:null,ack:null},muse:{pending:null,ack:null}};
function backlogAlarm(snap:Snapshot|null,t:Target,now=Date.now(),fresh=true){
 const empty={backlog:null,blockedMs:null,level:0 as const};
 if(!snap)return{pending:empty,ack:empty};
 const q=snap.channel?.value?.[t],c=snap.communication?.value?.counts?.[t];
 const progress=(c?.delivered??0)+(c?.ack??0);
 const p=trackQueue(queueTrack[t].pending,snap.epoch,fresh,q?.pending,progress,now);
 const a=trackQueue(queueTrack[t].ack,snap.epoch,fresh,q?.ackPending,c?.ack??0,now);
 queueTrack[t]={pending:p.track,ack:a.track};
 return{pending:p,ack:a};
}
function useNow(){
 const [now,setNow]=useState(()=>Date.now());
 useEffect(()=>{const tick=()=>setNow(Date.now());tick();const timer=setInterval(tick,1000);return()=>clearInterval(timer);},[]);
 return now;
}
const relText=(ms:number|null|undefined,now:number)=>{
 if(typeof ms!=='number'||!Number.isFinite(ms))return'—';
 const sec=Math.max(0,Math.floor((now-ms)/1000));
 return sec<60?sec+' 秒前':sec<3600?Math.floor(sec/60)+' 分钟前':Math.floor(sec/3600)+' 小时前';
};
const blockedText=(ms:number|null)=>ms===null?'—':ms<60000?Math.floor(ms/1000)+' 秒':Math.floor(ms/60000)+' 分 '+Math.floor(ms%60000/1000)+' 秒';

function Num({value,format,animate=true}:{value?:number|null;format?:(v:number)=>string;animate?:boolean}){
 const stale=useFactoryStore(s=>s.stale),reset=useFactoryStore(s=>s.epochReset);
 return <AnimatedNumber value={value} format={format} animate={animate&&!stale} reset={reset}/>;
}
function DurPop({level,text,align,children}:{level:number;text:string;align:'left'|'right';children:ReactNode}){
 return <span className={'dur-pop dur-align-'+align} tabIndex={level>0?0:undefined} role={level>0?'img':undefined} aria-label={level>0?text:undefined}>{children}{level>0&&<><span className={'dur-icon '+(level===2?'dur-red':'dur-yellow')} aria-hidden="true">!</span><span className="dur-popover" role="tooltip" aria-hidden="true">{text}</span></>}</span>;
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
 discovered:{label:'消息发现',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'discovered'),meaning:'首次识别有效候选消息数,本次运行累计'},
 deduped:{label:'去重过滤',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'deduped'),meaning:'JetStream duplicate去重拒绝数,本次运行累计'},
 consumed:{label:'消息消费',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'consumed'),meaning:'消息首次进入消费处理数,重投不重复'},
 published:{label:'发布确认',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'published'),meaning:'双向 JetStream 发布确认数'},
 delivered:{label:'已确认送达',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'delivered'),meaning:'双向实际确认送达数，不含催办'},
 ack:{label:'Broker ACK',source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'ack'),meaning:'双向 broker 消费确认数，不等于会话送达'},
 pending:{label:'待消费',source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'pending'),meaning:'单位：条。JetStream consumer.num_pending，尚未被消费者取出的消息（发往 GPT 与 Muse 两方向之和）。不等于发送失败。'},
 ackPending:{label:'未 ACK',source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'ackPending'),meaning:'单位：条。JetStream consumer.num_ack_pending，已交付给消费者、尚未得到 broker 消费确认的消息。未 ACK 不等于发送失败，也不等于目标 Agent 已确认收到；可能等待空闲/转发、正在确认、重投/未知对账或等待 ACK。broker ACK 与 Agent 会话送达、隔离（Parked）是不同事实。'},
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
 gptConsecFail:{label:'GPT 连续读取失败',source:'communication',read:(s:Snapshot)=>validCount(s.communication?.value?.counts?.gpt?.consecutiveReadFail),meaning:'单位：次。当前连续失败次数，后端在每次真实读取结果上维护：有效成功归 0，真实失败 +1，Busy/未知保持。未产生有效值显示 —，不以 0 冒充。刷新、切项目、开关抽屉不清零。'},
 gptReadFailTotal:{label:'GPT 本次累计读取失败',source:'communication',read:(s:Snapshot)=>validCount(s.communication?.value?.counts?.gpt?.patrolFail),meaning:'单位：次。本次运行（当前 epoch）所有 GPT 真实巡检失败累计，恢复后不减、不跨 epoch 累加。仅 GPT 专属计数，不用双向聚合，缺失不兜底 0。'},
 museConsecFail:{label:'Muse 连续读取失败',source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.muse?.consecutiveReadFail??null,meaning:'后端在每次真实读取结果上维护：有效成功清 0，真实失败 +1，正常 Busy 不变；未知时显示不可得，不以 0 冒充。刷新页面不重置。'},
} satisfies Record<string,MetricDefinition>;
type MetricId=keyof typeof metricDefs;
type SceneId='gpt'|'muse'|'channel'|'heartbeat'|'gpt-line'|'muse-line';
type Selection={kind:'metric';id:MetricId}|{kind:'scene';id:SceneId}|{kind:'overview'}|{kind:'status';id:string};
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
   finally{clearTimeout(deadline);busy=false;schedule(fail?Math.min(30000,5000*2**fail):1000);}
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
 const visible=[...entries].sort((a,b)=>order.indexOf(color(a))-order.indexOf(color(b)));
 const ref=useRef<HTMLDivElement>(null);const [box,setBox]=useState({w:0,h:0});
 useEffect(()=>{const el=ref.current;if(!el)return;const ro=new ResizeObserver(()=>setBox({w:el.clientWidth,h:el.clientHeight}));ro.observe(el);return()=>ro.disconnect();},[]);
 const n=visible.length;let cols=Math.max(1,n),rows=1,best=1e9;
 for(let c=1;c<=Math.max(1,n);c++){const r=Math.ceil(n/c);const bw=box.w?box.w/c:1,bh=box.h?box.h/r:1;const score=Math.abs(Math.log(bw/bh))+(c*r-n)/Math.max(1,n)*0.5;if(score<best){best=score;cols=c;rows=r;}}
 const rec=metrics&&recommended?1:0;
 return <section className="panel tasks-panel"><Name icon="grid" title="任务全貌" action="全部任务" onClick={open}/><div className="row"><span className="big"><Num value={metrics?.completed}/></span><em>/ {metrics?.total??'—'} 项完成</em><b className="push g rate"><Num value={metrics?.completionRate==null?null:metrics.completionRate*100} format={n=>n.toFixed(0)+'%'}/></b></div><div className="matrix" ref={ref} style={{gridTemplateColumns:`repeat(${cols},minmax(0,1fr))`,gridTemplateRows:`repeat(${rows},minmax(0,1fr))`}}>
 {visible.map(t=>{const tip=t.id+' · '+t.title+' · '+state(t.status)+(t.assignee?' · '+t.assignee:'')+(t.prNumber?' · PR #'+t.prNumber:' · 未关联 PR')+(t.branch?' · '+t.branch:'');return <button type="button" key={t.id} data-task-id={t.id} className={'block '+color(t)} title={tip} aria-label={tip} onClick={()=>onTask(t.id)}/>;})}
 {!visible.length&&<span className="matrix-empty muted">{tasks?'暂无任务':'等待项目数据'}</span>}
 </div><div className="row legend"><span><i className="g"/>完成 {metrics?.completed??'—'}</span><span><i className="b"/>进行 {metrics?.inProgress??'—'}</span><span><i className="a"/>推荐 {metrics?rec:'—'}</span><span><i className="dim"/>待办 {metrics?.pending==null?'—':Math.max(0,metrics.pending-rec)}</span></div></section>
}
// §18 first-version collaboration network: prototype robots + Bridge cube, static glow only.
// Bottom metrics and detail hits remain bound to the real snapshot; no per-message animation.
const steps=['会话读取','解析去重','通道排队','PM 转发','送达确认'];
// Single selection rule shared by lane rendering and the
// flow animation trigger: prefer an in-flight message,
// otherwise the latest normal message for the target.
function laneRow(snap:Snapshot|null,t:Target){
 const candidates=snap?.recentCommunications?.filter(r=>r.target===t&&r.kind==='normal').sort((a,b)=>b.atMs-a.atMs)??[];
 return candidates.find(r=>['attempting','waiting','recoverable'].includes(r.state))??candidates[0];
}
function elapsed(ms?:number|null){
 if(ms==null||ms<0||!Number.isFinite(ms))return '—';
 return ms<1000?Math.round(ms)+' ms':ms<60000?(ms/1000).toFixed(1)+' s':blockedText(ms);
}
function Scene({onMessage}:{onMessage:(id:string)=>void}){
 const inspect=useContext(OpenDetail);
 const activate=(id:SceneId)=>()=>inspect({kind:'scene',id});
 const snap=useFactoryStore(s=>s.snapshot), stale=useFactoryStore(s=>s.stale),now=useNow();
 const chan=snap?.channel,chanFresh=!stale&&chan?.state==='fresh';
 const alarms={gpt:backlogAlarm(snap,'gpt',now,chanFresh),muse:backlogAlarm(snap,'muse',now,chanFresh)};
 const live=!stale&&snap?.communication?.state==='fresh';
 const prior=useRef<Record<string,string>>({});
 const [flowing,setFlowing]=useState<Record<string,boolean>>({});
 const flowTimers=useRef<Record<string,ReturnType<typeof setTimeout>>>({});
 const flowAnims=useRef<Animation[]>([]);
 const motion=live&&chanFresh&&snap?.heartbeat?.value?.running&&snap.heartbeat.state==='fresh'&&!heartbeatCountdown(snap.heartbeat,now).overdue;
 // Current-flow light only on a real new message event while
 // motion is live and the page is visible; it stops by itself
 // and never simulates business data.
 useEffect(()=>{
  const stop=()=>{Object.values(flowTimers.current).forEach(clearTimeout);flowTimers.current={};flowAnims.current.forEach(a=>a.cancel());flowAnims.current=[];setFlowing({});};
  const onVis=()=>{if(document.visibilityState!=='visible')stop();};
  document.addEventListener('visibilitychange',onVis);
  if(!motion)stop();
  return ()=>{document.removeEventListener('visibilitychange',onVis);stop();};
 },[motion]);
 useEffect(()=>{
  const next:Record<string,string>={};
  for(const t of ['gpt','muse']){
   const r=laneRow(snap,t as Target);
   if(!motion||!r)continue;
   next[t]=r.id+':'+r.state+':'+r.atMs;
   if(prior.current[t]&&prior.current[t]!==next[t]&&document.visibilityState==='visible'&&!window.matchMedia('(prefers-reduced-motion: reduce)').matches){
    // Flow traverses only arrows before the actual current
    // station (.passed); waiting/exception states never light
    // later nodes. Node glow delay matches segment travel.
    setFlowing(f=>({...f,[t]:true}));
    clearTimeout(flowTimers.current[t]);
    flowTimers.current[t]=setTimeout(()=>setFlowing(f=>({...f,[t]:false})),900);
    document.querySelectorAll('.route-map .'+t+' .station.passed').forEach((el,i)=>{
     const anim=el.animate([{boxShadow:'none'},{boxShadow:'0 0 1em var(--lane)'},{boxShadow:'none'}],{delay:i*130,duration:450});
     anim.onfinish=()=>{flowAnims.current=flowAnims.current.filter(a=>a!==anim);};
     flowAnims.current.push(anim);
    });
   }
  }
  prior.current=next;
 },[snap?.recentCommunications,motion]);
 const colors=['#39ebca','#b39aff'];
 const robot=(n:number)=>{const c=colors[n];return <g transform={`scale(${n?-1:1} 1)`}><ellipse rx="37" ry="10" fill={c} filter="url(#gl)"/><rect x="-27" y="-52" width="54" height="46" rx="20" fill="url(#shell)"/><rect x="-41" y="-46" width="14" height="33" rx="7" fill="url(#shell)" transform="rotate(14 -41 -46)"/><rect x="29" y="-46" width="14" height="33" rx="7" fill="url(#shell)" transform="rotate(-20 29 -46)"/><rect x="-42" y="-109" width="84" height="66" rx="29" fill="url(#shell)"/><rect x="-29" y="-99" width="68" height="45" rx="20" fill="#071a35" stroke="#7391c2" strokeWidth="2"/><path d="M-8 -81V-72M19 -81V-72" stroke={c} strokeWidth="7" strokeLinecap="round"/><rect x="-46" y="-87" width="11" height="26" rx="5" fill={c}/><path d="M-11 -31H13" stroke={c} strokeWidth="6" strokeLinecap="round"/><path d="M-5 -108V-120" stroke="#c9e0ff" strokeWidth="4"/><circle cx="-5" cy="-123" r="6" fill={c}/></g>;};
 function agent(t:Target,n:number){
  const c=snap?.communication?.value?.counts[t],read=live?c?.lastReadState:undefined;
  const status=read==='ok'?'正常':read==='busy'?'执行中':read==='failure'?'读取失败':stale?'过期':'未知';
  return <button className={'endpoint '+(n?'p':'g')} onClick={activate(t)}>
   <svg viewBox="-90 -140 180 186" aria-hidden="true">
    <ellipse cy="13" rx="86" ry="29" fill="currentColor" fillOpacity=".04" stroke="currentColor" strokeOpacity=".4"/>
    <ellipse cy="12" rx="68" ry="21" fill="none" stroke="currentColor"/>
    {robot(n)}
   </svg><strong>{targetName(t)}</strong><span className={'dot '+(read==='failure'?'a':'')}>{status}</span>
   <b>{elapsed(c?.patrolLastMs)}</b><small>最近巡检耗时</small></button>
 }
 function lane(t:Target){
  const rev=t==='gpt',from=rev?'Muse':'GPT',to=targetName(t);
  const row=laneRow(snap,t);
  const pending=chanFresh?chan?.value?.[t]?.pending:null;
  const queued=!!pending&&(!row||row.state==='delivered');
  const active=queued?undefined:row, done=active?.state==='delivered';
  const current=queued?2:!active?-1:done||['recoverable','unknown','parked'].includes(active.state)?4:3;
  const issue=!!active&&exception(active);
  const label=queued?'待消费 '+pending:active?messageState(active):'暂无消息';
  const hist=active?.history??[];
  const attempt=hist.length<20?hist.find(h=>h.state==='attempting'):null;
  const confirm=done&&attempt&&active?elapsed(active.atMs-attempt.atMs):'—';
  const age=queued?elapsed(alarms[t].pending.blockedMs):live&&active&&['waiting','attempting','recoverable'].includes(active.state)?elapsed(now-active.atMs):'—';
  const tone=issue?'bad':queued||active?.state==='waiting'?'a':done?'g':'b';
  return <div className={'lane '+t+' '+(rev?'reverse':'forward')+(flowing[t]?' flowing':'')}>
    <div className="lane-title"><span>{from} → {to}</span>
     <small>{active?'#'+active.id.split(':').pop():''}</small>
     <span className={'push '+tone}>{!live?'快照未更新':label}{done&&confirm!=='—'?' · 确认 '+confirm:age!=='—'?' · '+age:''}</span>
    </div>
    <div className="stations">
     {steps.map((name,i)=>{
      const here=i===current,passed=done||i<Math.min(current,3);
      const duration=here?(done?confirm:age):'—';
      const counts=snap?.communication?.value?.counts?.[t];
      const fallback=[counts?.discovered,counts?.deduped,pending,active?.attempts,null][i];
      const unit=['发现','去重','待取','尝试',''][i];
      const hint=duration!=='—'?(done?'首次尝试至确认':queued?'当前方向待消费无进展时间':'当前状态停留'):i===3?'当前消息尝试次数':i===2?'当前方向待消费':'本次运行方向累计';
      return <button key={name} className={'station '+(here&&!done?tone:passed?'passed':'unseen')}
       onClick={active?()=>onMessage(active.id):i===2?()=>inspect({kind:'metric',id:'pending'}):activate(rev?'muse-line':'gpt-line')}
       title={name+' · '+hint+(here&&active?.reasonCode?' · '+active.reasonCode:'')}>
       <span>{name}</span><b>{duration==='—'&&fallback!=null?<span className="step-count">{unit} <Num value={fallback}/></span>:duration}</b>
       <small>{passed?'✓ 完成':here?label:current<0?'暂无数据':i<current?'待核实':'未到达'}</small>
      </button>
     })}
    </div>
  </div>
 }
 return <section className="panel hero">
  <h2><Icon name="net"/>实时消息链路<small className="muted">方向统计与停留时间 · 点击查看明细</small>
   <small className="push g dot">已完成</small><small className="a dot">等待</small><small className="bad dot">异常</small><small className="muted dot">未到达</small>
   <button className="more" onClick={activate('channel')}>链路详情</button></h2>
  <div className="route-map">
   <svg width="0" height="0" style={{position:'absolute'}} aria-hidden="true"><defs><filter id="gl"><feGaussianBlur stdDeviation="4"/></filter><linearGradient id="shell" x2=".4" y2="1"><stop stopColor="#fff"/><stop offset=".55" stopColor="#cedfff"/><stop offset="1" stopColor="#7193ce"/></linearGradient></defs></svg>
   {agent('gpt',0)}<div className="lanes">{lane('muse')}{lane('gpt')}</div>{agent('muse',1)}
  </div>
 <div className="bottom">{([{id:'pending',name:'待消费',tag:'当前',g:chan?.value?.gpt?.pending,m:chan?.value?.muse?.pending},{id:'failed',name:'转发失败',tag:'累计',g:snap?.communication?.value?.counts?.gpt?.failed,m:snap?.communication?.value?.counts?.muse?.failed},{id:'ackPending',name:'未 ACK',tag:'当前',g:chan?.value?.gpt?.ackPending,m:chan?.value?.muse?.ackPending},{id:'delivered',name:'已送达',tag:'累计',g:snap?.communication?.value?.counts?.gpt?.delivered,m:snap?.communication?.value?.counts?.muse?.delivered}] as const).map(x=><button key={x.id} onClick={()=>inspect({kind:'metric',id:x.id})} title={x.name+' G=发往GPT M=发往Muse '+x.tag}><em>{x.name} <small>{x.tag}</small></em><b className={'bottom-small'+(x.id==='failed'&&((x.g??0)+(x.m??0))?' a':'')}>{(x.id==='pending'||x.id==='ackPending')?<><DurPop align="left" level={chanFresh?alarms.gpt[x.id==='pending'?'pending':'ack'].level:0} text={'GPT '+x.name+' '+blockedText(alarms.gpt[x.id==='pending'?'pending':'ack'].blockedMs)}><span>G<Num value={x.g??null}/></span></DurPop> / <DurPop align="right" level={chanFresh?alarms.muse[x.id==='pending'?'pending':'ack'].level:0} text={'Muse '+x.name+' '+blockedText(alarms.muse[x.id==='pending'?'pending':'ack'].blockedMs)}><span>M<Num value={x.m??null}/></span></DurPop></>:<>G<Num value={x.g??null}/> / M<Num value={x.m??null}/></>}</b></button>)}</div></section>;
}
// 0118 ten-item resident status bar: PM three prominent, seven
// compact; colour always paired with text; click opens the
// existing drawer. Mapping lives in lib/status.ts (pure).
function statusItems(snap:Snapshot|null,stale:boolean,now:number):StatusItem[]{
 if(!snap)return deriveStatuses({stale:true,now,forwardLevel:0});
 const chanFresh=!stale&&snap.channel?.state==='fresh';
 const levels=(['gpt','muse'] as const).flatMap(t=>{
  const a=backlogAlarm(snap,t,now,chanFresh);
  return [a.pending.level,a.ack.level];});
 const forwardLevel=Math.max(...levels) as 0|1|2;
 return deriveStatuses({stale,now,forwardLevel,
  heartbeat:snap.heartbeat,channel:snap.channel,patrol:snap.patrol,
  communication:snap.communication,shell:snap.shell,nudge:snap.nudge,
  recovery:snap.recovery,taskMetrics:snap.taskMetrics,
  generatedAtMs:snap.generatedAtMs});
}
function StatusBar(){
 const snap=useFactoryStore(s=>s.snapshot),stale=useFactoryStore(s=>s.stale);
 const [busy,setBusy]=useState(false),busyRef=useRef(false),[err,setErr]=useState(''),[local,setLocal]=useState<{v:string,at:number}|null>(null);
 const effective=(local&&snap&&snap.generatedAtMs<=local.at)?local.v:snap?.collaboration?.effective;
 const stopped=effective==='stopped',stopping=effective==='stopping',unknown=!snap?.collaboration||!['running','stopping','stopped'].includes(effective??'');const [recoverAt,setRecoverAt]=useState(0);const recovering=recoverAt>0&&(!snap||snap.generatedAtMs<=recoverAt);
 const toggle=async()=>{
  if(busyRef.current||busy||unknown||stopping||stale||recovering)return;busyRef.current=true;setBusy(true);setErr('');
  try{
   const r=await fetch('/api/factory/collaboration',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:stopped?'start':'stop'}),cache:'no-store'});
   const data=await r.json().catch(()=>null);
   if(!r.ok||!data?.effective)throw new Error('切换失败 '+(data?.error??r.status));
   setLocal({v:data.effective,at:Date.now()});
  }catch(e){setErr(e instanceof Error?e.message:'切换失败');setLocal(null);setRecoverAt(snap?.generatedAtMs??0);}
  finally{busyRef.current=false;setBusy(false);}
 };
 const inspect=useContext(OpenDetail),now=useNow();
 const rawItems=statusItems(snap,stale,now);
 const items=(stopped||stopping)?rawItems.map((it,i)=>i<3?{...it,label:stopping?'停止中':'已停止',tone:'unknown' as const}:it):rawItems;
 return <nav className="status-bar" aria-label="核心功能运行状态">
  {items.map((it,i)=><button key={it.id} type="button"
   className={'status-item tone-'+it.tone+(i<3?' status-pm':'')}
   title={it.name+' · '+it.label+' · '+it.detail}
   aria-label={it.name+' '+it.label+'，'+it.detail}
   onClick={()=>inspect({kind:'status',id:it.id})}>
   <span className="status-dot" aria-hidden="true"/>
   <span className="status-name">{it.name}</span>
   <span className="status-label">{it.label}</span>
  </button>)}
  <button type="button" className="collab-toggle" role="switch" aria-checked={!unknown&&!stopped} disabled={busy||stopping||unknown||stale||recovering}
   title={err||(stopped?'启动 Agent 协作':'停止 Agent 协作')} onClick={toggle}>
   <span>{busy?'切换中':recovering?'恢复状态中':unknown?'协作未知':stopped?'协作已停止':stopping?'停止中':'协作运行中'}{err?' · '+err:''}</span>
   <span className={'collab-switch '+(unknown?'is-unknown':stopped?'is-off':'is-on')} aria-hidden="true"><i>{unknown?'?':stopped?'✕':'✓'}</i><em/></span>
  </button>
 </nav>;
}
function Current({onOpen,selected}:{onOpen:(id:string)=>void;selected:string}){
 const activeTask=useFactoryStore(s=>s.snapshot?.activeTask),legacy=useFactoryStore(s=>s.snapshot?.currentTask),generated=useFactoryStore(s=>s.snapshot?.generatedAtMs),projects=useFactoryStore(s=>s.snapshot?.projects),projectId=useFactoryStore(s=>s.snapshot?.selectedProjectId);
 const d=activeTask===undefined?(!selected&&legacy?.status==='InProgress'?legacy:undefined):(activeTask??undefined);
 const checks=d?.checks;
 const counts=(kind:string)=>{const a=checks?.filter(c=>c.kind===kind);return a?.length?{yes:a.filter(c=>c.result==='Pass').length,total:a.length}:null;};
 const dor=counts('DoR'),dod=counts('DoD'),elapsed=d&&generated?Math.max(0,Math.floor((generated-Date.parse(d.createdAt))/1000)):NaN;
 const duration=Number.isFinite(elapsed)?[Math.floor(elapsed/3600),Math.floor(elapsed/60)%60,elapsed%60].map(n=>String(n).padStart(2,'0')).join(':'):'—';
 return <section className="panel current-panel"><Name icon="target" title="当前任务" action={d?'详情':undefined} onClick={()=>d&&onOpen(d.id)}/>{d?<div className="spread"><div className="pair"><small title={d.id}>{d.id}</small><span className="tag">{state(d.status)}</span></div><button className="task" title={d.title} onClick={()=>onOpen(d.id)}>{d.title}</button><div className="pair"><em>{d.assignee??'未指派'}</em><span>创建至今 <span className="nowrap">{duration}</span></span></div><div className="pair"><span>{d.prNumber?(prUrl(projects?.find(x=>x.id===projectId)?.repository,d.prNumber)?<a href={prUrl(projects?.find(x=>x.id===projectId)?.repository,d.prNumber)!} target="_blank" rel="noreferrer noopener">PR #{d.prNumber}</a>:'PR #'+d.prNumber):'未关联 PR'}</span><span>{d.branch??'未关联分支'}</span></div><div className="pair"><span>DoR　{dor?dor.yes+' / '+dor.total:'—'}</span><span>DoD　{dod?dod.yes+' / '+dod.total:'—'}</span></div><div className="track" aria-label={dod?'DoD通过比例':'DoD未定义'}>{dod&&<i className="b" style={{width:percent(dod.yes/dod.total*100)+'%'}}/>}</div></div>:<div className="spread"><p className="muted">{activeTask===undefined&&selected?'当前任务不可得（后端未提供 activeTask）':'无当前进行中任务或数据未取得'}</p></div>}</section>
}
function sum(c:Record<string,Counts>|undefined,key:keyof Counts){const a=c?.gpt?.[key],b=c?.muse?.[key];return typeof a==='number'&&typeof b==='number'?a+b:null;}
function Communication({open}:{open:()=>void}){
 const snap=useFactoryStore(s=>s.snapshot), stale=useFactoryStore(s=>s.stale),inspect=useContext(OpenDetail);
 const counts=snap?.communication?.value?.counts;
 const clock=useNow();
 const observed=(['gpt','muse'] as const).map(t=>backlogAlarm(snap,t,clock,!stale&&snap?.channel?.state==='fresh').pending.blockedMs);
 const longest=Math.max(...observed.map(ms=>ms??-1));
 const stats=[['delivered','送达 GPT',counts?.gpt?.delivered,'g'],['delivered','送达 Muse',counts?.muse?.delivered,'p'],
  ['pending','待消费',useMetric('pending'),''],['ackPending','未 ACK',useMetric('ackPending'),'']] as const;
 return <section className="panel communication-panel"><Name icon="wave" title="通信指标" action={stale?'数据过期':longest>=0?'待消费无进展 '+blockedText(longest):'本次运行'} onClick={open}/>
  <div className="compact-counts">{stats.map(([id,label,value,color])=><button key={label} onClick={()=>inspect({kind:'metric',id})}><small>{label}</small><b className={color||(value?'a':'')}><Num value={value}/></b></button>)}</div>
 </section>
}
function Runtime({open}:{open:()=>void}){
 const hb=useFactoryStore(s=>s.snapshot?.heartbeat),now=useNow(),sys=useFactoryStore(s=>s.snapshot?.system),comm=useFactoryStore(s=>s.snapshot?.communication),stale=useFactoryStore(s=>s.stale);
 const agents=useFactoryStore(s=>s.snapshot?.agents);
 const last=agents?.value?.gpt?.lastObservedMs,other=agents?.value?.muse?.lastObservedMs;
 const lastRead=!stale&&agents?.state==='fresh'&&last&&other?relText(Math.min(last,other),now):'—';
 const gptCounts=comm?.value?.counts?.gpt;
 const consecStale=stale||comm?.state!=='fresh';
 const consecNote=readStateNote(gptCounts?.lastReadState,consecStale,comm?.state);
 const cpu=useMetric('cpu'),mem=useMetric('memory'),gptConsec=useMetric('gptConsecFail'),inspect=useContext(OpenDetail);
 return <section className="panel runtime-panel"><Name icon="cpu" title="运行与系统" action={'最近巡检 '+lastRead} onClick={open}/><div className="spread">{([{id:'cpu',label:'CPU',value:cpu,c:'b'},{id:'memory',label:'内存',value:mem,c:'p'}] as const).map(x=><button key={x.id} className="meter" onClick={()=>inspect({kind:'metric',id:x.id})}><span>{x.label}</span><div className="track">{x.value!==null&&<i className={x.c} style={{width:percent(x.value)+'%'}}/>}</div><b><Num value={x.value} format={fmt} animate={sys?.state==='fresh'}/></b></button>)}<div className="pair readfail-row"><button onClick={()=>inspect({kind:'metric',id:'gptConsecFail'})} title={consecNote}>GPT 连续读取失败　<Num value={gptConsec}/></button>
 <button onClick={()=>inspect({kind:'scene',id:'heartbeat'})}>心跳　{(()=>{const h=heartbeatCountdown(stale?undefined:hb,now);return <span className={h.overdue||h.secs==null?"r":"g"}>{h.secs==null?'—':h.overdue?'过期':h.secs+' s'}</span>})()}</button></div>
 </div></section>
}
type Recent=Snapshot['recentCommunications'][number];
type Filter='all'|'gpt-muse'|'muse-gpt'|'exception';
const messageDirection=(r:Recent):[string,string]=>[r.kind==='nudge'?'PM':r.target==='gpt'?'Muse':r.target==='muse'?'GPT':'未知',r.target==='gpt'?'GPT':r.target==='muse'?'Muse':'未知'];
const messageState=(r:Recent)=>state(r.state),exception=(r:Recent)=>/unknown|parked|fail/i.test(r.state);
function MessageDirection({row}:{row:Recent}){const [from,to]=messageDirection(row);const cls=(n:string)=>n==='GPT'?'g':n==='Muse'?'p':'a';return <span className="row direction"><b className={cls(from)}>{from}</b><em>→</em><b className={cls(to)}>{to}</b></span>}
function MessageStatus({row}:{row:Recent}){return <span className={'dot '+(row.state.toLowerCase()==='delivered'?'g':exception(row)?'bad':row.state==='waiting'?'a':'muted')}>{messageState(row)}</span>}
function RecentCommunications({open,onMessage,onTask}:{open:()=>void;onMessage:(id:string)=>void;onTask:(id:string)=>void}){
 const recent=useFactoryStore(s=>s.snapshot?.recentCommunications),stale=useFactoryStore(s=>s.stale);
 const taskItems=useFactoryStore(s=>s.snapshot?.tasks?.items);
 const [filter,setFilter]=useState<Filter>('all');
 const rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs).filter(r=>filter==='all'||filter==='exception'&&exception(r)||filter==='gpt-muse'&&r.kind!=='nudge'&&r.target==='muse'||filter==='muse-gpt'&&r.kind!=='nudge'&&r.target==='gpt').slice(0,4);
 return <section className="panel log"><h2><Icon name="chat"/>实时通信<div className="tabs" aria-label="通信筛选">{([{id:'all',label:'全部'},{id:'gpt-muse',label:'GPT → Muse'},{id:'muse-gpt',label:'Muse → GPT'},{id:'exception',label:'异常'}] as const).map(f=><button className={filter===f.id?'active':''} key={f.id} aria-pressed={filter===f.id} onClick={()=>setFilter(f.id)}>{f.label}</button>)}</div>{stale&&<small className="a">过期</small>}<button className="more" onClick={open}>全部记录</button></h2><div className="entry head"><span>时间</span><span>通信方向</span><span>消息摘要</span><span>关联任务</span><span>送达状态</span><span/></div><div className="message-rows">{rows.map(r=><button key={r.id} className="entry" onClick={()=>onMessage(r.id)}><span className="muted">{new Date(r.atMs).toLocaleTimeString('zh-CN',{hour12:false})}</span><MessageDirection row={r}/>{(()=>{const t=r.taskId?taskItems?.find(x=>x.id===r.taskId):undefined;const label=t?t.id.replace('BRIDGE-2-','')+(t.prNumber?' · PR'+t.prNumber:''):'—';return <><span title={r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')}>{r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</span><span className="muted" onClick={t?(e)=>{e.stopPropagation();onTask(t.id);}:undefined}>{label}</span></>;})()}<MessageStatus row={r}/><span className="arrow">›</span></button>)}{!rows.length&&<div className="empty-row muted">{recent?'当前筛选暂无通信记录':'通信数据未取得'}</div>}</div></section>
}
const sceneNames:Record<SceneId,string>={gpt:'GPT 角色',muse:'Muse 角色',channel:'Message Channel',heartbeat:'Heartbeat','gpt-line':'GPT 侧通信线路','muse-line':'Muse 侧通信线路'};
const timeText=(ms?:number|null)=>typeof ms==='number'&&Number.isFinite(ms)?new Date(ms).toLocaleString():'—';
const shown=(x:unknown)=>typeof x==='number'&&Number.isFinite(x)?String(x):typeof x==='boolean'?(x?'是':'否'):'—';
function SampleFact({name,sample,stale}:{name:string;sample?:{state:string;source:string;sampledAtMs:number|null};stale:boolean}){
 return <p className="muted">{name} · {state(stale&&sample?.state==='fresh'?'stale':sample?.state)} · 来源 {sample?.source??'—'} · 采样 {timeText(sample?.sampledAtMs)}</p>;
}
function eventMatches(e:Event,selection:Selection){
 if(selection.kind==='overview')return true;
 if(selection.kind==='status'){
  const id=selection.id;
  if(id==='heartbeat')return e.kind==='heartbeat';
  if(id==='nudge')return e.kind.startsWith('nudge_');
  if(id==='patrol')return e.kind.startsWith('patrol_');
  if(id==='gpt'||id==='muse')return e.target===id||e.source===id;
  if(id==='channel'||id==='forward')
   return ['published','publish_fail','ack','channel_ok','channel_fail','attempt','delivered','failed','unknown','parked'].includes(e.kind);
  if(id==='recovery')
   return ['unknown','parked','nudge_unknown','nudge_parked','patrol_fail','publish_fail','capture_unknown','capture_gap','capture_recovered','capture_aligned'].includes(e.kind);
  return false;
 }
 if(selection.kind==='metric'){
  if(selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal')return isGptReadFailEvent(e);
  const def:MetricDefinition=metricDefs[selection.id];
  if(def.source==='patrol')return e.kind.startsWith('patrol_')&&(selection.id!=='gptPatrol'||e.target==='gpt')&&(selection.id!=='musePatrol'||e.target==='muse')&&(selection.id!=='patrolOk'||e.kind==='patrol_ok')&&(selection.id!=='patrolFail'||e.kind==='patrol_fail')&&(selection.id!=='museConsecFail'||(e.target==='muse'&&e.kind==='patrol_fail'));
  if(def.source==='channel')return ['published','publish_fail','ack','channel_ok','channel_fail'].includes(e.kind);
  if(def.source==='communication')return e.kind===({published:'published',delivered:'delivered',ack:'ack',failed:'failed',unknown:'unknown',parked:'parked',nudgeDelivered:'nudge_delivered',discovered:'discovered',deduped:'deduped',consumed:'consumed',gptConsecFail:'patrol_fail',gptReadFailTotal:'patrol_fail'} as Partial<Record<MetricId,string>>)[selection.id];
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
 const matched=snap.events.filter(e=>eventMatches(e,selection));
 const events=selection.kind==='metric'&&(selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal')?newestFirst(matched):matched;
 let facts;
 if(selection.kind==='metric'){
  const def:MetricDefinition=metricDefs[selection.id],v=metricValue(snap,def);
  const sample=def.source==='taskMetrics'?{state:snap.taskMetrics?'fresh':'unavailable',source:'snapshot.taskMetrics · 项目任务投影',sampledAtMs:snap.taskMetrics?snap.generatedAtMs:null}:snap[def.source];
  const queue=(selection.id==='pending'||selection.id==='ackPending')?selection.id:null;
  // Unified freshness for every drawer entry (pending/ack/failed/
  // consec): channel sample state + global stale. Never infer
  // fresh from queueStale being null on non-queue entries.
  const chanStale=stale||snap.channel?.state!=='fresh';
  const patrolStale=stale||snap.patrol?.state!=='fresh';
  const queueStale=queue&&chanStale;
  const alarmNow=Date.now();
  const flowFacts=(['discovered','deduped','published','consumed'] as string[]).includes(selection.id)?<>{(['gpt','muse'] as const).map(t=>{const c=snap.communication.value?.counts?.[t];return <p key={t}>发往 {targetName(t)}：发现 {shown(c?.discovered)} · 去重 {shown(c?.deduped)} · 入队 {shown(c?.published)} · 消费 {shown(c?.consumed)} · 尝试 {shown(c?.attempts)} · 发布失败 {shown(c?.publishFail)} · 状态 {c?.lastReadState??'未知'}</p>;})}</>:null;
  const alarmFacts=(queue||selection.id==='failed'||selection.id==='museConsecFail')?<>
   {(['gpt','muse'] as const).map(t=>{const a=backlogAlarm(snap,t,alarmNow,!chanStale),c=snap.communication.value?.counts?.[t],ag=snap.agents.value?.[t],q=snap.channel.value?.[t],p=snap.patrol.value?.[t];return <p key={t}>发往 {targetName(t)}：待消费 {q?.pending??'不可得'} 条 · 分级 {chanStale?'过期/不可得（最后采样 '+pendingLevelText(pendingLevel(q?.pending))+'）':pendingLevelText(pendingLevel(q?.pending))} · 待消费无进展 {blockedText(a.pending.blockedMs)} · 时长告警 {a.pending.level===2?'红色（≥60秒）':a.pending.level===1?'黄色（≥30秒）':'无'} · 未 ACK {q?.ackPending??'不可得'} 条（独立） · 未ACK无进展 {blockedText(a.ack.blockedMs)} · 未ACK时长告警 {a.ack.level===2?'红色（≥60秒）':a.ack.level===1?'黄色（≥30秒）':'无'} · 连续读取失败 {p?.consecutiveReadFail??'不可得'}{patrolStale?'（巡检数据过期/不可得，最后采样）':p?.lastReadState==='unknown'?'（当前读取未知，保留上次计数，未新增）':p?.lastReadState==='busy'?'（当前 Busy，未新增）':''} · 最近读取失败 {p?.lastReadFailReason??'—'}{p?.lastReadFailAtMs?'（'+relText(p.lastReadFailAtMs,alarmNow)+'）':''} · 最近巡检成功 {ag?.lastObservedMs?relText(ag.lastObservedMs,alarmNow):'不可得'} · 队头 seq 快照不可得 · 转发失败 {shown(c?.failed)} · Unknown {shown(c?.unknown)} · Parked {shown(c?.parked)} · 读取有效 {shown(ag?.agentValid)} · 通道正常 {shown(q?.channelOk)} · 发现 {shown(c?.discovered)} · 去重 {shown(c?.deduped)} · 入队 {shown(c?.published)} · 消费 {shown(c?.consumed)} · 巡检耗时 {p?.patrolLastMs!=null?p.patrolLastMs+'ms':'未知'}</p>;})}
   <p>批量恢复指导：确认通信已恢复后，一次性全批受控消费并归档确认的历史积压批次（勿误清新增消息、勿逐条重放过期指令），再按每个目标发送一条汇总（注明积压起止时间、数量、关键事项，由 Agent 自行判断有效性）。11+ 阈值超限时自动处理未可用（0117 未实现），按此人工流程处理。未 ACK 独立应对：等待 broker ACK/对账，Unknown 不盲目重发，不与待消费批次混清。仍阻塞时查 backend.log 的 deliver/nudge Waiting reason 与 ax_exit12 诊断；恢复服务只走正式入口。</p>
  </>:null;
  const isReadFail=selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal';
  const gc=snap.communication.value?.counts?.gpt,pg=snap.patrol.value?.gpt,ga=snap.agents.value?.gpt;
  const consecV=metricValue(snap,metricDefs.gptConsecFail),totalV=metricValue(snap,metricDefs.gptReadFailTotal);
  const commStale=stale||snap.communication?.state!=='fresh';
  const readFailFacts=isReadFail?<>
   <p>GPT 连续读取失败 <span>{consecV==null?'—':consecV}</span> 次 · 本次累计 <span>{totalV==null?'—':totalV}</span> 次{snap.communication?.state==='off'?'（样本已关闭 off，不代表当前正常）':snap.communication?.state==='unavailable'?'（样本不可得 unavailable，不代表当前正常）':commStale?'（过期，最后采样，不代表当前正常）':''}</p>
   <p>恢复规则：有效成功连续值归 0、累计保持；Busy/未知两值保持；累计不跨 epoch。转发失败为独立指标，不相加替代。</p>
   <p>当前读取：{readStateNote(gc?.lastReadState,commStale,snap.communication?.state)} · lastReadState {gc?.lastReadState??'不可得'} · lastReadReason {gc?.lastReadReason??'不可得'} · 读取有效 {shown(ga?.agentValid??gc?.agentValid)} · 最近观测 {timeText(ga?.lastObservedMs??gc?.lastObservedMs)}</p>
   <p>最近一次失败：{gc?.lastReadFailReason??'不可得'} · {gc?.lastReadFailAtMs?timeText(gc.lastReadFailAtMs):'不可得'}{gc?.lastReadFailAtMs?(isRecovered(snap.communication?.state,stale,gc?.lastReadState,consecV)?'（历史记录，当前已恢复）':'（'+recoveryNote(snap.communication?.state,stale,gc?.lastReadState,consecV)+'）'):''}</p>
   <p>计数样本：communication · {state(snap.communication?.state==='off'||snap.communication?.state==='unavailable'?snap.communication.state:commStale?'stale':snap.communication.state)} · 采样 {timeText(snap.communication.sampledAtMs)} · epoch {snap.epoch} · 运行开始 {timeText(snap.communication.value?.sinceStartedAtMs)}</p>
   {(pg&&(validCount(pg.consecutiveReadFail)!==consecV||validCount(pg.patrolFail)!==totalV))&&<p className="a">巡检样本计数与通信样本不一致，按 communication 展示，不拼接不同轮次。</p>}
   <p className="muted">只读查看：打开本抽屉不触发 fetch 消费、ACK、发送、清理或任务修改。采样时间不是失败时间。</p>
  </>:null;
  facts=<article><h3>{def.label}</h3><p className="num">{v==null?'—':def.format?def.format(v):v.toLocaleString()}</p><p>{def.meaning}</p>{readFailFacts}
  {queue&&<>{queueStale&&<p className="a">数据已过期，以下为最后采样值，不代表当前队列状态；当前队列状态不可知。</p>}
  {(['gpt','muse'] as const).map(t=>{const n=snap.channel.value?.[t]?.[queue];return <p key={t}>发往 {t==='gpt'?'GPT':'Muse'}：{typeof n==='number'?n+' 条'+(queueStale?'（最后采样）':''):'不可得'}</p>;})}
  <p>{v==null?(queueStale?'最后采样计数不可得，当前队列状态不可知，具体记录不可得。':'当前计数不可得，具体记录不可得。'):v===0?(queueStale?'最后采样为 0 条'+def.label+'，不代表当前队列为空。':'当前无'+def.label+'消息。'):(queueStale?'最后采样为 ':'有 ')+v+' 条'+def.label+'，具体记录不可得：现有快照仅提供分方向聚合计数，无可靠消息 ID、摘要、状态/原因、等待时长与任务/PR 关联，不以最近通信或任意消息冒充。'}</p>
  <p className="muted">只读查看：打开本抽屉不会 fetch、ACK、重发或改变队列。</p></>}
  {flowFacts}{alarmFacts}<SampleFact name="指标" sample={sample} stale={stale}/></article>;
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
 }else if(selection.kind==='status'){
  const it=statusItems(snap,stale,Date.now())
   .find(x=>x.id===selection.id);
  const sampleFor:Record<string,{name:string;sample?:{state:string;source:string;sampledAtMs:number|null}}>={
   patrol:{name:'巡检',sample:snap.patrol},
   forward:{name:'消息通道',sample:snap.channel},
   nudge:{name:'催办',sample:snap.nudge},
   heartbeat:{name:'Heartbeat',sample:snap.heartbeat},
   channel:{name:'消息通道',sample:snap.channel},
   gpt:{name:'Agent',sample:snap.agents},
   muse:{name:'Agent',sample:snap.agents},
   shell:{name:'Shell',sample:snap.shell},
   tasks:{name:'任务投影',sample:{state:snap.taskMetrics?'fresh':'unavailable',source:'snapshot.taskMetrics',sampledAtMs:snap.taskMetrics?snap.generatedAtMs:null}},
   recovery:{name:'异常恢复',sample:snap.recovery}};
  const sf=sampleFor[selection.id];
  const n=snap.nudge?.value,r=snap.recovery?.value,sh=snap.shell?.value;
  facts=<article><h3>{it?.name??selection.id}</h3>
   <p>当前状态：{it?.label??'未知'} · {it?.detail??'不可得'}</p>
   {selection.id==='nudge'&&<p>等待对象 {n?.awaiting??'无'} · 阶段 {n?.stage??'不可得'} · 资格 {n?.eligibility??'不可得'} · 空闲起点 {timeText(n?.idleSinceMs)} · 最近结果 {n?.lastOutcome??'无'}（{timeText(n?.lastOutcomeAtMs)}） · 失败原因 {n?.lastReason??'—'} · 停催原因 {n?.stopReason??'—'} · 连续失败 {n?.consecutiveFailures??'不可得'} · 累计尝试 {shown(snap.communication.value?.nudgeAttempts)} · 累计送达 {shown(snap.communication.value?.nudgeDelivered)}</p>}
   {selection.id==='recovery'&&<><p>未闭环异常 {r?.unclosed?.length??'不可得'} 项{r?.unclosed?.length?'：'+r.unclosed.join('；'):''}</p><p>恢复中 {r?.recovering===true?'是':r?.recovering===false?'否':'恢复状态未知'} · 最近恢复 {r?.lastClearedKind==='recovered'?(r?.lastRecoveredKey??'无记录'):'无恢复成功记录'} · 最近处置 {r?.lastClearedKey??'无记录'}（{r?.lastClearedKind??'未知'}，{timeText(r?.lastClearedAtMs)}）</p></>}
   {selection.id==='shell'&&<p>工具可用 {sh?.tools?.filter(t=>t.available).length??'不可得'}/{sh?.tools?.length??'不可得'} · 数据库历史累计 成功 {shown(sh?.succeeded)} · 失败 {shown(sh?.failed)} · 最近耗时 {sh?.latest?.durationMs!=null?sh.latest.durationMs+'ms':'未知'} · 运行中 {shown(sh?.running)} · 在途 {shown(sh?.inFlight)} · 最近执行 {sh?.latest?.status??'无'}（退出码 {shown(sh?.latest?.exitCode)}，{sh?.latest?.finishedAt??'—'}）。单条命令失败不等于执行器故障；不展示命令与输出。</p>}
   {(selection.id==='forward'||selection.id==='channel')&&<p>通道判连接可用，转发判消费/送达/ACK 推进（30 秒黄色、60 秒红色无进展）；队头 seq 快照不可得，显示为消息等待处理。</p>}
   {sf&&<SampleFact name={sf.name} sample={sf.sample} stale={stale}/>}
   <p className="muted">只读查看：打开本抽屉不触发巡检、催办、发送、ACK 或恢复动作。</p>
  </article>;
 }else{
  facts=<><h3>通信指标</h3><div className="metrics">{(['discovered','deduped','published','consumed','delivered','ack','pending','ackPending','failed','unknown','parked','nudgeDelivered'] as const).map(id=><Metric key={id} id={id}/>)}</div><h3>巡检与资源</h3><div className="metrics">{(['cpu','memory','gptPatrol','musePatrol','patrolOk','patrolFail','gptConsecFail','gptReadFailTotal','museConsecFail'] as const).map(id=><Metric key={id} id={id}/>)}</div>{(['heartbeat','agents','patrol','channel','communication','system','shell','skill','knowledge'] as const).map(k=><SampleFact key={k} name={k} sample={snap[k]} stale={stale}/>)}</>;
 }
 return <>{facts}<h3>本批相关增量事件</h3>{events.length?events.map(e=><article key={e.seq}><strong>{e.seq} · {e.kind}</strong><p>{e.source} → {e.target??'—'}</p><small>{timeText(e.atMs)} · {e.correlationId??'—'} · {e.reasonCode??'—'}</small></article>):<p>{selection.kind==='metric'&&(selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal')?'近期记录不可得 / 不完整：当前 epoch 已取得事件中无 GPT 读取失败记录，累计数可大于列表条数。':'本批无相关增量事件'}</p>}{snap.cursorGap&&<p>事件游标断档，此处不是完整历史。</p>}</>;
}
function buildInitPrompt(role:string,p:{name:string;repository?:string;root?:string}|undefined,project:string){
 if(!project||!p||!p.repository)return '关键项目定位缺失：请先选择已登记且含仓库地址的项目，再生成初始化提示词。';
 return ['INIT：你是本项目的 '+role+' 协作Agent；项目名称 '+p.name+'，正式项目ID '+project+'，项目仓库 '+(p.repository||'请查证')+'，开发分支请从项目规则/实际checkout核实。'+(role==='Muse'&&p.root?'本机已登记项目root：'+p.root+'（仅按用户许可使用）。':'')+'单GPT与单Muse主会话。按项目AGENTS.md、最新用户裁决确认各自角色（GPT偏需求/设计/审查裁决；Muse偏实现/测试/本地工具/部署；具体权限由项目定义）。',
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

// Safe Markdown subset: React text nodes only (no innerHTML). Supports
// headings, lists, blockquote, fenced/inline code, bold, http(s) links.
function mdInline(text:string,key:string){
 const parts=text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https?:\/\/[^)\s]+\))/g);
 return parts.map((part,i)=>{
  if(part.startsWith('**')&&part.endsWith('**'))return <strong key={key+i}>{part.slice(2,-2)}</strong>;
  if(part.startsWith('`')&&part.endsWith('`'))return <code key={key+i}>{part.slice(1,-1)}</code>;
  const link=part.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
  if(link)return <a key={key+i} href={link[2]} target="_blank" rel="noreferrer noopener">{link[1]}</a>;
  return part;
 });
}
function Markdown({text}:{text?:string}){
 if(!text?.trim())return <p className="muted">未登记</p>;
 const lines=text.replace(/\r\n?/g,'\n').split('\n'),out:ReactNode[]=[];
 let i=0,k=0;
 while(i<lines.length){
  const line=lines[i];
  if(!line.trim()){i++;continue;}
  const fence=line.match(/^\s*```/);
  if(fence){const buf:string[]=[];i++;
   while(i<lines.length&&!/^\s*```\s*$/.test(lines[i]))buf.push(lines[i++]);
   if(i<lines.length)i++;
   out.push(<pre key={k++}><code>{buf.join('\n')}</code></pre>);continue;}
  const h=line.match(/^(#{1,6})\s+(.*)$/);
  if(h){out.push(h[1].length<=2?<h4 key={k}>{mdInline(h[2],'h'+k)}</h4>:<h5 key={k}>{mdInline(h[2],'h'+k)}</h5>);k++;i++;continue;}
  if(/^\s*[-*]\s+/.test(line)){const items:string[]=[];
   while(i<lines.length&&/^\s*[-*]\s+/.test(lines[i]))items.push(lines[i++].replace(/^\s*[-*]\s+/,''));
   out.push(<ul key={k}>{items.map((t,j)=><li key={j}>{mdInline(t,'u'+k+'-'+j)}</li>)}</ul>);k++;continue;}
  if(/^\s*\d+[.)]\s+/.test(line)){const items:string[]=[];
   while(i<lines.length&&/^\s*\d+[.)]\s+/.test(lines[i]))items.push(lines[i++].replace(/^\s*\d+[.)]\s+/,'')); 
   out.push(<ol key={k}>{items.map((t,j)=><li key={j}>{mdInline(t,'o'+k+'-'+j)}</li>)}</ol>);k++;continue;}
  if(line.startsWith('>')){const buf:string[]=[];
   while(i<lines.length&&lines[i].startsWith('>'))buf.push(lines[i++].replace(/^>\s?/,''));
   out.push(<blockquote key={k}>{mdInline(buf.join(' '),'q'+k)}</blockquote>);k++;continue;}
  const buf=[line];i++;
  while(i<lines.length&&lines[i].trim()&&!/^(#{1,6})\s+/.test(lines[i])&&!/^\s*```/.test(lines[i])&&!/^\s*[-*]\s+/.test(lines[i])&&!/^\s*\d+[.)]\s+/.test(lines[i])&&!lines[i].startsWith('>'))buf.push(lines[i++]);
  out.push(<p key={k}>{buf.map((l,j)=><span key={j}>{mdInline(l,'p'+k+'-'+j)}{j<buf.length-1&&<br/>}</span>)}</p>);k++;
 }
 return <div className="md">{out}</div>;
}
// PR link only from real project.repository + prNumber; strict GitHub
// owner/repo validation, otherwise null (plain text, never guessed).
function prUrl(repository:string|undefined,prNumber:number|undefined){
 if(!repository||!prNumber||!Number.isSafeInteger(prNumber)||prNumber<=0)return null;
 const m=repository.trim().match(/^(?:https:\/\/github\.com\/|git@github\.com:|ssh:\/\/git@github\.com\/)?([A-Za-z0-9][A-Za-z0-9-]*\/[A-Za-z0-9._-]+?)(?:\.git)?\/?$/);
 return m?'https://github.com/'+m[1]+'/pull/'+prNumber:null;
}
function durationText(ms:number){
 if(!Number.isFinite(ms)||ms<0)return '—';
 const sec=Math.floor(ms/1000),d=Math.floor(sec/86400),h=Math.floor(sec%86400/3600),min=Math.floor(sec%3600/60),s2=sec%60;
 return [d?d+'天':'',h?h+'小时':'',min?min+'分':'',(!d&&!h)?s2+'秒':''].filter(Boolean).join(' ')||'0秒';
}
function TaskDrawer({d,repository,generatedAtMs,openTasks}:{d:NonNullable<Snapshot['currentTask']>;repository?:string;generatedAtMs?:number;openTasks:()=>void}){
 const checks=d.checks??[];
 const section=(kind:string)=>{const rows=checks.filter(c=>c.kind===kind);
  const pass=rows.filter(c=>c.result==='Pass').length;
  return <section className="drawer-section"><div className="pair"><h4>{kind}</h4><span>{pass}/{rows.length} Pass</span></div><div className="track" aria-label={kind+' 通过比例'}>{rows.length>0&&<i style={{width:percent(pass/rows.length*100)+'%'}}/>}</div>
  {rows.length?rows.map(c=><article key={c.id}><div className="pair"><span>{c.id}</span><span className={'dot '+(c.result==='Pass'?'g':c.result==='Fail'?'a':'muted')}>{c.result}</span></div><Markdown text={c.text}/>{c.evidence&&<><small>验收证据</small><Markdown text={c.evidence}/></>}</article>):<p className="muted">未定义</p>}</section>;};
 const fact=(name:string,value?:string|number|null)=><div className="pair"><em>{name}</em><span>{value??'—'}</span></div>;
 return <><h3>{d.id} · {d.title}</h3>
 <div className="drawer-facts">{fact('状态',state(d.status))}{fact('负责人',d.assignee??'未指派')}{fact('优先级',d.priority)}
 {fact('里程碑',d.milestoneId)}{fact('分支',d.branch)}
 <div className="pair"><em>PR</em><span>{d.prNumber?(prUrl(repository,d.prNumber)?<a href={prUrl(repository,d.prNumber)!} target="_blank" rel="noreferrer noopener">#{d.prNumber}</a>:'#'+d.prNumber):'—'}</span></div>
 {fact('revision',d.revision)}{fact('创建',timeText(Date.parse(d.createdAt)))}
 {fact('更新',timeText(Date.parse(d.updatedAt)))}{fact('完成',d.completedAt?timeText(Date.parse(d.completedAt)):null)}
 {fact(d.completedAt?'实际耗时（创建→完成）':'已耗时（创建→快照）',durationText((d.completedAt?Date.parse(d.completedAt):(generatedAtMs??NaN))-Date.parse(d.createdAt)))}</div>
 <section className="drawer-section"><h4>任务描述 / 目标 / 设计引用</h4><Markdown text={d.description}/></section>
 <section className="drawer-section"><h4>阻塞</h4><Markdown text={d.blocker??'无已记录阻塞'}/></section>
 {d.resolutionNote&&<section className="drawer-section"><h4>处置说明</h4><Markdown text={d.resolutionNote}/></section>}
 {section('DoR')}{section('DoD')}
 <button className="drawer-item" onClick={openTasks}>查看全部任务 ›</button></>;
}

function Detail({type,task,project,close,selection,offset,setOffset,onTask,onMessage,messageId,openList,openTasks}:{type:Drawer;task:string;project:string;close:()=>void;selection:Selection;offset:number;setOffset:(v:number)=>void;onTask:(id:string)=>void;onMessage:(id:string)=>void;messageId:string;openList:()=>void;openTasks:()=>void}){
 const snap=useFactoryStore(s=>s.snapshot),alerts=useFactoryStore(s=>s.snapshot?.alerts),recent=useFactoryStore(s=>s.snapshot?.recentCommunications),d=useFactoryStore(s=>s.snapshot?.currentTask),projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale);
 const dialog=useRef<HTMLDialogElement>(null),opened=!!type;
 useEffect(()=>{if(!opened||!dialog.current)return;const node=dialog.current,opener=document.activeElement;if(!node.open)node.showModal();return()=>{if(node.open)node.close();if(opener instanceof HTMLElement&&opener.isConnected)opener.focus();};},[opened]);
 if(!type)return null;
 const p=projects?.find(x=>x.id===project),rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs),message=rows.find(r=>r.id===messageId);
 return <dialog ref={dialog} className="drawer" aria-labelledby="drawer-title" onCancel={e=>{e.preventDefault();close();}} onClick={e=>{if(e.target===e.currentTarget&&e.clientX<e.currentTarget.getBoundingClientRect().left)close();}}>
 <div className="drawer-head"><h2 id="drawer-title">{{task:'任务详情',tasks:'项目任务',alerts:'告警中心',communication:'通信记录',message:'通信详情',settings:'设置',metric:'指标详情'}[type]}</h2><button className="drawer-close" aria-label="关闭" onClick={close}>×</button></div>
 <div className="drawer-body"><div className="drawer-meta"><Badge variant="soft" color={stale?'amber':snap?'green':'gray'}>{stale?'数据过期':snap?'实时':'未取得'}</Badge><span>快照生成 {snap?new Date(snap.generatedAtMs).toLocaleString():'—'} · 本批事件 {snap?.events.length??'—'}</span></div>
 {type==='alerts'?(!alerts?<p>告警数据未取得</p>:alerts.length?alerts.map((a,i)=><article key={i}><div className="pair"><em>等级</em><span>快照未提供</span></div><div className="pair"><em>来源</em><span>快照未提供</span></div><div className="pair"><em>发生时间</em><span>快照未提供</span></div><div className="pair"><em>当前状态</em><span>存在于当前快照告警列表</span></div><div className="pair"><em>诊断原文</em><span>{a}</span></div></article>):<p>当前无已记录告警</p>):type==='communication'?<><p className="muted">本运行实例 · 当前快照可取得的最近 {rows.length} 条（非完整历史）</p>{!recent?<p>通信数据未取得</p>:rows.length?rows.map(r=><button className="drawer-item" key={r.id} onClick={()=>onMessage(r.id)}><div className="pair"><MessageDirection row={r}/><MessageStatus row={r}/></div><p>{r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</p><small>{timeText(r.atMs)} · {r.reasonCode??r.kind}</small></button>):<p>本运行实例暂无记录</p>}</>
 :type==='message'?<>{message?<><article><div className="pair"><em>时间</em>{timeText(message.atMs)}</div><div className="pair"><em>方向</em><MessageDirection row={message}/></div><div className="pair"><em>送达状态</em><MessageStatus row={message}/></div><div className="pair"><em>关联任务</em>{(()=>{const t=message.taskId?snap?.tasks?.items.find(x=>x.id===message.taskId):undefined;return t?t.id+(t.prNumber?' · PR'+t.prNumber:''):'—';})()}</div><div className="pair"><em>原因</em>{message.reasonCode??'—'}</div><div className="pair"><em>尝试次数</em>{message.attempts??'—'}</div><div className="pair"><em>确认耗时</em>{(()=>{const a=message.history?.find(h=>h.state==='attempting'),d=message.history?.find(h=>h.state==='delivered');return a&&d&&message.history!.length<20&&d.atMs>=a.atMs?((d.atMs-a.atMs)/1000).toFixed(1)+'秒':'未知';})()}</div><h3>生命周期</h3>{message.history?.length?message.history.map((h,i)=><div className="pair" key={i}><em>{timeText(h.atMs)}</em><span>{h.state}{h.reasonCode?' · '+h.reasonCode:''}</span></div>):<p>无历史记录</p>}{message.history&&message.history.length>=20&&<small>仅显示最近20条，更早历史已截断</small>}<h3>消息摘要</h3><p>{message.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</p><small>现有快照仅提供摘要，不代表完整正文或完整送达过程。</small></article></>:<p>该记录已不在当前快照范围内。</p>}<button className="drawer-item" onClick={openList}>查看通信记录 ›</button></>
 :type==='tasks'?<><h3>研发指标</h3><div className="metrics">{(['completed','inProgress','pendingTasks','completionRate','completedToday','cancelled','dorOk','dodOk','dorReady','dorNotReady','dorUnspecified'] as const).map(id=><Metric id={id} key={id}/>)}</div><h3>任务列表</h3>{snap?.tasks?.items.map(t=><button key={t.id} className="drawer-item" onClick={()=>onTask(t.id)}><small>{t.id} · {state(t.status)}{t.prNumber?' · PR '+t.prNumber:''}</small><p>{t.title}</p></button>)}{snap?.tasks&&snap.tasks.total>snap.tasks.limit&&<div className="pair"><Button size="1" disabled={offset===0} onClick={()=>setOffset(Math.max(0,offset-snap.tasks!.limit))}>上一页</Button><small>{snap.tasks.offset+1}–{snap.tasks.offset+snap.tasks.items.length} / {snap.tasks.total}</small><Button size="1" disabled={offset+snap.tasks.limit>=snap.tasks.total} onClick={()=>setOffset(offset+snap.tasks!.limit)}>下一页</Button></div>}</>
 :type==='metric'?<MetricDetail selection={selection}/>
 :type==='settings'?<Tabs.Root defaultValue="project"><Tabs.List aria-label="设置分组"><Tabs.Trigger value="project">项目</Tabs.Trigger><Tabs.Trigger value="agent">Agent 初始化</Tabs.Trigger><Tabs.Trigger value="pm">PM 管理</Tabs.Trigger><Tabs.Trigger value="channel">消息通道</Tabs.Trigger></Tabs.List><Tabs.Content value="project" forceMount><div className="pair"><em>项目</em><span>{p?.name??'未选择项目'}</span></div><div className="pair"><em>项目 ID</em><span>{project||'未选择'}</span></div><div className="pair"><em>仓库</em><span>{p?.repository??'未登记（项目定位缺失）'}</span></div><div className="pair"><em>本机 root</em><span>{p?.root??'未登记'}</span></div>{(!project||!p?.repository)&&<p className="a">项目定位缺失：请选择已登记且含仓库地址的项目后再生成初始化提示词。</p>}</Tabs.Content><Tabs.Content value="agent" forceMount><p className="muted">自检由 Agent 按初始化提示词自行执行；Bridge 无全局自检回执，skill 不可得不代表自检成功或失败。有对应任务时，真实验证证据记录在任务详情的 DoR/DoD checks 中。</p>{['GPT','Muse'].map(role=>{const prompt=buildInitPrompt(role,p,project);return <div key={role}><details className="prompt-fold"><summary>{role} 初始化提示词（按需展开）</summary><TextArea readOnly rows={10} style={{width:'100%'}} value={prompt} aria-label={role+' 初始化提示词'}/><Button variant="soft" disabled={!project||!p?.repository} onClick={()=>navigator.clipboard.writeText(prompt).then(()=>alert('已复制 '+role+' INIT 提示词')).catch(()=>alert('复制失败，请手动复制上方正文'))}>复制 {role} 初始化提示词</Button></details></div>})}</Tabs.Content><Tabs.Content value="pm" forceMount><PmSettings/></Tabs.Content><Tabs.Content value="channel" forceMount><ClearPending/></Tabs.Content></Tabs.Root>
 :d?.id===task?<TaskDrawer d={d} repository={p?.repository} generatedAtMs={snap?.generatedAtMs} openTasks={openTasks}/>:<p>等待任务数据（{task}）</p>}
 </div></dialog>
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
 const close=()=>{setDrawer(null);setTask('');setOffset(0);};
 const onMessage=(id:string)=>{setMessageId(id);setDrawer('message');};
 const openTasks=()=>{setTask('');setDrawer('tasks');};
 const openList=()=>setDrawer('communication');
 const toggleFull=async()=>{try{if(document.fullscreenElement)await document.exitFullscreen();else await document.documentElement.requestFullscreen();}catch{alert('当前环境不支持全屏，请使用浏览器的全屏功能。');}};
 return <OpenDetail.Provider value={openMetric}><div className="factory"><header className="header"><div className="row brand-wrap"><svg className="logo" viewBox="0 0 48 42" aria-hidden="true"><defs><linearGradient id="factory-logo-blue"><stop stopColor="#52edfa"/><stop offset="1" stopColor="#4077ff"/></linearGradient></defs><path fill="none" stroke="url(#factory-logo-blue)" strokeWidth="4" d="M3 34V17L14 8v26M34 34V8l11 9v17M0 26H48M14 10Q24 30 34 10M24 20v6"/></svg><div className="brand">Bridge <small>2.0</small></div></div><strong>数字工厂</strong><Select.Root value={project||undefined} onValueChange={select}><Select.Trigger className="project" aria-label="项目" placeholder="选择项目"/><Select.Content>{projects?.map(p=><Select.Item key={p.id} value={p.id}>{p.name}</Select.Item>)}</Select.Content></Select.Root><small className={'push '+(stale?'a':'muted')}>{stale?'数据过期':projects?'快照已连接':'加载中'}</small><Clock/><button title="告警" className="header-icon" aria-label={'告警 '+(alertCount??'未知')} onClick={()=>setDrawer('alerts')}><Icon name="bell"/>{!!alertCount&&<sup/>}</button><button title="设置" className="header-icon" aria-label="设置" onClick={()=>setDrawer('settings')}><Icon name="gear"/></button><button title="全屏" className="header-icon" aria-label="切换全屏" onClick={toggleFull}><Icon name="full"/></button></header><StatusBar/><main className="factory-grid"><Tasks onTask={onTask} open={openTasks}/><Scene onMessage={onMessage}/><Communication open={()=>openMetric({kind:'overview'})}/><Current onOpen={onTask} selected={task}/><Runtime open={()=>openMetric({kind:'overview'})}/><RecentCommunications open={openList} onMessage={onMessage} onTask={onTask}/></main><Detail selection={selection} type={drawer} project={project} task={task} close={close} offset={offset} setOffset={setOffset} onTask={onTask} onMessage={onMessage} messageId={messageId} openList={openList} openTasks={openTasks}/></div></OpenDetail.Provider>
}
