// 0116 §19.3 controlled-sample sequence: node lib/readfail.test.ts
import assert from 'node:assert';
import {validCount,gptReadFail,isGptReadFailEvent,readStateNote} from './readfail.ts';
const snap=(consec:unknown,total:unknown,muse=0,failed=0)=>({state:'fresh',value:{counts:{gpt:{consecutiveReadFail:consec,patrolFail:total,failed},muse:{consecutiveReadFail:muse,patrolFail:muse}}}});
// 0/0 -> fail,fail 2/2 -> Busy 2/2 -> Unknown 2/2 -> ok 0/2 -> fail 1/3
assert.deepEqual(gptReadFail(snap(0,0)),{consec:0,total:0});
assert.deepEqual(gptReadFail(snap(2,2)),{consec:2,total:2});
assert.deepEqual(gptReadFail(snap(2,2)),{consec:2,total:2}); // busy: backend holds
assert.deepEqual(gptReadFail(snap(2,2)),{consec:2,total:2}); // unknown: backend holds
assert.deepEqual(gptReadFail(snap(0,2)),{consec:0,total:2}); // recovery zeroes consec only
assert.deepEqual(gptReadFail(snap(1,3)),{consec:1,total:3});
// Muse / forwarding-failure isolation: GPT numbers unchanged.
assert.deepEqual(gptReadFail(snap(1,3,9,7)),{consec:1,total:3});
// Missing / invalid / off / unavailable: independent —, never 0.
assert.deepEqual(gptReadFail(snap(null,3)),{consec:null,total:3});
assert.deepEqual(gptReadFail(snap(1,undefined)),{consec:1,total:null});
assert.deepEqual(gptReadFail(snap(-1,1.5)),{consec:null,total:null});
assert.deepEqual(gptReadFail({state:'off',value:null}),{consec:null,total:null});
assert.deepEqual(gptReadFail({state:'unavailable',value:null}),{consec:null,total:null});
assert.deepEqual(gptReadFail(undefined),{consec:null,total:null});
assert.equal(validCount(0),0);assert.equal(validCount('2'),null);
assert.equal(validCount(Number.MAX_SAFE_INTEGER+1),null);
// Event isolation: only patrol/gpt/patrol_fail.
assert.equal(isGptReadFailEvent({source:'patrol',target:'gpt',kind:'patrol_fail'}),true);
for(const e of [{source:'patrol',target:'muse',kind:'patrol_fail'},{source:'patrol',target:'gpt',kind:'patrol_ok'},{source:'communication',target:'gpt',kind:'failed'},{source:'patrol',target:'gpt',kind:'patrol_busy'}])
 assert.equal(isGptReadFailEvent(e),false,JSON.stringify(e));
assert.match(readStateNote('busy',false),/Busy/);
assert.match(readStateNote('unknown',false),/未知/);
assert.match(readStateNote('ok',true),/过期/);
console.log('readfail tests ok');
