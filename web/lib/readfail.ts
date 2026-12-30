// 0116 §19: GPT read-failure metrics, web-only pure helpers.
// Values come from communication.value.counts.gpt in one snapshot;
// the page never derives counts from events, exit codes or deltas.
export type ReadFailSample={state?:string;value?:{counts?:Record<string,{consecutiveReadFail?:unknown;patrolFail?:unknown}|undefined>}|null}|undefined|null;
export const validCount=(v:unknown):number|null=>
 typeof v==='number'&&Number.isSafeInteger(v)&&v>=0?v:null;
// Independent nulls: a missing/invalid field shows —, never 0, and
// never borrows the other metric or the bidirectional aggregate.
export function gptReadFail(comm:ReadFailSample):{consec:number|null;total:number|null}{
 if(!comm||comm.state==='off'||comm.state==='unavailable')return{consec:null,total:null};
 const g=comm.value?.counts?.gpt;
 return{consec:validCount(g?.consecutiveReadFail),total:validCount(g?.patrolFail)};
}
export type ReadFailEvent={source?:string;target?:string;kind?:string;atMs?:number;seq?:number};
// §19.2.4: strict event isolation, checked before generic branches.
export const isGptReadFailEvent=(e:ReadFailEvent):boolean=>
 e.source==='patrol'&&e.target==='gpt'&&e.kind==='patrol_fail';
// Drawer events newest first: atMs desc, seq desc as tiebreak.
// Returns a copy; never mutates the snapshot event list.
export function newestFirst<T extends ReadFailEvent>(events:readonly T[]):T[]{
 return [...events].sort((a,b)=>((b.atMs??0)-(a.atMs??0))||((b.seq??0)-(a.seq??0)));
}
// Sample-state aware note. off/unavailable are NOT stale and never
// imply recovery; stale is last-sample only.
export function readStateNote(lastReadState:unknown,stale:boolean,sampleState?:unknown):string{
 if(sampleState==='off')return'通信样本已关闭（off），当前读取状态不可得';
 if(sampleState==='unavailable')return'通信样本不可得（unavailable），当前读取状态不可得';
 if(stale||(sampleState!==undefined&&sampleState!=='fresh'))return'过期（最后采样）';
 if(lastReadState==='busy')return'Busy（计数保持）';
 if(lastReadState==='unknown')return'当前未知（保留上次计数）';
 if(lastReadState==='failure')return'当前读取失败';
 if(lastReadState==='ok')return'当前读取正常';
 return'当前读取状态不可得';
}
// "当前已恢复" ONLY when the communication sample is fresh, the last
// read state is ok and the consecutive count is exactly 0. Busy,
// unknown, failure, stale, off and unavailable never count.
export function isRecovered(sampleState:unknown,stale:boolean,lastReadState:unknown,consec:number|null):boolean{
 return sampleState==='fresh'&&!stale&&lastReadState==='ok'&&consec===0;
}
export function recoveryNote(sampleState:unknown,stale:boolean,lastReadState:unknown,consec:number|null):string{
 if(isRecovered(sampleState,stale,lastReadState,consec))return'当前已恢复';
 if(sampleState==='off')return'样本已关闭（off），不代表当前已恢复';
 if(sampleState==='unavailable')return'样本不可得（unavailable），不代表当前已恢复';
 if(stale||sampleState!=='fresh')return'过期（最后采样），不代表当前已恢复';
 if(lastReadState==='busy')return'Busy（计数保持），不代表当前已恢复';
 if(lastReadState==='unknown')return'当前未知（保留上次计数），不代表当前已恢复';
 if(lastReadState==='failure')return'当前读取失败，尚未恢复';
 if(lastReadState==='ok')return consec==null?'当前读取正常，连续计数不可得':'当前读取正常，连续计数尚未归零';
 return'当前读取状态不可得，不代表当前已恢复';
}
