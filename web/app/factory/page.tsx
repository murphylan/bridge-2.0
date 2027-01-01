'use client';
import {createContext,useCallback,useContext,useEffect,useRef,useState,type ReactNode} from 'react';
import AnimatedNumber from '../../components/AnimatedNumber';
import './factory.css';
import {Badge,Button,RadioGroup,Select,Tabs,TextArea} from '@radix-ui/themes';
import {useFactoryStore, type Snapshot, type Counts, type Event} from '../../lib/store';
import {pendingLevel,pendingLevelText,heartbeatCountdown,trackQueue,type QueueTrack} from '../../lib/alarm';
import {validCount,isGptReadFailEvent,readStateNote,isRecovered,recoveryNote,newestFirst} from '../../lib/readfail';
import {deriveStatuses,type StatusItem} from '../../lib/status';
import {useTranslations,useLocale,useFormatter} from 'next-intl';
import {useRouter} from 'next/navigation';
type T=(key:string,values?:Record<string,string|number>)=>string;
type Drawer='task'|'tasks'|'alerts'|'settings'|'communication'|'message'|'metric'|null;
const state=(t:T,s?:string)=>s?t('state.'+s):t('common.unknown');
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
const relText=(t:T,ms:number|null|undefined,now:number)=>{
 if(typeof ms!=='number'||!Number.isFinite(ms))return'—';
 const sec=Math.max(0,Math.floor((now-ms)/1000));
 return sec<60?t('common.secondsAgo',{n:sec}):sec<3600?t('common.minutesAgo',{n:Math.floor(sec/60)}):t('common.hoursAgo',{n:Math.floor(sec/3600)});
};
const blockedText=(t:T,ms:number|null)=>ms===null?'—':ms<60000?t('common.blockedSec',{n:Math.floor(ms/1000)}):t('common.blockedMinSec',{m:Math.floor(ms/60000),s:Math.floor(ms%60000/1000)});

function Num({value,format,animate=true}:{value?:number|null;format?:(v:number)=>string;animate?:boolean}){
 const stale=useFactoryStore(s=>s.stale),reset=useFactoryStore(s=>s.epochReset);
 return <AnimatedNumber value={value} format={format} animate={animate&&!stale} reset={reset}/>;
}
function DurPop({level,text,align,children}:{level:number;text:string;align:'left'|'right';children:ReactNode}){
 return <span className={'dur-pop dur-align-'+align} tabIndex={level>0?0:undefined} role={level>0?'img':undefined} aria-label={level>0?text:undefined}>{children}{level>0&&<><span className={'dur-icon '+(level===2?'dur-red':'dur-yellow')} aria-hidden="true">!</span><span className="dur-popover" role="tooltip" aria-hidden="true">{text}</span></>}</span>;
}
type MetricSource='taskMetrics'|'communication'|'channel'|'system'|'patrol';
type MetricDefinition={source:MetricSource;read:(s:Snapshot)=>number|null|undefined;format?:(v:number)=>string};
const metricDefs={
 completed:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completed},
 inProgress:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.inProgress},
 pendingTasks:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.pending},
 completionRate:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completionRate==null?null:s.taskMetrics.completionRate*100,format:fmt},
 completedToday:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.completedTodayUtc},
 cancelled:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.cancelled},
 dorOk:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dor?.pass},
 dodOk:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dod?.pass},
 dorReady:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorReadyTasks},
 dorNotReady:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorNotReadyTasks},
 dorUnspecified:{source:'taskMetrics',read:(s:Snapshot)=>s.taskMetrics?.dorUnspecifiedTasks},
 discovered:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'discovered')},
 deduped:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'deduped')},
 consumed:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'consumed')},
 published:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'published')},
 delivered:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'delivered')},
 ack:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'ack')},
 pending:{source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'pending')},
 ackPending:{source:'channel',read:(s:Snapshot)=>sum(s.channel?.value??undefined,'ackPending')},
 failed:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'failed')},
 unknown:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'unknown')},
 parked:{source:'communication',read:(s:Snapshot)=>sum(s.communication?.value?.counts,'parked')},
 nudgeDelivered:{source:'communication',read:(s:Snapshot)=>s.communication?.value?.nudgeDelivered},
 cpu:{source:'system',read:(s:Snapshot)=>s.system?.value?.cpuPct,format:fmt},
 memory:{source:'system',read:(s:Snapshot)=>s.system?.value?.memPct,format:fmt},
 gptPatrol:{source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.gpt?.patrolRounds},
 musePatrol:{source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.muse?.patrolRounds},
 patrolOk:{source:'patrol',read:(s:Snapshot)=>sum(s.patrol?.value??undefined,'patrolOk')},
 patrolFail:{source:'patrol',read:(s:Snapshot)=>sum(s.patrol?.value??undefined,'patrolFail')},
 gptConsecFail:{source:'communication',read:(s:Snapshot)=>validCount(s.communication?.value?.counts?.gpt?.consecutiveReadFail)},
 gptReadFailTotal:{source:'communication',read:(s:Snapshot)=>validCount(s.communication?.value?.counts?.gpt?.patrolFail)},
 museConsecFail:{source:'patrol',read:(s:Snapshot)=>s.patrol?.value?.muse?.consecutiveReadFail??null},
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
 const t=useTranslations() as T;
 const def:MetricDefinition=metricDefs[id],open=useContext(OpenDetail);
 const value=useFactoryStore(s=>metricValue(s.snapshot,def));
 const animate=useFactoryStore(s=>def.source==='taskMetrics'||s.snapshot?.[def.source]?.state==='fresh');
 return <Button type="button" variant="ghost" color="gray" className="metric" onClick={()=>open({kind:'metric',id})} aria-label={t('metric.detailAria',{label:t('metric.'+id+'.label')})}><span>{t('metric.'+id+'.label')}</span><Num value={value} format={def.format} animate={animate}/></Button>;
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
 const t=useTranslations() as T;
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
 return <section className="panel tasks-panel"><Name icon="grid" title={t('tasks.title')} action={t('tasks.all')} onClick={open}/><div className="row"><span className="big"><Num value={metrics?.completed}/></span><em>{t('tasks.doneOf',{total:metrics?.total??'—'})}</em><b className="push g rate"><Num value={metrics?.completionRate==null?null:metrics.completionRate*100} format={n=>n.toFixed(0)+'%'}/></b></div><div className="matrix" ref={ref} style={{gridTemplateColumns:`repeat(${cols},minmax(0,1fr))`,gridTemplateRows:`repeat(${rows},minmax(0,1fr))`}}>
 {visible.map(taskItem=>{const tip=taskItem.id+' · '+taskItem.title+' · '+state(t,taskItem.status)+(taskItem.assignee?' · '+taskItem.assignee:'')+(taskItem.prNumber?' · PR #'+taskItem.prNumber:' · '+t('tasks.noPr'))+(taskItem.branch?' · '+taskItem.branch:'');return <button type="button" key={taskItem.id} data-task-id={taskItem.id} className={'block '+color(taskItem)} title={tip} aria-label={tip} onClick={()=>onTask(taskItem.id)}/>;})}
 {!visible.length&&<span className="matrix-empty muted">{tasks?t('tasks.empty'):t('tasks.waiting')}</span>}
 </div><div className="row legend"><span><i className="g"/>{t('tasks.legendDone',{n:metrics?.completed??'—'})}</span><span><i className="b"/>{t('tasks.legendRunning',{n:metrics?.inProgress??'—'})}</span><span><i className="a"/>{t('tasks.legendRecommended',{n:metrics?rec:'—'})}</span><span><i className="dim"/>{t('tasks.legendPending',{n:metrics?.pending==null?'—':Math.max(0,metrics.pending-rec)})}</span></div></section>
}
// §18 first-version collaboration network: prototype robots + Bridge cube, static glow only.
// Bottom metrics and detail hits remain bound to the real snapshot; no per-message animation.

