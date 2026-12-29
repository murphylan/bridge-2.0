// 0116 §19.3 + PR92 rework: node lib/readfail.test.ts
import assert from 'node:assert';
import {validCount,gptReadFail,isGptReadFailEvent,readStateNote,isRecovered,recoveryNote,newestFirst} from './readfail.ts';
const snap=(consec:unknown,total:unknown,muse=0,failed=0)=>({state:'fresh',value:{counts:{gpt:{consecutiveReadFail:consec,patrolFail:total,failed},muse:{consecutiveReadFail:muse,patrolFail:muse}}}});
// 0/0 -> fail,fail 2/2 -> Busy 2/2 -> Unknown 2/2 -> ok 0/2 -> fail 1/3
assert.deepEqual(gptReadFail(snap(0,0)),{consec:0,total:0});
assert.deepEqual(gptReadFail(snap(2,2)),{consec:2,total:2});
assert.deepEqual(gptReadFail(snap(0,2)),{consec:0,total:2});
assert.deepEqual(gptReadFail(snap(1,3)),{consec:1,total:3});
assert.deepEqual(gptReadFail(snap(1,3,9,7)),{consec:1,total:3});
assert.deepEqual(gptReadFail(snap(null,3)),{consec:null,total:3});
assert.deepEqual(gptReadFail(snap(1,undefined)),{consec:1,total:null});
assert.deepEqual(gptReadFail(snap(-1,1.5)),{consec:null,total:null});
assert.deepEqual(gptReadFail({state:'off',value:null}),{consec:null,total:null});
assert.deepEqual(gptReadFail({state:'unavailable',value:null}),{consec:null,total:null});
assert.deepEqual(gptReadFail(undefined),{consec:null,total:null});
assert.equal(validCount(0),0);assert.equal(validCount('2'),null);
// Event isolation + newest first (atMs desc, seq tiebreak, no mutation).
assert.equal(isGptReadFailEvent({source:'patrol',target:'gpt',kind:'patrol_fail'}),true);
for(const e of [{source:'patrol',target:'muse',kind:'patrol_fail'},{source:'patrol',target:'gpt',kind:'patrol_ok'},{source:'communication',target:'gpt',kind:'failed'}])
 assert.equal(isGptReadFailEvent(e),false,JSON.stringify(e));
const evs=[{seq:1,atMs:100},{seq:3,atMs:300},{seq:2,atMs:300},{seq:4,atMs:200}];
assert.deepEqual(newestFirst(evs).map(e=>e.seq),[3,2,4,1]);
assert.deepEqual(evs.map(e=>e.seq),[1,3,2,4]);
// Sample-state notes: off/unavailable distinct from stale.
assert.match(readStateNote('ok',true,'off'),/off/);
assert.match(readStateNote('ok',true,'unavailable'),/unavailable/);
assert.match(readStateNote('ok',true,'fresh'),/过期/);
assert.match(readStateNote('busy',false,'fresh'),/Busy/);
assert.match(readStateNote('unknown',false,'fresh'),/未知/);
// Recovered ONLY fresh + ok + consec 0.
assert.equal(isRecovered('fresh',false,'ok',0),true);
assert.equal(recoveryNote('fresh',false,'ok',0),'当前已恢复');
for(const [s,st,lr,c] of [['fresh',true,'ok',0],['stale',false,'ok',0],['off',false,'ok',0],
 ['unavailable',false,'ok',0],['fresh',false,'busy',0],['fresh',false,'unknown',0],
 ['fresh',false,'failure',0],['fresh',false,'ok',1],['fresh',false,'ok',null],
 ['fresh',false,undefined,0]] as const){
 assert.equal(isRecovered(s,st,lr,c),false,JSON.stringify([s,st,lr,c]));
 assert.doesNotMatch(recoveryNote(s,st,lr,c),/^当前已恢复$/,JSON.stringify([s,st,lr,c]));
}
assert.match(recoveryNote('off',false,'ok',0),/off/);
assert.match(recoveryNote('unavailable',false,'ok',0),/unavailable/);
assert.match(recoveryNote('fresh',true,'ok',0),/过期/);
console.log('readfail tests ok');
