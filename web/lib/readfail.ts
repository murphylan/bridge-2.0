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
export type ReadFailEvent={source?:string;target?:string;kind?:string};
// §19.2.4: strict event isolation, checked before generic branches.
export const isGptReadFailEvent=(e:ReadFailEvent):boolean=>
 e.source==='patrol'&&e.target==='gpt'&&e.kind==='patrol_fail';
export function readStateNote(lastReadState:unknown,stale:boolean):string{
 if(stale)return'过期（最后采样）';
 if(lastReadState==='busy')return'Busy（计数保持）';
 if(lastReadState==='unknown')return'当前未知（保留上次计数）';
 if(lastReadState==='failure')return'当前读取失败';
 if(lastReadState==='ok')return'当前读取正常';
 return'当前读取状态不可得';
}