// Single selection rule shared by lane rendering and the
// flow animation trigger: prefer an in-flight message,
// otherwise the latest normal message for the target.
function laneRow(snap:Snapshot|null,t:Target){
 const candidates=snap?.recentCommunications?.filter(r=>r.target===t&&r.kind==='normal').sort((a,b)=>b.atMs-a.atMs)??[];
 return candidates.find(r=>['attempting','waiting','recoverable'].includes(r.state))??candidates[0];
}
function elapsed(t:T,ms?:number|null){
 if(ms==null||ms<0||!Number.isFinite(ms))return '—';
 return ms<1000?Math.round(ms)+' ms':ms<60000?(ms/1000).toFixed(1)+' s':blockedText(t,ms);
}
function Scene({onMessage}:{onMessage:(id:string)=>void}){
 const tr=useTranslations() as T;
 const rawT=useTranslations() as unknown as {raw:(k:string)=>string[]};const steps=rawT.raw('scene.steps'),units=rawT.raw('scene.units');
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
  const status=read==='ok'?tr('scene.agentOk'):read==='busy'?tr('scene.agentBusy'):read==='failure'?tr('scene.agentFail'):stale?tr('common.stale'):tr('common.unknown');
  return <button className={'endpoint '+(n?'p':'g')} onClick={activate(t)}>
   <svg viewBox="-90 -140 180 186" aria-hidden="true">
    <ellipse cy="13" rx="86" ry="29" fill="currentColor" fillOpacity=".04" stroke="currentColor" strokeOpacity=".4"/>
    <ellipse cy="12" rx="68" ry="21" fill="none" stroke="currentColor"/>
    {robot(n)}
   </svg><strong>{targetName(t)}</strong><span className={'dot '+(read==='failure'?'a':'')}>{status}</span>
   <b>{elapsed(tr,c?.patrolLastMs)}</b><small>{tr('scene.lastPatrol')}</small></button>
 }
 function lane(t:Target){
  const rev=t==='gpt',from=rev?'Muse':'GPT',to=targetName(t);
  const row=laneRow(snap,t);
  const pending=chanFresh?chan?.value?.[t]?.pending:null;
  const queued=!!pending&&(!row||row.state==='delivered');
  const active=queued?undefined:row, done=active?.state==='delivered';
  const current=queued?2:!active?-1:done||['recoverable','unknown','parked'].includes(active.state)?4:3;
  const issue=!!active&&exception(active);
  const label=queued?tr('scene.pendingCount',{n:String(pending??0)}):active?messageState(tr,active):tr('scene.noMessage');
  const hist=active?.history??[];
  const attempt=hist.length<20?hist.find(h=>h.state==='attempting'):null;
  const confirm=done&&attempt&&active?elapsed(tr,active.atMs-attempt.atMs):'—';
  const age=queued?elapsed(tr,alarms[t].pending.blockedMs):live&&active&&['waiting','attempting','recoverable'].includes(active.state)?elapsed(tr,now-active.atMs):'—';
  const tone=issue?'bad':queued||active?.state==='waiting'?'a':done?'g':'b';
  return <div className={'lane '+t+' '+(rev?'reverse':'forward')+(flowing[t]?' flowing':'')}>
    <div className="lane-title"><span>{from} → {to}</span>
     <small>{active?'#'+active.id.split(':').pop():''}</small>
     <span className={'push '+tone}>{!live?tr('scene.snapshotStale'):label}{done&&confirm!=='—'?' · '+tr('scene.confirm',{v:confirm}):age!=='—'?' · '+age:''}</span>
    </div>
    <div className="stations">
     {steps.map((name,i)=>{
      const here=i===current,passed=done||i<Math.min(current,3);
      const duration=here?(done?confirm:age):'—';
      const counts=snap?.communication?.value?.counts?.[t];
      const fallback=[counts?.discovered,counts?.deduped,pending,active?.attempts,null][i];
      const unit=units[i];
      const hint=duration!=='—'?(done?tr('scene.hintConfirm'):queued?tr('scene.hintQueued'):tr('scene.hintStay')):i===3?tr('scene.hintAttempts'):i===2?tr('scene.hintPending'):tr('scene.hintCumulative');
      return <button key={name} className={'station '+(here&&!done?tone:passed?'passed':'unseen')}
       onClick={active?()=>onMessage(active.id):i===2?()=>inspect({kind:'metric',id:'pending'}):activate(rev?'muse-line':'gpt-line')}
       title={name+' · '+hint+(here&&active?.reasonCode?' · '+active.reasonCode:'')}>
       <span>{name}</span><b>{duration==='—'&&fallback!=null?<span className="step-count">{unit} <Num value={fallback}/></span>:duration}</b>
       <small>{passed?tr('scene.done'):here?label:current<0?tr('scene.noData'):i<current?tr('scene.verify'):tr('scene.notReached')}</small>
      </button>
     })}
    </div>
  </div>
 }
 return <section className="panel hero">
  <h2><Icon name="net"/>{tr('scene.title')}<small className="muted">{tr('scene.subtitle')}</small>
   <small className="push g dot">{tr('scene.legendDone')}</small><small className="a dot">{tr('scene.legendWaiting')}</small><small className="bad dot">{tr('scene.legendBad')}</small><small className="muted dot">{tr('scene.legendUnreached')}</small>
   <button className="more" onClick={activate('channel')}>{tr('scene.detail')}</button></h2>
  <div className="route-map">
   <svg width="0" height="0" style={{position:'absolute'}} aria-hidden="true"><defs><filter id="gl"><feGaussianBlur stdDeviation="4"/></filter><linearGradient id="shell" x2=".4" y2="1"><stop stopColor="#fff"/><stop offset=".55" stopColor="#cedfff"/><stop offset="1" stopColor="#7193ce"/></linearGradient></defs></svg>
   {agent('gpt',0)}<div className="lanes">{lane('muse')}{lane('gpt')}</div>{agent('muse',1)}
  </div>
 <div className="bottom">{([{id:'pending',name:tr('scene.bottomPending'),tag:tr('scene.tagCurrent'),g:chan?.value?.gpt?.pending,m:chan?.value?.muse?.pending},{id:'failed',name:tr('scene.bottomFailed'),tag:tr('scene.tagCumulative'),g:snap?.communication?.value?.counts?.gpt?.failed,m:snap?.communication?.value?.counts?.muse?.failed},{id:'ackPending',name:tr('scene.bottomAck'),tag:tr('scene.tagCurrent'),g:chan?.value?.gpt?.ackPending,m:chan?.value?.muse?.ackPending},{id:'delivered',name:tr('scene.bottomDelivered'),tag:tr('scene.tagCumulative'),g:snap?.communication?.value?.counts?.gpt?.delivered,m:snap?.communication?.value?.counts?.muse?.delivered}] as const).map(x=><button key={x.id} onClick={()=>inspect({kind:'metric',id:x.id})} title={tr('scene.bottomTitle',{name:x.name,tag:x.tag})}><em>{x.name} <small>{x.tag}</small></em><b className={'bottom-small'+(x.id==='failed'&&((x.g??0)+(x.m??0))?' a':'')}>{(x.id==='pending'||x.id==='ackPending')?<><DurPop align="left" level={chanFresh?alarms.gpt[x.id==='pending'?'pending':'ack'].level:0} text={'GPT '+x.name+' '+blockedText(tr,alarms.gpt[x.id==='pending'?'pending':'ack'].blockedMs)}><span>G<Num value={x.g??null}/></span></DurPop> / <DurPop align="right" level={chanFresh?alarms.muse[x.id==='pending'?'pending':'ack'].level:0} text={'Muse '+x.name+' '+blockedText(tr,alarms.muse[x.id==='pending'?'pending':'ack'].blockedMs)}><span>M<Num value={x.m??null}/></span></DurPop></>:<>G<Num value={x.g??null}/> / M<Num value={x.m??null}/></>}</b></button>)}</div></section>;
}
// 0118 ten-item resident status bar: PM three prominent, seven
// compact; colour always paired with text; click opens the
// existing drawer. Mapping lives in lib/status.ts (pure).
function statusItems(snap:Snapshot|null,stale:boolean,now:number,locale?:string):StatusItem[]{
 if(!snap)return deriveStatuses({stale:true,now,forwardLevel:0,locale});
 const chanFresh=!stale&&snap.channel?.state==='fresh';
 const levels=(['gpt','muse'] as const).flatMap(t=>{
  const a=backlogAlarm(snap,t,now,chanFresh);
  return [a.pending.level,a.ack.level];});
 const forwardLevel=Math.max(...levels) as 0|1|2;
 return deriveStatuses({stale,now,forwardLevel,locale,
  heartbeat:snap.heartbeat,channel:snap.channel,patrol:snap.patrol,
  communication:snap.communication,shell:snap.shell,nudge:snap.nudge,
  recovery:snap.recovery,taskMetrics:snap.taskMetrics,
  generatedAtMs:snap.generatedAtMs});
}
function StatusBar(){
 const t=useTranslations() as T,locale=useLocale();
 const snap=useFactoryStore(s=>s.snapshot),stale=useFactoryStore(s=>s.stale);
 const [busy,setBusy]=useState(false),busyRef=useRef(false),[err,setErr]=useState(''),[local,setLocal]=useState<{v:string,at:number}|null>(null);
 const effective=(local&&snap&&snap.generatedAtMs<=local.at)?local.v:snap?.collaboration?.effective;
 const stopped=effective==='stopped',stopping=effective==='stopping',unknown=!snap?.collaboration||!['running','stopping','stopped'].includes(effective??'');const [recoverAt,setRecoverAt]=useState(0);const recovering=recoverAt>0&&(!snap||snap.generatedAtMs<=recoverAt);
 const toggle=async()=>{
  if(busyRef.current||busy||unknown||stopping||stale||recovering)return;busyRef.current=true;setBusy(true);setErr('');
  try{
   const r=await fetch('/api/factory/collaboration',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({action:stopped?'start':'stop'}),cache:'no-store'});
   const data=await r.json().catch(()=>null);
   if(!r.ok||!data?.effective)throw new Error(t('statusBar.switchFail',{v:data?.error??r.status}));
   setLocal({v:data.effective,at:Date.now()});
  }catch(e){setErr(e instanceof Error?e.message:t('statusBar.switchFailPlain'));setLocal(null);setRecoverAt(snap?.generatedAtMs??0);}
  finally{busyRef.current=false;setBusy(false);}
 };
 const inspect=useContext(OpenDetail),now=useNow();
 const rawItems=statusItems(snap,stale,now,locale);
 const items=(stopped||stopping)?rawItems.map((it,i)=>i<3?{...it,label:stopping?t('statusBar.stopping'):t('statusBar.stopped'),tone:'unknown' as const}:it):rawItems;
 return <nav className="status-bar" aria-label={t('statusBar.aria')}>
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
   title={err||(stopped?t('statusBar.startCollab'):t('statusBar.stopCollab'))} onClick={toggle}>
   <span>{busy?t('statusBar.switching'):recovering?t('statusBar.recovering'):unknown?t('statusBar.collabUnknown'):stopped?t('statusBar.collabStopped'):stopping?t('statusBar.stopping'):t('statusBar.collabRunning')}{err?' · '+err:''}</span>
   <span className={'collab-switch '+(unknown?'is-unknown':stopped?'is-off':'is-on')} aria-hidden="true"><i>{unknown?'?':stopped?'✕':'✓'}</i><em/></span>
  </button>
 </nav>;
}
function Current({onOpen,selected}:{onOpen:(id:string)=>void;selected:string}){
 const t=useTranslations() as T;
 const activeTask=useFactoryStore(s=>s.snapshot?.activeTask),legacy=useFactoryStore(s=>s.snapshot?.currentTask),generated=useFactoryStore(s=>s.snapshot?.generatedAtMs),projects=useFactoryStore(s=>s.snapshot?.projects),projectId=useFactoryStore(s=>s.snapshot?.selectedProjectId);
 const d=activeTask===undefined?(!selected&&legacy?.status==='InProgress'?legacy:undefined):(activeTask??undefined);
 const checks=d?.checks;
 const counts=(kind:string)=>{const a=checks?.filter(c=>c.kind===kind);return a?.length?{yes:a.filter(c=>c.result==='Pass').length,total:a.length}:null;};
 const dor=counts('DoR'),dod=counts('DoD'),elapsed=d&&generated?Math.max(0,Math.floor((generated-Date.parse(d.createdAt))/1000)):NaN;
 const duration=Number.isFinite(elapsed)?[Math.floor(elapsed/3600),Math.floor(elapsed/60)%60,elapsed%60].map(n=>String(n).padStart(2,'0')).join(':'):'—';
 return <section className="panel current-panel"><Name icon="target" title={t('current.title')} action={d?t('common.details'):undefined} onClick={()=>d&&onOpen(d.id)}/>{d?<div className="spread"><div className="pair"><small title={d.id}>{d.id}</small><span className="tag">{state(t,d.status)}</span></div><button className="task" title={d.title} onClick={()=>onOpen(d.id)}>{d.title}</button><div className="pair"><em>{d.assignee??t('current.unassigned')}</em><span>{t('current.sinceCreated')} <span className="nowrap">{duration}</span></span></div><div className="pair"><span>{d.prNumber?(prUrl(projects?.find(x=>x.id===projectId)?.repository,d.prNumber)?<a href={prUrl(projects?.find(x=>x.id===projectId)?.repository,d.prNumber)!} target="_blank" rel="noreferrer noopener">PR #{d.prNumber}</a>:'PR #'+d.prNumber):t('current.noPr')}</span><span>{d.branch??t('current.noBranch')}</span></div><div className="pair"><span>DoR　{dor?dor.yes+' / '+dor.total:'—'}</span><span>DoD　{dod?dod.yes+' / '+dod.total:'—'}</span></div><div className="track" aria-label={dod?t('current.dodRatio'):t('current.dodUndefined')}>{dod&&<i className="b" style={{width:percent(dod.yes/dod.total*100)+'%'}}/>}</div></div>:<div className="spread"><p className="muted">{activeTask===undefined&&selected?t('current.unavailable'):t('current.none')}</p></div>}</section>
}
function sum(c:Record<string,Counts>|undefined,key:keyof Counts){const a=c?.gpt?.[key],b=c?.muse?.[key];return typeof a==='number'&&typeof b==='number'?a+b:null;}
function Communication({open}:{open:()=>void}){
 const t=useTranslations() as T;
 const snap=useFactoryStore(s=>s.snapshot), stale=useFactoryStore(s=>s.stale),inspect=useContext(OpenDetail);
 const counts=snap?.communication?.value?.counts;
 const clock=useNow();
 const observed=(['gpt','muse'] as const).map(t=>backlogAlarm(snap,t,clock,!stale&&snap?.channel?.state==='fresh').pending.blockedMs);
 const longest=Math.max(...observed.map(ms=>ms??-1));
 const stats=[['delivered',t('comm.deliveredGpt'),counts?.gpt?.delivered,'g'],['delivered',t('comm.deliveredMuse'),counts?.muse?.delivered,'p'],
  ['pending',t('comm.pending'),useMetric('pending'),''],['ackPending',t('comm.ackPending'),useMetric('ackPending'),'']] as const;
 return <section className="panel communication-panel"><Name icon="wave" title={t('comm.title')} action={stale?t('common.dataStale'):longest>=0?t('comm.noProgress',{v:blockedText(t,longest)}):t('comm.thisRun')} onClick={open}/>
  <div className="compact-counts">{stats.map(([id,label,value,color])=><button key={label} onClick={()=>inspect({kind:'metric',id})}><small>{label}</small><b className={color||(value?'a':'')}><Num value={value}/></b></button>)}</div>
 </section>
}
function Runtime({open}:{open:()=>void}){
 const t=useTranslations() as T,locale=useLocale();
 const hb=useFactoryStore(s=>s.snapshot?.heartbeat),now=useNow(),sys=useFactoryStore(s=>s.snapshot?.system),comm=useFactoryStore(s=>s.snapshot?.communication),stale=useFactoryStore(s=>s.stale);
 const agents=useFactoryStore(s=>s.snapshot?.agents);
 const last=agents?.value?.gpt?.lastObservedMs,other=agents?.value?.muse?.lastObservedMs;
 const lastRead=!stale&&agents?.state==='fresh'&&last&&other?relText(t,Math.min(last,other),now):'—';
 const gptCounts=comm?.value?.counts?.gpt;
 const consecStale=stale||comm?.state!=='fresh';
 const consecNote=readStateNote(gptCounts?.lastReadState,consecStale,comm?.state,locale);
 const cpu=useMetric('cpu'),mem=useMetric('memory'),gptConsec=useMetric('gptConsecFail'),inspect=useContext(OpenDetail);
 return <section className="panel runtime-panel"><Name icon="cpu" title={t('runtime.title')} action={t('runtime.lastPatrol',{v:lastRead})} onClick={open}/><div className="spread">{([{id:'cpu',label:'CPU',value:cpu,c:'b'},{id:'memory',label:t('runtime.memory'),value:mem,c:'p'}] as const).map(x=><button key={x.id} className="meter" onClick={()=>inspect({kind:'metric',id:x.id})}><span>{x.label}</span><div className="track">{x.value!==null&&<i className={x.c} style={{width:percent(x.value)+'%'}}/>}</div><b><Num value={x.value} format={fmt} animate={sys?.state==='fresh'}/></b></button>)}<div className="pair readfail-row"><button onClick={()=>inspect({kind:'metric',id:'gptConsecFail'})} title={consecNote}>{t('runtime.gptConsec')}　<Num value={gptConsec}/></button>
 <button onClick={()=>inspect({kind:'scene',id:'heartbeat'})}>{t('runtime.heartbeat')}　{(()=>{const h=heartbeatCountdown(stale?undefined:hb,now);return <span className={h.overdue||h.secs==null?"r":"g"}>{h.secs==null?'—':h.overdue?t('runtime.expired'):h.secs+' s'}</span>})()}</button></div>
 </div></section>
}
type Recent=Snapshot['recentCommunications'][number];
type Filter='all'|'gpt-muse'|'muse-gpt'|'exception';
const messageDirection=(t:T,r:Recent):[string,string]=>[r.kind==='nudge'?'PM':r.target==='gpt'?'Muse':r.target==='muse'?'GPT':t('common.unknown'),r.target==='gpt'?'GPT':r.target==='muse'?'Muse':t('common.unknown')];
const messageState=(t:T,r:Recent)=>state(t,r.state),exception=(r:Recent)=>/unknown|parked|fail/i.test(r.state);
function MessageDirection({row}:{row:Recent}){const t=useTranslations() as T;const [from,to]=messageDirection(t,row);const cls=(n:string)=>n==='GPT'?'g':n==='Muse'?'p':'a';return <span className="row direction"><b className={cls(from)}>{from}</b><em>→</em><b className={cls(to)}>{to}</b></span>}
function MessageStatus({row}:{row:Recent}){const t=useTranslations() as T;return <span className={'dot '+(row.state.toLowerCase()==='delivered'?'g':exception(row)?'bad':row.state==='waiting'?'a':'muted')}>{messageState(t,row)}</span>}
function RecentCommunications({open,onMessage,onTask}:{open:()=>void;onMessage:(id:string)=>void;onTask:(id:string)=>void}){
 const t=useTranslations() as T,locale=useLocale();
 const recent=useFactoryStore(s=>s.snapshot?.recentCommunications),stale=useFactoryStore(s=>s.stale);
 const taskItems=useFactoryStore(s=>s.snapshot?.tasks?.items);
 const [filter,setFilter]=useState<Filter>('all');
 const rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs).filter(r=>filter==='all'||filter==='exception'&&exception(r)||filter==='gpt-muse'&&r.kind!=='nudge'&&r.target==='muse'||filter==='muse-gpt'&&r.kind!=='nudge'&&r.target==='gpt').slice(0,4);
 return <section className="panel log"><h2><Icon name="chat"/>{t('recent.title')}<div className="tabs" aria-label={t('recent.filterAria')}>{([{id:'all',label:t('recent.all')},{id:'gpt-muse',label:'GPT → Muse'},{id:'muse-gpt',label:'Muse → GPT'},{id:'exception',label:t('recent.exception')}] as const).map(f=><button className={filter===f.id?'active':''} key={f.id} aria-pressed={filter===f.id} onClick={()=>setFilter(f.id)}>{f.label}</button>)}</div>{stale&&<small className="a">{t('common.stale')}</small>}<button className="more" onClick={open}>{t('recent.allRecords')}</button></h2><div className="entry head"><span>{t('recent.colTime')}</span><span>{t('recent.colDirection')}</span><span>{t('recent.colSummary')}</span><span>{t('recent.colTask')}</span><span>{t('recent.colState')}</span><span/></div><div className="message-rows">{rows.map(r=><button key={r.id} className="entry" onClick={()=>onMessage(r.id)}><span className="muted">{new Date(r.atMs).toLocaleTimeString(locale,{hour12:false})}</span><MessageDirection row={r}/>{(()=>{const t=r.taskId?taskItems?.find(x=>x.id===r.taskId):undefined;const label=t?t.id.replace('BRIDGE-2-','')+(t.prNumber?' · PR'+t.prNumber:''):'—';return <><span title={r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')}>{r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</span><span className="muted" onClick={t?(e)=>{e.stopPropagation();onTask(t.id);}:undefined}>{label}</span></>;})()}<MessageStatus row={r}/><span className="arrow">›</span></button>)}{!rows.length&&<div className="empty-row muted">{recent?t('recent.emptyFiltered'):t('recent.emptyNoData')}</div>}</div></section>
}
const sceneName=(t:T,id:SceneId)=>id==='channel'?t('detail.channelName'):id==='heartbeat'?t('status.heartbeat'):t('scene.'+(id==='gpt'?'gptRole':id==='muse'?'museRole':id==='gpt-line'?'gptLine':'museLine'));
const timeText=(locale:string,ms?:number|null)=>typeof ms==='number'&&Number.isFinite(ms)?new Date(ms).toLocaleString(locale):'—';
const shown=(t:T,x:unknown)=>typeof x==='number'&&Number.isFinite(x)?String(x):typeof x==='boolean'?(x?t('common.yes'):t('common.no')):'—';
function SampleFact({name,sample,stale}:{name:string;sample?:{state:string;source:string;sampledAtMs:number|null};stale:boolean}){
 const t=useTranslations() as T,locale=useLocale();
 return <p className="muted">{t('detail.sampleFact',{name,state:state(t,stale&&sample?.state==='fresh'?'stale':sample?.state),source:sample?.source??'—',time:timeText(locale,sample?.sampledAtMs)})}</p>;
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
 const tr=useTranslations() as T,locale=useLocale(),format=useFormatter();const t=tr;
 const snap=useFactoryStore(s=>s.snapshot),stale=useFactoryStore(s=>s.stale);
 if(!snap)return <p>{t('detail.noSnapshot')}</p>;
 const matched=snap.events.filter(e=>eventMatches(e,selection));
 const events=selection.kind==='metric'&&(selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal')?newestFirst(matched):matched;
 let facts;
 if(selection.kind==='metric'){
  const def:MetricDefinition=metricDefs[selection.id],v=metricValue(snap,def);
  const sample=def.source==='taskMetrics'?{state:snap.taskMetrics?'fresh':'unavailable',source:t('detail.taskProjectionSource'),sampledAtMs:snap.taskMetrics?snap.generatedAtMs:null}:snap[def.source];
  const queue=(selection.id==='pending'||selection.id==='ackPending')?selection.id:null;
  // Unified freshness for every drawer entry (pending/ack/failed/
  // consec): channel sample state + global stale. Never infer
  // fresh from queueStale being null on non-queue entries.
  const chanStale=stale||snap.channel?.state!=='fresh';
  const patrolStale=stale||snap.patrol?.state!=='fresh';
  const queueStale=queue&&chanStale;
  const alarmNow=Date.now();
  const flowFacts=(['discovered','deduped','published','consumed'] as string[]).includes(selection.id)?<>{(['gpt','muse'] as const).map(t=>{const c=snap.communication.value?.counts?.[t];return <p key={t}>{tr('detail.toTargetFlow',{name:targetName(t),discovered:shown(tr,c?.discovered),deduped:shown(tr,c?.deduped),published:shown(tr,c?.published),consumed:shown(tr,c?.consumed),attempts:shown(tr,c?.attempts),publishFail:shown(tr,c?.publishFail),state:c?.lastReadState??tr('common.unknown')})}</p>;})}</>:null;
  const alarmFacts=(queue||selection.id==='failed'||selection.id==='museConsecFail')?<>
   {(['gpt','muse'] as const).map(t=>{const a=backlogAlarm(snap,t,alarmNow,!chanStale),c=snap.communication.value?.counts?.[t],ag=snap.agents.value?.[t],q=snap.channel.value?.[t],p=snap.patrol.value?.[t];return <p key={t}>{tr('detail.alarmLine',{name:targetName(t),pending:q?.pending??tr('common.unavailable'),level:chanStale?tr('detail.levelStale',{level:pendingLevelText(pendingLevel(q?.pending),locale)}):pendingLevelText(pendingLevel(q?.pending),locale),pendingBlocked:blockedText(tr,a.pending.blockedMs),pendingAlarm:a.pending.level===2?tr('detail.alarmRed'):a.pending.level===1?tr('detail.alarmYellow'):tr('detail.alarmNone'),ackPending:q?.ackPending??tr('common.unavailable'),ackBlocked:blockedText(tr,a.ack.blockedMs),ackAlarm:a.ack.level===2?tr('detail.alarmRed'):a.ack.level===1?tr('detail.alarmYellow'):tr('detail.alarmNone'),consec:p?.consecutiveReadFail??tr('common.unavailable'),consecNote:patrolStale?tr('detail.consecStaleNote'):p?.lastReadState==='unknown'?tr('detail.consecUnknownNote'):p?.lastReadState==='busy'?tr('detail.consecBusyNote'):'',failReason:p?.lastReadFailReason??'—',failAgo:p?.lastReadFailAtMs?' ('+relText(tr,p.lastReadFailAtMs,alarmNow)+')':'',lastOk:ag?.lastObservedMs?relText(tr,ag.lastObservedMs,alarmNow):tr('common.unavailable'),failed:shown(tr,c?.failed),unknown:shown(tr,c?.unknown),parked:shown(tr,c?.parked),agentValid:shown(tr,ag?.agentValid),channelOk:shown(tr,q?.channelOk),discovered:shown(tr,c?.discovered),deduped:shown(tr,c?.deduped),published:shown(tr,c?.published),consumed:shown(tr,c?.consumed),patrolMs:p?.patrolLastMs!=null?p.patrolLastMs+'ms':tr('common.unknown')})}</p>;})}
   <p>{t('detail.recoveryGuide')}</p>
  </>:null;
  const isReadFail=selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal';
  const gc=snap.communication.value?.counts?.gpt,pg=snap.patrol.value?.gpt,ga=snap.agents.value?.gpt;
  const consecV=metricValue(snap,metricDefs.gptConsecFail),totalV=metricValue(snap,metricDefs.gptReadFailTotal);
  const commStale=stale||snap.communication?.state!=='fresh';
  const readFailFacts=isReadFail?<>
   <p>{t('detail.readFailLine',{consec:consecV==null?'—':consecV,total:totalV==null?'—':totalV,note:snap.communication?.state==='off'?t('detail.sampleOffNote'):snap.communication?.state==='unavailable'?t('detail.sampleUnavailableNote'):commStale?t('detail.sampleStaleNote'):''})}</p>
   <p>{t('detail.readFailRule')}</p>
   <p>{t('detail.currentRead',{note:readStateNote(gc?.lastReadState,commStale,snap.communication?.state,locale),state:gc?.lastReadState??t('common.unavailable'),reason:gc?.lastReadReason??t('common.unavailable'),valid:shown(t,ga?.agentValid??gc?.agentValid),observed:timeText(locale,ga?.lastObservedMs??gc?.lastObservedMs)})}</p>
   <p>{t('detail.lastFailure',{reason:gc?.lastReadFailReason??t('common.unavailable'),time:gc?.lastReadFailAtMs?timeText(locale,gc.lastReadFailAtMs):t('common.unavailable'),note:gc?.lastReadFailAtMs?(isRecovered(snap.communication?.state,stale,gc?.lastReadState,consecV)?t('detail.historyRecovered'):' ('+recoveryNote(snap.communication?.state,stale,gc?.lastReadState,consecV,locale)+')'):''})}</p>
   <p>{t('detail.countSample',{state:state(t,snap.communication?.state==='off'||snap.communication?.state==='unavailable'?snap.communication.state:commStale?'stale':snap.communication.state),time:timeText(locale,snap.communication.sampledAtMs),epoch:snap.epoch,since:timeText(locale,snap.communication.value?.sinceStartedAtMs)})}</p>
   {(pg&&(validCount(pg.consecutiveReadFail)!==consecV||validCount(pg.patrolFail)!==totalV))&&<p className="a">{t('detail.countMismatch')}</p>}
   <p className="muted">{t('detail.readOnlyEvents')}</p>
  </>:null;
  facts=<article><h3>{t('metric.'+selection.id+'.label')}</h3><p className="num">{v==null?'—':def.format?def.format(v):format.number(v)}</p><p>{t('metric.'+selection.id+'.meaning')}</p>{readFailFacts}
  {queue&&<>{queueStale&&<p className="a">{t('detail.queueStale')}</p>}
  {(['gpt','muse'] as const).map(t=>{const n=snap.channel.value?.[t]?.[queue];return <p key={t}>{tr('detail.queueLine',{name:t==='gpt'?'GPT':'Muse',value:typeof n==='number'?(queueStale?tr('detail.queueLastSample',{n}):tr('common.countUnit',{n})):tr('common.unavailable')})}</p>;})}
  <p>{v==null?(queueStale?t('detail.queueUnknownStale'):t('detail.queueUnknown')):v===0?(queueStale?t('detail.queueZeroStale',{label:t('metric.'+selection.id+'.label')}):t('detail.queueZero',{label:t('metric.'+selection.id+'.label')})):(queueStale?t('detail.queueSomeStale',{n:v,label:t('metric.'+selection.id+'.label')}):t('detail.queueSome',{n:v,label:t('metric.'+selection.id+'.label')}))}</p>
  <p className="muted">{t('detail.readOnlyQueue')}</p></>}
  {flowFacts}{alarmFacts}<SampleFact name={t('detail.metricName')} sample={sample} stale={stale}/></article>;
 }else if(selection.kind==='scene'){
  const id=selection.id;
  if(id==='heartbeat'){
   const v=snap.heartbeat.value;
   facts=<article><h3>{sceneName(t,id)}</h3><p>{t('detail.hbLine',{running:shown(t,v?.running),seq:shown(t,v?.sequence),period:shown(t,v?.periodSecs)})}</p><p>{t('detail.hbTick',{ms:shown(t,v?.lastTickAgoMs)})}</p><SampleFact name="Heartbeat" sample={snap.heartbeat} stale={stale}/></article>;
  }else if(id==='channel'){
   facts=<article><h3>{sceneName(tr,id)}</h3>{(['gpt','muse'] as const).map(t=><p key={t}>{tr('detail.channelLine',{name:t==='gpt'?'GPT':'Muse',pending:shown(tr,snap.channel.value?.[t]?.pending),ack:shown(tr,snap.channel.value?.[t]?.ackPending)})}</p>)}<SampleFact name={tr('detail.channelName')} sample={snap.channel} stale={stale}/></article>;
  }else if(id==='gpt'||id==='muse'){
   const agent=snap.agents.value?.[id],patrol=snap.patrol.value?.[id];
   facts=<article><h3>{sceneName(t,id)}</h3><p>{t('detail.agentLine',{valid:shown(t,agent?.agentValid),read:timeText(locale,agent?.lastObservedMs),changed:timeText(locale,agent?.lastChangedMs)})}</p><p>{t('detail.patrolLine',{rounds:shown(t,patrol?.patrolRounds),ok:shown(t,patrol?.patrolOk),fail:shown(t,patrol?.patrolFail)})}</p><SampleFact name="Agent" sample={snap.agents} stale={stale}/><SampleFact name={t('detail.patrolName')} sample={snap.patrol} stale={stale}/></article>;
  }else{
   const target=id==='gpt-line'?'gpt':'muse',other=target==='gpt'?'muse':'gpt',v=snap.communication.value?.counts[target],out=snap.communication.value?.counts[other],q=snap.channel.value?.[target];
   facts=<article><h3>{sceneName(t,id)}</h3><p>{t('detail.linePublish',{dir:target==='gpt'?'GPT→Muse':'Muse→GPT',n:shown(t,out?.published)})}</p><p>{t('detail.lineDeliver',{dir:target==='gpt'?'Muse→GPT':'GPT→Muse',delivered:shown(t,v?.delivered),ack:shown(t,v?.ack)})}</p><p>{t('detail.lineCounts',{unknown:shown(t,v?.unknown),parked:shown(t,v?.parked),pending:shown(t,q?.pending),ack:shown(t,q?.ackPending)})}</p><SampleFact name={t('detail.commName')} sample={snap.communication} stale={stale}/><SampleFact name={t('detail.channelName')} sample={snap.channel} stale={stale}/></article>;
  }
 }else if(selection.kind==='status'){
  const it=statusItems(snap,stale,Date.now(),locale)
   .find(x=>x.id===selection.id);
  const sampleFor:Record<string,{name:string;sample?:{state:string;source:string;sampledAtMs:number|null}}>=Object.fromEntries(['patrol','forward','nudge','heartbeat','channel','gpt','muse','shell','tasks','recovery'].map(k=>[k,{name:t('detail.sampleNames.'+k),sample:k==='tasks'?{state:snap.taskMetrics?'fresh':'unavailable',source:'snapshot.taskMetrics',sampledAtMs:snap.taskMetrics?snap.generatedAtMs:null}:(snap as unknown as Record<string,{state:string;source:string;sampledAtMs:number|null}>)[k==='forward'?'channel':k]}]));
  const sf=sampleFor[selection.id];
  const n=snap.nudge?.value,r=snap.recovery?.value,sh=snap.shell?.value;
  facts=<article><h3>{it?.name??selection.id}</h3>
   <p>{t('detail.currentState',{label:it?.label??t('common.unknown'),detail:it?.detail??t('common.unavailable')})}</p>
   {selection.id==='nudge'&&<p>{t('detail.nudgeLine',{awaiting:n?.awaiting??t('detail.none'),stage:n?.stage??t('common.unavailable'),eligibility:n?.eligibility??t('common.unavailable'),idle:timeText(locale,n?.idleSinceMs),outcome:n?.lastOutcome??t('detail.none'),outcomeAt:timeText(locale,n?.lastOutcomeAtMs),reason:n?.lastReason??'—',stop:n?.stopReason??'—',consec:n?.consecutiveFailures??t('common.unavailable'),attempts:shown(t,snap.communication.value?.nudgeAttempts),delivered:shown(t,snap.communication.value?.nudgeDelivered)})}</p>}
   {selection.id==='recovery'&&<><p>{t('detail.recoveryUnclosed',{n:r?.unclosed?.length??t('common.unavailable'),list:r?.unclosed?.length?': '+r.unclosed.join('; '):''})}</p><p>{t('detail.recoveryLine',{recovering:r?.recovering===true?t('common.yes'):r?.recovering===false?t('common.no'):t('detail.recoveringUnknown'),recovered:r?.lastClearedKind==='recovered'?(r?.lastRecoveredKey??t('detail.noRecord')):t('detail.noRecoveryRecord'),cleared:r?.lastClearedKey??t('detail.noRecord'),kind:r?.lastClearedKind??t('common.unknown'),at:timeText(locale,r?.lastClearedAtMs)})}</p></>}
   {selection.id==='shell'&&<p>{tr('detail.shellLine',{avail:sh?.tools?.filter(x=>x.available).length??tr('common.unavailable'),total:sh?.tools?.length??tr('common.unavailable'),succeeded:shown(tr,sh?.succeeded),failed:shown(tr,sh?.failed),ms:sh?.latest?.durationMs!=null?sh.latest.durationMs+'ms':tr('common.unknown'),running:shown(tr,sh?.running),inFlight:shown(tr,sh?.inFlight),status:sh?.latest?.status??tr('detail.none'),exit:shown(tr,sh?.latest?.exitCode),finished:sh?.latest?.finishedAt??'—'})}</p>}
   {(selection.id==='forward'||selection.id==='channel')&&<p>{t('detail.forwardNote')}</p>}
   {sf&&<SampleFact name={sf.name} sample={sf.sample} stale={stale}/>}
   <p className="muted">{t('detail.readOnlyStatus')}</p>
  </article>;
 }else{
  facts=<><h3>{t('detail.commMetrics')}</h3><div className="metrics">{(['discovered','deduped','published','consumed','delivered','ack','pending','ackPending','failed','unknown','parked','nudgeDelivered'] as const).map(id=><Metric key={id} id={id}/>)}</div><h3>{t('detail.patrolResources')}</h3><div className="metrics">{(['cpu','memory','gptPatrol','musePatrol','patrolOk','patrolFail','gptConsecFail','gptReadFailTotal','museConsecFail'] as const).map(id=><Metric key={id} id={id}/>)}</div>{(['heartbeat','agents','patrol','channel','communication','system','shell','skill','knowledge'] as const).map(k=><SampleFact key={k} name={k} sample={snap[k]} stale={stale}/>)}</>;
 }
 return <>{facts}<h3>{t('detail.eventsTitle')}</h3>{events.length?events.map(e=><article key={e.seq}><strong>{e.seq} · {e.kind}</strong><p>{e.source} → {e.target??'—'}</p><small>{timeText(locale,e.atMs)} · {e.correlationId??'—'} · {e.reasonCode??'—'}</small></article>):<p>{selection.kind==='metric'&&(selection.id==='gptConsecFail'||selection.id==='gptReadFailTotal')?t('detail.eventsReadFailEmpty'):t('detail.eventsEmpty')}</p>}{snap.cursorGap&&<p>{t('detail.cursorGap')}</p>}</>;
}
function buildInitPrompt(t:T,role:string,p:{name:string;repository?:string;root?:string}|undefined,project:string){
 if(!project||!p||!p.repository)return t('init.missing');
 return [t('init.p1',{role,name:p.name,project,repository:p.repository||t('init.checkRepo'),rootNote:role==='Muse'&&p.root?t('init.rootNote',{root:p.root}):''}),
 t('init.p2'),t('init.p3'),role==='GPT'?t('init.p4gpt'):t('init.p4muse'),t('init.p5')].join('\n');
}
type PmStatus={available:boolean;savedNudgeEnabled:boolean|null;effectiveNudgeEnabled:boolean|null;runtimeState:'off'|'observed'|'unknown';restartRequired:boolean|null};
const pmMode=(t:T,value:boolean|null|undefined)=>value===true?t('pm.modeNudge'):value===false?t('pm.modePatrol'):t('pm.modeNa');
function PmSettings(){
 const intl=useTranslations();const t=intl as unknown as T;const rich=(intl as unknown as {rich:(k:string,v:Record<string,unknown>)=>React.ReactNode}).rich;
 const [status,setStatus]=useState<PmStatus|null>(null),[choice,setChoice]=useState<boolean|null>(null);
 const [pending,setPending]=useState(true),[message,setMessage]=useState(''),[reload,setReload]=useState(0);
 const session=useRef<AbortController|null>(null);
 useEffect(()=>{
  const controller=new AbortController();session.current=controller;
  setPending(true);setStatus(null);setChoice(null);setMessage('');
  fetch('/api/factory/settings/pm',{cache:'no-store',signal:controller.signal})
   .then(async r=>{if(!r.ok)throw Error(String(r.status));return await r.json() as PmStatus;})
   .then(s=>{if(!controller.signal.aborted){setStatus(s);setChoice(s.savedNudgeEnabled);}})
   .catch(()=>{if(!controller.signal.aborted)setMessage(t('pm.readFail'));})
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
   if(!controller.signal.aborted){setStatus(saved);setChoice(saved.savedNudgeEnabled);setMessage(t('pm.savedOk')+(saved.restartRequired===false?t('pm.savedSame'):t('pm.savedRestart')));}
  }catch{
   if(!controller.signal.aborted){setStatus(null);setChoice(null);setMessage(t('pm.saveUnconfirmed'));}
  }finally{if(!controller.signal.aborted)setPending(false);}
 }
 const disabled=pending||!status?.available;
 return <section aria-label={t('pm.title')}><h3>{t('pm.title')}</h3>
  <p>{t('pm.saved',{mode:pmMode(t,status?.savedNudgeEnabled)})}</p>
  <p>{t('pm.effective',{mode:status?.runtimeState==='off'?t('pm.runtimeOff'):pmMode(t,status?.effectiveNudgeEnabled)})}</p>
  <fieldset><legend>{t('pm.workMode')}</legend><RadioGroup.Root disabled={disabled} value={choice===null?undefined:String(choice)} onValueChange={v=>setChoice(v==='true')} aria-label={t('pm.workMode')}>
   <p><label><RadioGroup.Item value="false"/> {t('pm.modePatrol')}</label></p>
   <p><label><RadioGroup.Item value="true"/> {t('pm.modeNudge')}</label></p>
  </RadioGroup.Root></fieldset>
  <p className="muted">{rich('pm.note',{state:status?.restartRequired===true?t('pm.restartPending'):status?.restartRequired===false?t('pm.restartSame'):t('pm.restartUnknown'),code:(chunks:React.ReactNode)=><code>{chunks}</code>})}</p>
  <div className="toolbar"><Button type="button" disabled={disabled||choice===null||choice===status?.savedNudgeEnabled} onClick={save}>{t('pm.save')}</Button><Button type="button" variant="soft" color="gray" disabled={pending} onClick={()=>setReload(v=>v+1)}>{t('pm.reread')}</Button></div>
  <p role="status">{pending?t('pm.processing'):message||(!status?.available?t('pm.unavailable'):'')}</p>
 </section>;
}
type ClearDirection={target:string;cleared:number;retainedTaken:number;remaining:number;newAfterCutoff:number};
type ClearReport={status:'complete'|'complete_with_retained'|'partial'|'unknown'|'busy'|'refused';reason:string|null;cutoff:number;directions:ClearDirection[];clearedTotal:number;retainedTakenTotal:number;remainingTotal:number;newAfterCutoffTotal:number};
function ClearPending(){
 const t=useTranslations() as T;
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
   setMessage(t('clear.unconfirmed'));
  }finally{setStage('idle');}
 }
 const name=(x:string)=>x==='gpt'?t('clear.toGpt'):t('clear.toMuse');
 const headline=!report?'':report.status==='complete_with_retained'
  ?t('clear.retained')
  :report.status==='complete'?t('clear.complete')
  :report.status==='partial'?t('clear.partial')
  :report.status==='busy'?t('clear.busy')
  :report.status==='refused'?t('clear.refused')
  :t('clear.unknown');
 return <section aria-label={t('clear.title')}><h3>{t('clear.title')}</h3>
  <p className="muted">{t('clear.desc')}</p>
  {stage==='confirm'
   ?<><p>{t('clear.confirmQ')}</p><div className="toolbar">
     <Button type="button" color="red" onClick={run}>{t('clear.confirm')}</Button>
     <Button type="button" variant="soft" color="gray" onClick={()=>setStage('idle')}>{t('clear.cancel')}</Button></div></>
   :<div className="toolbar"><Button type="button" variant="soft" color="red" disabled={stage==='pending'} onClick={()=>{setReport(null);setMessage('');setStage('confirm');}}>{t('clear.clearAll')}</Button></div>}
  <p role="status">{stage==='pending'?t('clear.clearing'):message}</p>
  {report&&<><p>{headline}</p>
   {report.directions.map(d=><p key={d.target}>{t('clear.directionLine',{name:name(d.target),cleared:d.cleared,retained:d.retainedTaken,remaining:d.remaining,fresh:d.newAfterCutoff})}</p>)}
   <p>{t('clear.totalLine',{cleared:report.clearedTotal,retained:report.retainedTakenTotal,remaining:report.remainingTotal,fresh:report.newAfterCutoffTotal,reason:report.reason?' · '+report.reason:''})}</p></>}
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
 const t=useTranslations() as T;
 if(!text?.trim())return <p className="muted">{t('task.notRegistered')}</p>;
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
function durationText(t:T,ms:number){
 if(!Number.isFinite(ms)||ms<0)return '—';
 const sec=Math.floor(ms/1000),d=Math.floor(sec/86400),h=Math.floor(sec%86400/3600),min=Math.floor(sec%3600/60),s2=sec%60;
 return [d?t('common.days',{n:d}):'',h?t('common.hours',{n:h}):'',min?t('common.minutes',{n:min}):'',(!d&&!h)?t('common.seconds',{n:s2}):''].filter(Boolean).join(' ')||t('common.zeroSec');
}
function TaskDrawer({d,repository,generatedAtMs,openTasks}:{d:NonNullable<Snapshot['currentTask']>;repository?:string;generatedAtMs?:number;openTasks:()=>void}){
 const t=useTranslations() as T,locale=useLocale();
 const checks=d.checks??[];
 const section=(kind:string)=>{const rows=checks.filter(c=>c.kind===kind);
  const pass=rows.filter(c=>c.result==='Pass').length;
  return <section className="drawer-section"><div className="pair"><h4>{kind}</h4><span>{pass}/{rows.length} Pass</span></div><div className="track" aria-label={t('task.passRatio',{kind})}>{rows.length>0&&<i style={{width:percent(pass/rows.length*100)+'%'}}/>}</div>
  {rows.length?rows.map(c=><article key={c.id}><div className="pair"><span>{c.id}</span><span className={'dot '+(c.result==='Pass'?'g':c.result==='Fail'?'a':'muted')}>{c.result}</span></div><Markdown text={c.text}/>{c.evidence&&<><small>{t('task.evidence')}</small><Markdown text={c.evidence}/></>}</article>):<p className="muted">{t('task.undefined')}</p>}</section>;};
 const fact=(name:string,value?:string|number|null)=><div className="pair"><em>{name}</em><span>{value??'—'}</span></div>;
 return <><h3>{d.id} · {d.title}</h3>
 <div className="drawer-facts">{fact(t('task.status'),state(t,d.status))}{fact(t('task.assignee'),d.assignee??t('task.unassigned'))}{fact(t('task.priority'),d.priority)}
 {fact(t('task.milestone'),d.milestoneId)}{fact(t('task.branch'),d.branch)}
 <div className="pair"><em>PR</em><span>{d.prNumber?(prUrl(repository,d.prNumber)?<a href={prUrl(repository,d.prNumber)!} target="_blank" rel="noreferrer noopener">#{d.prNumber}</a>:'#'+d.prNumber):'—'}</span></div>
 {fact('revision',d.revision)}{fact(t('task.created'),timeText(locale,Date.parse(d.createdAt)))}
 {fact(t('task.updated'),timeText(locale,Date.parse(d.updatedAt)))}{fact(t('task.completed'),d.completedAt?timeText(locale,Date.parse(d.completedAt)):null)}
 {fact(d.completedAt?t('task.actualDuration'):t('task.elapsedDuration'),durationText(t,(d.completedAt?Date.parse(d.completedAt):(generatedAtMs??NaN))-Date.parse(d.createdAt)))}</div>
 <section className="drawer-section"><h4>{t('task.description')}</h4><Markdown text={d.description}/></section>
 <section className="drawer-section"><h4>{t('task.blocker')}</h4><Markdown text={d.blocker??t('task.noBlocker')}/></section>
 {d.resolutionNote&&<section className="drawer-section"><h4>{t('task.resolution')}</h4><Markdown text={d.resolutionNote}/></section>}
 {section('DoR')}{section('DoD')}
 <button className="drawer-item" onClick={openTasks}>{t('task.allTasks')}</button></>;
}

function Detail({type,task,project,close,selection,offset,setOffset,onTask,onMessage,messageId,openList,openTasks}:{type:Drawer;task:string;project:string;close:()=>void;selection:Selection;offset:number;setOffset:(v:number)=>void;onTask:(id:string)=>void;onMessage:(id:string)=>void;messageId:string;openList:()=>void;openTasks:()=>void}){
 const t=useTranslations() as T,locale=useLocale(),router=useRouter();
 const snap=useFactoryStore(s=>s.snapshot),alerts=useFactoryStore(s=>s.snapshot?.alerts),recent=useFactoryStore(s=>s.snapshot?.recentCommunications),d=useFactoryStore(s=>s.snapshot?.currentTask),projects=useFactoryStore(s=>s.snapshot?.projects),stale=useFactoryStore(s=>s.stale);
 const dialog=useRef<HTMLDialogElement>(null),opened=!!type;
 useEffect(()=>{if(!opened||!dialog.current)return;const node=dialog.current,opener=document.activeElement;if(!node.open)node.showModal();return()=>{if(node.open)node.close();if(opener instanceof HTMLElement&&opener.isConnected)opener.focus();};},[opened]);
 if(!type)return null;
 const p=projects?.find(x=>x.id===project),rows=[...new Map((recent??[]).map(r=>[r.id,r])).values()].sort((a,b)=>b.atMs-a.atMs),message=rows.find(r=>r.id===messageId);
 return <dialog ref={dialog} className="drawer" aria-labelledby="drawer-title" onCancel={e=>{e.preventDefault();close();}} onClick={e=>{if(e.target===e.currentTarget&&e.clientX<e.currentTarget.getBoundingClientRect().left)close();}}>
 <div className="drawer-head"><h2 id="drawer-title">{t('drawer.'+type)}</h2><button className="drawer-close" aria-label={t('common.close')} onClick={close}>×</button></div>
 <div className="drawer-body"><div className="drawer-meta"><Badge variant="soft" color={stale?'amber':snap?'green':'gray'}>{stale?t('common.dataStale'):snap?t('common.live'):t('common.notObtained')}</Badge><span>{t('drawer.snapshotMeta',{time:snap?new Date(snap.generatedAtMs).toLocaleString(locale):'—',n:snap?.events.length??'—'})}</span></div>
 {type==='alerts'?(!alerts?<p>{t('drawer.alertsNoData')}</p>:alerts.length?alerts.map((a,i)=><article key={i}><div className="pair"><em>{t('drawer.alertLevel')}</em><span>{t('drawer.alertNotProvided')}</span></div><div className="pair"><em>{t('drawer.alertSource')}</em><span>{t('drawer.alertNotProvided')}</span></div><div className="pair"><em>{t('drawer.alertTime')}</em><span>{t('drawer.alertNotProvided')}</span></div><div className="pair"><em>{t('drawer.alertState')}</em><span>{t('drawer.alertInList')}</span></div><div className="pair"><em>{t('drawer.alertRaw')}</em><span>{a}</span></div></article>):<p>{t('drawer.alertsEmpty')}</p>):type==='communication'?<><p className="muted">{t('drawer.commIntro',{n:rows.length})}</p>{!recent?<p>{t('drawer.commNoData')}</p>:rows.length?rows.map(r=><button className="drawer-item" key={r.id} onClick={()=>onMessage(r.id)}><div className="pair"><MessageDirection row={r}/><MessageStatus row={r}/></div><p>{r.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</p><small>{timeText(locale,r.atMs)} · {r.reasonCode??r.kind}</small></button>):<p>{t('drawer.commEmpty')}</p>}</>
 :type==='message'?<>{message?<><article><div className="pair"><em>{t('drawer.msgTime')}</em>{timeText(locale,message.atMs)}</div><div className="pair"><em>{t('drawer.msgDirection')}</em><MessageDirection row={message}/></div><div className="pair"><em>{t('drawer.msgState')}</em><MessageStatus row={message}/></div><div className="pair"><em>{t('drawer.msgTask')}</em>{(()=>{const t=message.taskId?snap?.tasks?.items.find(x=>x.id===message.taskId):undefined;return t?t.id+(t.prNumber?' · PR'+t.prNumber:''):'—';})()}</div><div className="pair"><em>{t('drawer.msgReason')}</em>{message.reasonCode??'—'}</div><div className="pair"><em>{t('drawer.msgAttempts')}</em>{message.attempts??'—'}</div><div className="pair"><em>{t('drawer.msgConfirm')}</em>{(()=>{const a=message.history?.find(h=>h.state==='attempting'),d=message.history?.find(h=>h.state==='delivered');return a&&d&&message.history!.length<20&&d.atMs>=a.atMs?t('drawer.confirmSec',{n:((d.atMs-a.atMs)/1000).toFixed(1)}):t('common.unknown');})()}</div><h3>{t('drawer.lifecycle')}</h3>{message.history?.length?message.history.map((h,i)=><div className="pair" key={i}><em>{timeText(locale,h.atMs)}</em><span>{h.state}{h.reasonCode?' · '+h.reasonCode:''}</span></div>):<p>{t('drawer.noHistory')}</p>}{message.history&&message.history.length>=20&&<small>{t('drawer.historyTruncated')}</small>}<h3>{t('drawer.msgSummary')}</h3><p>{message.preview.replace(/^\[taskId=[^\]]+\]\s*/,'')||'—'}</p><small>{t('drawer.summaryNote')}</small></article></>:<p>{t('drawer.msgGone')}</p>}<button className="drawer-item" onClick={openList}>{t('drawer.viewComm')}</button></>
 :type==='tasks'?<><h3>{t('drawer.devMetrics')}</h3><div className="metrics">{(['completed','inProgress','pendingTasks','completionRate','completedToday','cancelled','dorOk','dodOk','dorReady','dorNotReady','dorUnspecified'] as const).map(id=><Metric id={id} key={id}/>)}</div><h3>{t('drawer.taskList')}</h3>{snap?.tasks?.items.map(taskItem=><button key={taskItem.id} className="drawer-item" onClick={()=>onTask(taskItem.id)}><small>{taskItem.id} · {state(t,taskItem.status)}{taskItem.prNumber?' · PR '+taskItem.prNumber:''}</small><p>{taskItem.title}</p></button>)}{snap?.tasks&&snap.tasks.total>snap.tasks.limit&&<div className="pair"><Button size="1" disabled={offset===0} onClick={()=>setOffset(Math.max(0,offset-snap.tasks!.limit))}>{t('drawer.prevPage')}</Button><small>{snap.tasks.offset+1}–{snap.tasks.offset+snap.tasks.items.length} / {snap.tasks.total}</small><Button size="1" disabled={offset+snap.tasks.limit>=snap.tasks.total} onClick={()=>setOffset(offset+snap.tasks!.limit)}>{t('drawer.nextPage')}</Button></div>}</>
 :type==='metric'?<MetricDetail selection={selection}/>
 :type==='settings'?<Tabs.Root defaultValue="project"><Tabs.List aria-label={t('drawer.tabsAria')}><Tabs.Trigger value="project">{t('drawer.tabProject')}</Tabs.Trigger><Tabs.Trigger value="agent">{t('drawer.tabAgent')}</Tabs.Trigger><Tabs.Trigger value="pm">{t('drawer.tabPm')}</Tabs.Trigger><Tabs.Trigger value="channel">{t('drawer.tabChannel')}</Tabs.Trigger><Tabs.Trigger value="language">{t('drawer.tabLanguage')}</Tabs.Trigger></Tabs.List><Tabs.Content value="project" forceMount><div className="pair"><em>{t('drawer.project')}</em><span>{p?.name??t('drawer.noProject')}</span></div><div className="pair"><em>{t('drawer.projectId')}</em><span>{project||t('drawer.notSelected')}</span></div><div className="pair"><em>{t('drawer.repository')}</em><span>{p?.repository??t('drawer.repoMissing')}</span></div><div className="pair"><em>{t('drawer.localRoot')}</em><span>{p?.root??t('drawer.rootMissing')}</span></div>{(!project||!p?.repository)&&<p className="a">{t('drawer.positionMissing')}</p>}</Tabs.Content><Tabs.Content value="agent" forceMount><p className="muted">{t('drawer.agentNote')}</p>{['GPT','Muse'].map(role=>{const prompt=buildInitPrompt(t,role,p,project);return <div key={role}><details className="prompt-fold"><summary>{t('drawer.promptSummary',{role})}</summary><TextArea readOnly rows={10} style={{width:'100%'}} value={prompt} aria-label={t('drawer.promptAria',{role})}/><Button variant="soft" disabled={!project||!p?.repository} onClick={()=>navigator.clipboard.writeText(prompt).then(()=>alert(t('drawer.copied',{role}))).catch(()=>alert(t('drawer.copyFail')))}>{t('drawer.copyPrompt',{role})}</Button></details></div>})}</Tabs.Content><Tabs.Content value="pm" forceMount><PmSettings/></Tabs.Content><Tabs.Content value="channel" forceMount><ClearPending/></Tabs.Content><Tabs.Content value="language" forceMount><h3>{t('drawer.language')}</h3><p className="muted">{t('drawer.languageDesc')}</p><RadioGroup.Root value={locale} onValueChange={v=>{document.cookie='NEXT_LOCALE='+v+'; path=/; max-age=31536000; samesite=lax';router.refresh();}} aria-label={t('drawer.language')}><p><label><RadioGroup.Item value="en"/> English</label></p><p><label><RadioGroup.Item value="zh-CN"/> 简体中文</label></p></RadioGroup.Root></Tabs.Content></Tabs.Root>
 :d?.id===task?<TaskDrawer d={d} repository={p?.repository} generatedAtMs={snap?.generatedAtMs} openTasks={openTasks}/>:<p>{t('drawer.waitingTask',{task})}</p>}
 </div></dialog>
}
function Clock(){const locale=useLocale();const [now,setNow]=useState('—');useEffect(()=>{const tick=()=>setNow(new Date().toLocaleTimeString(locale,{hour12:false}));tick();const t=setInterval(tick,1000);return()=>clearInterval(t);},[locale]);return <time>{now}</time>}
export default function Factory(){
 const t=useTranslations() as T;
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
 const toggleFull=async()=>{try{if(document.fullscreenElement)await document.exitFullscreen();else await document.documentElement.requestFullscreen();}catch{alert(t('header.fullscreenFail'));}};
 return <OpenDetail.Provider value={openMetric}><div className="factory"><header className="header"><div className="row brand-wrap"><svg className="logo" viewBox="0 0 48 42" aria-hidden="true"><defs><linearGradient id="factory-logo-blue"><stop stopColor="#52edfa"/><stop offset="1" stopColor="#4077ff"/></linearGradient></defs><path fill="none" stroke="url(#factory-logo-blue)" strokeWidth="4" d="M3 34V17L14 8v26M34 34V8l11 9v17M0 26H48M14 10Q24 30 34 10M24 20v6"/></svg><div className="brand">Bridge <small>2.0</small></div></div><strong>{t('header.factory')}</strong><Select.Root value={project||undefined} onValueChange={select}><Select.Trigger className="project" aria-label={t('header.projectAria')} placeholder={t('header.projectPlaceholder')}/><Select.Content>{projects?.map(p=><Select.Item key={p.id} value={p.id}>{p.name}</Select.Item>)}</Select.Content></Select.Root><small className={'push '+(stale?'a':'muted')}>{stale?t('common.dataStale'):projects?t('header.snapshotConnected'):t('header.loading')}</small><Clock/><button title={t('header.alerts')} className="header-icon" aria-label={t('header.alertsAria',{n:alertCount??t('common.unknown')})} onClick={()=>setDrawer('alerts')}><Icon name="bell"/>{!!alertCount&&<sup/>}</button><button title={t('header.settings')} className="header-icon" aria-label={t('header.settings')} onClick={()=>setDrawer('settings')}><Icon name="gear"/></button><button title={t('header.fullscreen')} className="header-icon" aria-label={t('header.fullscreenAria')} onClick={toggleFull}><Icon name="full"/></button></header><StatusBar/><main className="factory-grid"><Tasks onTask={onTask} open={openTasks}/><Scene onMessage={onMessage}/><Communication open={()=>openMetric({kind:'overview'})}/><Current onOpen={onTask} selected={task}/><Runtime open={()=>openMetric({kind:'overview'})}/><RecentCommunications open={openList} onMessage={onMessage} onTask={onTask}/></main><Detail selection={selection} type={drawer} project={project} task={task} close={close} offset={offset} setOffset={setOffset} onTask={onTask} onMessage={onMessage} messageId={messageId} openList={openList} openTasks={openTasks}/></div></OpenDetail.Provider>
}
