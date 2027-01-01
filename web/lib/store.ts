import {create} from 'zustand';

export type Task={id:string;title:string;description:string;priority?:number;status:string;assignee?:string;branch?:string;prNumber?:number;blocker?:string;milestoneId?:string;resolutionNote?:string;revision:number;createdAt:string;completedAt?:string;startedAt?:string;updatedAt:string};
export type Check={id:string;kind:string;text:string;result:string;evidence?:string};
// TaskDetail uses serde(flatten) in the existing REST contract.
export type TaskDetail=Task & {checks:Check[]};
export type Counts={published:number;discovered?:number;deduped?:number;consumed?:number;patrolLastMs?:number|null;attempts:number;delivered:number;failed:number;unknown:number;parked:number;ack:number;patrolRounds:number;patrolOk:number;patrolFail:number;consecutiveReadFail?:number|null;lastReadState?:string|null;lastReadReason?:string|null;lastReadFailReason?:string|null;lastReadFailAtMs?:number|null;publishFail:number;pending:number|null;ackPending:number|null;channelAtMs:number|null;channelOk?:boolean;agentValid?:boolean;lastObservedMs?:number;lastChangedMs?:number};
export type Sample<T>={state:'fresh'|'stale'|'off'|'unavailable';sampledAtMs:number|null;source:string;value:T|null};
export type Event={seq:number;kind:string;source:string;target?:string;correlationId?:string;atMs:number;reasonCode?:string};
type Metrics={total:number;pending:number;inProgress:number;completed:number;cancelled:number;completionRate:number|null;completedTodayUtc:number;dor:{total:number;pass:number;pending:number;fail:number};dod:{total:number;pass:number;pending:number;fail:number};dorReadyTasks:number;dorNotReadyTasks:number;dorUnspecifiedTasks:number};
export type ShellValue={total?:number;succeeded?:number;failed?:number;running?:number;inFlight?:number;tools?:{name:string;available:boolean;path?:string|null}[];latest?:{requestId?:string;projectId?:string;status?:string;exitCode?:number|null;durationMs?:number|null;notifyStatus?:string;finishedAt?:string|null}|null};
export type NudgeStatus={enabled?:boolean|null;awaiting?:string|null;eligibility?:string|null;stage?:string|null;idleSinceMs?:number|null;lastOutcome?:string|null;lastOutcomeAtMs?:number|null;lastReason?:string|null;stopReason?:string|null;updatedAtMs?:number|null;consecutiveFailures?:number|null};
export type RecoveryStatus={unclosed?:string[];recovering?:boolean|null;lastRecoveredKey?:string|null;lastRecoveredAtMs?:number|null;lastClearedKey?:string|null;lastClearedAtMs?:number|null;lastClearedKind?:string|null};
export type Snapshot={generatedAtMs:number;epoch:string;eventCursor:number;cursorGap:boolean;projects:{id:string;name:string;repository?:string;root?:string}[];selectedProjectId:string|null;tasks:{items:Task[];total:number;limit:number;offset:number}|null;taskMetrics:Metrics|null;recommendedTaskId:string|null;currentTask:TaskDetail|null;activeTask?:TaskDetail|null;heartbeat:Sample<{running:boolean;sequence:number;periodSecs:number;lastTickAgoMs:number|null}>;agents:Sample<Record<string,Counts>>;patrol:Sample<Record<string,Counts>>;channel:Sample<Record<string,Counts>>;communication:Sample<{counts:Record<string,Counts>;nudgeAttempts:number;nudgeDelivered:number;sinceStartedAtMs:number}>;system:Sample<{cpuPct:number|null;memPct:number|null;scope:string}>;shell:Sample<ShellValue>;nudge?:Sample<NudgeStatus>;recovery?:Sample<RecoveryStatus>;skill:Sample<unknown>;knowledge:Sample<{exists:boolean;modifiedAtMs:number|null}>;alerts:string[];events:Event[];recentCommunications:{id:string;target:string;kind:string;state:string;preview:string;atMs:number;reasonCode?:string|null;taskId?:string;attempts?:number;history?:{state:string;atMs:number;reasonCode?:string|null}[]}[];collaboration?:{desired:string;effective:string};version:string;pid:number;uptimeMs:number};
const equal=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b);
type FactoryState={snapshot:Snapshot|null;stale:boolean;pulses:Event[];epochReset:number;apply:(next:Snapshot,reset:boolean)=>void;markStale:()=>void;clearProject:()=>void;clearPulses:()=>void};
export const useFactoryStore=create<FactoryState>((set,get)=>({
 snapshot:null,stale:false,pulses:[],epochReset:0,
 apply:(next,reset)=>{
  const previous=get().snapshot;
  const baseline=reset||get().stale||!previous||previous.epoch!==next.epoch||next.cursorGap;
  const pulses=baseline?[]:Array.from(new Map(next.events.filter(e=>e.seq>(previous?.eventCursor??0)).map(e=>[e.kind+':'+(e.target??''),e])).values()).slice(-16);
  if(!baseline&&previous&&next.heartbeat?.state==='fresh'&&previous.heartbeat?.state==='fresh'&&next.heartbeat.value&&previous.heartbeat.value&&next.heartbeat.value.sequence>previous.heartbeat.value.sequence){
   pulses.push({seq:next.heartbeat.value.sequence,kind:'heartbeat',source:'heartbeat',atMs:next.generatedAtMs});
  }
  // Reuse unchanged slice references; snapshots retain real values and cursor.
  const merged={...next};
  if(previous)for(const key of Object.keys(next) as (keyof Snapshot)[]){
   if(equal(previous[key],next[key]))Object.assign(merged,{[key]:previous[key]});
  }
  set({snapshot:merged,stale:false,pulses,epochReset:get().epochReset+(baseline?1:0)});
 },
 markStale:()=>set({stale:true,pulses:[]}),
 clearProject:()=>{const s=get().snapshot;if(s)set({snapshot:{...s,selectedProjectId:null,tasks:null,taskMetrics:null,currentTask:null,activeTask:null,recommendedTaskId:null},pulses:[]})},
 clearPulses:()=>set({pulses:[]})
}));
