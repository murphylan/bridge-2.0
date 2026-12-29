// 0116 boundary tests: node lib/alarm.test.ts (see package.json test).
import assert from 'node:assert';
import {pendingLevel, durationLevel, heartbeatCountdown, trackQueue} from './alarm.ts';
// Pending grading boundaries, per direction (pure fn = isolation).
for (const [n, level] of [[0,0],[2,0],[3,1],[4,1],[5,2],[10,2],[11,3],[99,3]] as const)
  assert.equal(pendingLevel(n), level, `pending ${n}`);
assert.equal(pendingLevel(null), null);
assert.equal(pendingLevel(undefined), null);
assert.equal(pendingLevel(-1), null);
// Direction isolation: grading one direction never affects the other.
assert.equal(pendingLevel(11), 3); assert.equal(pendingLevel(0), 0);
// Duration alarm boundaries.
assert.equal(durationLevel(29999), 0);
assert.equal(durationLevel(30000), 1);
assert.equal(durationLevel(59999), 1);
assert.equal(durationLevel(60000), 2);
assert.equal(durationLevel(null), 0);
// Heartbeat: real 0 at deadline, overdue after another period,
// stale/missing never simulated.
const hb = (ago: number, state = 'fresh') =>
  ({state, sampledAtMs: 100000, value: {running: true, periodSecs: 5, lastTickAgoMs: ago}});
assert.deepEqual(heartbeatCountdown(hb(0), 104000), {secs: 1, overdue: false});
assert.deepEqual(heartbeatCountdown(hb(0), 105000), {secs: 0, overdue: false});
assert.deepEqual(heartbeatCountdown(hb(0), 110001), {secs: 0, overdue: true});
assert.deepEqual(heartbeatCountdown(hb(0, 'stale'), 100000), {secs: null, overdue: false});
assert.deepEqual(heartbeatCountdown(undefined, 100000), {secs: null, overdue: false});
// ACK-only backlog alarms independently of pending.
let ackQ = trackQueue(null, 'e', true, 1, 0, 0);
ackQ = trackQueue(ackQ.track, 'e', true, 1, 0, 30000);
assert.equal(ackQ.level, 1);
ackQ = trackQueue(ackQ.track, 'e', true, 1, 0, 60000);
assert.equal(ackQ.level, 2);
// Progress / clearing resets; stale resets and shows unavailable.
ackQ = trackQueue(ackQ.track, 'e', true, 1, 1, 61000);
assert.equal(ackQ.level, 0);
const stale = trackQueue(ackQ.track, 'e', false, 1, 1, 200000);
assert.deepEqual([stale.backlog, stale.blockedMs, stale.level], [null, null, 0]);
const resumed = trackQueue(stale.track, 'e', true, 1, 1, 200000);
assert.equal(resumed.blockedMs, 0);
assert.equal(trackQueue(null, 'e', true, undefined, 0, 0).backlog, null);
console.log('alarm boundary tests ok');
