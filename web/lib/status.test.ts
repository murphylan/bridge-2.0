// 0118 status mapping tests: node lib/status.test.ts
import assert from 'node:assert';
import {deriveStatuses, type StatusInput} from './status.ts';
const sample = <T,>(value: T) =>
  ({state: 'fresh', sampledAtMs: 100000, value});
const counts = (over = {}) => ({
  pending: 0, ackPending: 0, channelOk: true, agentValid: true,
  consecutiveReadFail: 0, lastReadState: 'ok', lastObservedMs: 99000,
  patrolRounds: 10, unknown: 0, parked: 0, ...over});
const base = (): StatusInput => ({
  stale: false, now: 100000, forwardLevel: 0,
  heartbeat: sample({running: true, sequence: 7, periodSecs: 5, lastTickAgoMs: 1000}),
  channel: sample({gpt: counts(), muse: counts()}),
  patrol: sample({gpt: counts(), muse: counts()}),
  communication: sample({counts: {gpt: counts(), muse: counts()},
    nudgeAttempts: 1, nudgeDelivered: 1}),
  shell: sample({total: 3, running: 0, inFlight: 0,
    tools: [{name: 'git', available: true}],
    latest: {status: 'succeeded', exitCode: 0}}),
  nudge: sample({enabled: true, awaiting: null, stage: 'standby',
    stopReason: 'legal_reply', updatedAtMs: 99000,
    consecutiveFailures: 0}),
  recovery: sample({unclosed: [], recovering: null}),
  taskMetrics: {inProgress: 1, pending: 2, completed: 32},
});
// Case 1: healthy ten items, PM three first.
{
  const s = deriveStatuses(base());
  assert.equal(s.length, 10);
  assert.deepEqual(s.slice(0, 3).map(x => x.id),
    ['patrol', 'forward', 'nudge']);
  assert.ok(s.every(x => x.tone === 'ok' || x.tone === 'run'));
  assert.equal(s[2].label, '待命');
}
// Case 2: Busy is run not alarm; forward 30s warn, channel stays ok.
{
  const inp = base(); inp.forwardLevel = 1;
  inp.communication!.value!.counts.gpt =
    counts({lastReadState: 'busy', consecutiveReadFail: 0});
  const s = deriveStatuses(inp);
  assert.equal(s.find(x => x.id === 'gpt')!.tone, 'run');
  assert.equal(s.find(x => x.id === 'forward')!.tone, 'warn');
  assert.equal(s.find(x => x.id === 'channel')!.tone, 'ok');
  assert.equal(s.find(x => x.id === 'patrol')!.tone, 'ok');
}
// Case 3: stale turns sample-backed items grey, keeps detail note.
{
  const inp = base(); inp.stale = true;
  const s = deriveStatuses(inp);
  assert.ok(s.every(x => x.tone === 'unknown'));
}
// Case 4: nudge disabled shows 未启用; unknown outcome warns.
{
  const inp = base();
  inp.nudge = sample({enabled: false, stage: 'disabled',
    updatedAtMs: 99000});
  assert.equal(deriveStatuses(inp)[2].label, '未启用');
  inp.nudge = sample({enabled: true, stage: 'unknown', awaiting: 'gpt',
    lastOutcome: 'unknown', lastReason: 'echo_missing',
    updatedAtMs: 99000, lastOutcomeAtMs: 99000, consecutiveFailures: 1});
  const n = deriveStatuses(inp)[2];
  assert.equal(n.tone, 'warn');
  assert.ok(n.detail.includes('echo_missing'));
  // F01: current failed outcome warns (never 执行中), >=3 blocks;
  // a later waiting/standby projection supersedes history.
  inp.nudge = sample({enabled: true, stage: 'failed', awaiting: 'gpt',
    lastOutcome: 'failed', lastReason: 'prewrite', updatedAtMs: 99000,
    lastOutcomeAtMs: 99000, consecutiveFailures: 3});
  const f = deriveStatuses(inp)[2];
  assert.equal(f.tone, 'warn'); assert.ok(f.detail.includes('连续失败 3'));
  inp.nudge = sample({enabled: true, stage: 'waiting', awaiting: 'gpt',
    lastOutcome: 'failed', updatedAtMs: 99500, lastOutcomeAtMs: 99000,
    consecutiveFailures: 1, idleSinceMs: 96000});
  assert.equal(deriveStatuses(inp)[2].tone, 'run');
  inp.nudge = sample({enabled: true, stage: 'standby', awaiting: null,
    lastOutcome: 'failed', stopReason: 'legal_reply',
    updatedAtMs: 99500, lastOutcomeAtMs: 99000, consecutiveFailures: 0});
  assert.equal(deriveStatuses(inp)[2].label, '待命');
  // F03: uninitialized (no updatedAtMs) is grey unknown, not 待命.
  inp.nudge = sample({enabled: true, stage: 'standby'});
  const u = deriveStatuses(inp)[2];
  assert.equal(u.tone, 'unknown'); assert.equal(u.label, '未知');
}
// Case 5: one failed shell command is not executor failure;
// unclosed recovery warns with 待确认 wording; read failure >=3 bad.
{
  const inp = base();
  inp.shell!.value!.latest = {status: 'failed', exitCode: 1};
  inp.recovery = sample({unclosed: ['unknown:gpt:reason'], recovering: null});
  inp.communication!.value!.counts.muse =
    counts({lastReadState: 'failure', consecutiveReadFail: 3});
  const s = deriveStatuses(inp);
  assert.equal(s.find(x => x.id === 'shell')!.tone, 'ok');
  assert.equal(s.find(x => x.id === 'recovery')!.tone, 'warn');
  assert.ok(s.find(x => x.id === 'recovery')!.detail.includes('异常状态待确认'));
  // Alert removal by parking is disposition, not recovery success.
  inp.recovery = sample({unclosed: [], recovering: false,
    lastClearedKey: 'unknown:gpt', lastClearedKind: 'disposition'});
  const rec = deriveStatuses(inp).find(x => x.id === 'recovery')!;
  assert.ok(rec.detail.includes('最近处置'));
  assert.ok(rec.detail.includes('非恢复成功'));
  assert.ok(!rec.detail.includes('最近恢复'));
  const muse = s.find(x => x.id === 'muse')!;
  assert.equal(muse.tone, 'bad');
  assert.ok(muse.detail.includes('Muse 读取失败'));
}
console.log('status mapping tests ok');
