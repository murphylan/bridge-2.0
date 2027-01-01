import {translate} from './messages.ts';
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
export function readStateNote(lastReadState:unknown,stale:boolean,sampleState?:unknown,locale?:string):string{
 if(sampleState==='off')return translate(locale,'readfail.off');
 if(sampleState==='unavailable')return translate(locale,'readfail.unavailable');
 if(stale||(sampleState!==undefined&&sampleState!=='fresh'))return translate(locale,'readfail.stale');
 if(lastReadState==='busy')return translate(locale,'readfail.busy');
 if(lastReadState==='unknown')return translate(locale,'readfail.unknown');
 if(lastReadState==='failure')return translate(locale,'readfail.failure');
 if(lastReadState==='ok')return translate(locale,'readfail.ok');
 return translate(locale,'readfail.na');
}
// "当前已恢复" ONLY when the communication sample is fresh, the last
// read state is ok and the consecutive count is exactly 0. Busy,
// unknown, failure, stale, off and unavailable never count.
export function isRecovered(sampleState:unknown,stale:boolean,lastReadState:unknown,consec:number|null):boolean{
 return sampleState==='fresh'&&!stale&&lastReadState==='ok'&&consec===0;
}
export function recoveryNote(sampleState:unknown,stale:boolean,lastReadState:unknown,consec:number|null,locale?:string):string{
 if(isRecovered(sampleState,stale,lastReadState,consec))return translate(locale,'readfail.recovered');
 if(sampleState==='off')return translate(locale,'readfail.recOff');
 if(sampleState==='unavailable')return translate(locale,'readfail.recUnavailable');
 if(stale||sampleState!=='fresh')return translate(locale,'readfail.recStale');
 if(lastReadState==='busy')return translate(locale,'readfail.recBusy');
 if(lastReadState==='unknown')return translate(locale,'readfail.recUnknown');
 if(lastReadState==='failure')return translate(locale,'readfail.recFailure');
 if(lastReadState==='ok')return consec==null?translate(locale,'readfail.recOkNoCount'):translate(locale,'readfail.recOkNotZero');
 return translate(locale,'readfail.recNa');
}
