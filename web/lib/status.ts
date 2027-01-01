import {heartbeatCountdown} from './alarm.ts';
import {translate} from './messages.ts';
// 0118 ten-item core-function status mapping (frozen design).
// Pure frontend mapping over the real snapshot plus the backend
// read-only nudge/recovery projection. No simulated data: missing
// or stale inputs yield grey unknown, never a fabricated state.
// Busy/waiting/deferral never alarm; cumulative failures never
// judge current state; forwarding reuses the 30s/60s no-progress
// levels computed by alarm.ts (passed in as forwardLevel).
export type Tone = 'ok' | 'run' | 'warn' | 'bad' | 'unknown';
export type StatusItem = {
  id: string; name: string; tone: Tone; label: string; detail: string;
};
type CountsLike = {
  pending?: number | null; ackPending?: number | null;
  channelOk?: boolean | null; agentValid?: boolean | null;
  consecutiveReadFail?: number | null; lastReadState?: string | null;
  lastObservedMs?: number | null; patrolRounds?: number;
  unknown?: number; parked?: number;
};
type SampleLike<T> = {state: string; sampledAtMs: number | null; value: T | null};
export type StatusInput = {
  stale: boolean; now: number; forwardLevel: 0 | 1 | 2; locale?: string;
  heartbeat?: SampleLike<{running: boolean; sequence: number;
    periodSecs: number; lastTickAgoMs: number | null}>;
  channel?: SampleLike<Record<string, CountsLike>>;
  patrol?: SampleLike<Record<string, CountsLike>>;
  communication?: SampleLike<{counts: Record<string, CountsLike>;
    nudgeAttempts?: number; nudgeDelivered?: number}>;
  shell?: SampleLike<{total?: number; running?: number; inFlight?: number;
    tools?: {name: string; available: boolean}[];
    latest?: {status?: string; exitCode?: number | null;
      finishedAt?: string | null} | null}>;
  nudge?: SampleLike<{enabled?: boolean | null; awaiting?: string | null;
    eligibility?: string | null; stage?: string | null;
    idleSinceMs?: number | null; lastOutcome?: string | null;
    lastOutcomeAtMs?: number | null; lastReason?: string | null;
    stopReason?: string | null; updatedAtMs?: number | null;
    consecutiveFailures?: number | null}>;
  recovery?: SampleLike<{unclosed?: string[]; recovering?: boolean | null;
    lastRecoveredKey?: string | null; lastRecoveredAtMs?: number | null;
    lastClearedKey?: string | null; lastClearedAtMs?: number | null;
    lastClearedKind?: string | null}>;
  taskMetrics?: {inProgress: number; pending: number; completed: number} | null;
  generatedAtMs?: number;
};
const fresh = (s: SampleLike<unknown> | undefined, stale: boolean) =>
  !stale && s?.state === 'fresh';
const item = (id: string, name: string, tone: Tone, label: string,
  detail: string): StatusItem => ({id, name, tone, label, detail});
const grey = (id: string, name: string, detail: string, locale?: string) =>
  item(id, name, 'unknown', translate(locale, 'status.unknown'), detail);
const tr = (inp: StatusInput, key: string, values?: Record<string, string | number>) =>
  translate(inp.locale, 'status.' + key, values);
const dirName = (t: string) => t === 'gpt' ? 'GPT' : t === 'muse' ? 'Muse' : t;

function agentItem(id: 'gpt' | 'muse', name: string, inp: StatusInput): StatusItem {
  const c = inp.communication?.value?.counts?.[id]
    ?? inp.patrol?.value?.[id];
  if (!fresh(inp.communication, inp.stale) && !fresh(inp.patrol, inp.stale))
    return grey(id, name, tr(inp, 'sampleStale'), inp.locale);
  if (!c || c.lastReadState == null)
    return grey(id, name, tr(inp, 'noClassified'), inp.locale);
  const fail = c.consecutiveReadFail ?? null;
  switch (c.lastReadState) {
    case 'ok': return item(id, name, 'ok', tr(inp, 'normal'),
      tr(inp, 'readValidAgo', {ago: c.lastObservedMs
        ? translate(inp.locale, 'common.secondsAgo', {n: Math.max(0, Math.round((inp.now - c.lastObservedMs) / 1000))})
        : translate(inp.locale, 'common.unavailable')}));
    case 'busy': return item(id, name, 'run', tr(inp, 'running'), tr(inp, 'busyNoAlarm'));
    case 'failure': return fail !== null && fail >= 3
      ? item(id, name, 'bad', tr(inp, 'blocked'), tr(inp, 'readFailConsec', {name, n: fail}))
      : item(id, name, 'warn', tr(inp, 'delayed'), tr(inp, 'readFailConsec', {name, n: fail ?? translate(inp.locale, 'common.unavailable')}));
    default: return item(id, name, 'warn', tr(inp, 'delayed'), tr(inp, 'readPending'));
  }
}

export function deriveStatuses(inp: StatusInput): StatusItem[] {
  const out: StatusItem[] = [];
  const counts = inp.communication?.value?.counts;
  // 01 PM patrol: rounds + consecutive read failures, both directions.
  {
    const p = inp.patrol?.value;
    if (!fresh(inp.patrol, inp.stale) && !fresh(inp.communication, inp.stale))
      out.push(grey('patrol', tr(inp, 'patrol'), tr(inp, 'sampleStale'), inp.locale));
    else {
      const bad = (['gpt', 'muse'] as const).filter(t =>
        (counts?.[t]?.consecutiveReadFail ?? p?.[t]?.consecutiveReadFail ?? 0) >= 3);
      const warn = (['gpt', 'muse'] as const).filter(t =>
        (counts?.[t]?.consecutiveReadFail ?? p?.[t]?.consecutiveReadFail ?? 0) >= 1);
      const rounds = (p?.gpt?.patrolRounds ?? 0) + (p?.muse?.patrolRounds ?? 0);
      if (bad.length) out.push(item('patrol', tr(inp, 'patrol'), 'bad', tr(inp, 'blocked'),
        tr(inp, 'patrolBad', {dirs: bad.map(dirName).join('/'), rounds})));
      else if (warn.length) out.push(item('patrol', tr(inp, 'patrol'), 'warn', tr(inp, 'delayed'),
        tr(inp, 'patrolWarn', {dirs: warn.map(dirName).join('/'), rounds})));
      else out.push(item('patrol', tr(inp, 'patrol'), 'ok', tr(inp, 'normal'),
        tr(inp, 'patrolOk', {rounds})));
    }
  }
  // 02 PM forwarding: consumption/delivery/ACK progress (30/60s levels).
  {
    const ch = inp.channel?.value;
    if (!fresh(inp.channel, inp.stale))
      out.push(grey('forward', tr(inp, 'forward'), tr(inp, 'forwardSampleStale'), inp.locale));
    else if (inp.forwardLevel === 2)
      out.push(item('forward', tr(inp, 'forward'), 'bad', tr(inp, 'blocked'),
        tr(inp, 'forwardBlocked60')));
    else if (inp.forwardLevel === 1)
      out.push(item('forward', tr(inp, 'forward'), 'warn', tr(inp, 'delayed'),
        tr(inp, 'forwardBlocked30')));
    else {
      const pend = (ch?.gpt?.pending ?? 0) + (ch?.muse?.pending ?? 0);
      const ack = (ch?.gpt?.ackPending ?? 0) + (ch?.muse?.ackPending ?? 0);
      out.push(pend + ack > 0
        ? item('forward', tr(inp, 'forward'), 'run', tr(inp, 'running'),
            tr(inp, 'forwardBusy', {pend, ack}))
        : item('forward', tr(inp, 'forward'), 'ok', tr(inp, 'normal'), tr(inp, 'forwardIdle')));
    }
  }
  // 03 PM nudge: backend read-only projection only.
  {
    const n = inp.nudge?.value;
    // F03: no real observation time = uninitialized, grey unknown.
    if (!fresh(inp.nudge, inp.stale) || !n || n.updatedAtMs == null)
      out.push(grey('nudge', tr(inp, 'nudge'), tr(inp, 'nudgeUninit'), inp.locale));
    else if (n.enabled === false)
      out.push(item('nudge', tr(inp, 'nudge'), 'unknown', tr(inp, 'notEnabled'),
        tr(inp, 'nudgeDisabled')));
    else {
      // F01: a failure/unknown outcome is current only when it is
      // the latest projection event (stage failed/unknown, or the
      // legacy stage sent with no newer update). A later waiting/
      // standby projection means recovery: history must not cover
      // the current normal state.
      const outcomeCurrent =
        n.stage === 'failed' || n.stage === 'unknown' ||
        (n.stage === 'sent' &&
          (n.lastOutcomeAtMs == null ||
            n.updatedAtMs <= n.lastOutcomeAtMs));
      const consec = n.consecutiveFailures == null
        ? tr(inp, 'consecNa') : tr(inp, 'consecN', {n: n.consecutiveFailures});
      if (outcomeCurrent && n.lastOutcome === 'unknown')
        out.push(item('nudge', tr(inp, 'nudge'), 'warn', tr(inp, 'delayed'),
          tr(inp, 'nudgeUnknown', {consec, reason: n.lastReason ?? tr(inp, 'reasonNa')})));
      else if (outcomeCurrent &&
          (n.lastOutcome === 'failed' || n.lastOutcome === 'recoverable'))
        out.push(item('nudge', tr(inp, 'nudge'),
          'warn',
          tr(inp, 'delayed'),
          tr(inp, 'nudgeFailed', {consec, reason: n.lastReason ?? tr(inp, 'reasonNa')})));
      else if (n.stage === 'waiting' || n.stage === 'sent')
        out.push(item('nudge', tr(inp, 'nudge'), 'run', tr(inp, 'running'),
          tr(inp, 'nudgeWaiting', {name: dirName(n.awaiting ?? ''), idle: n.idleSinceMs ? tr(inp, 'idleSec', {n: Math.max(0, Math.round((inp.now - n.idleSinceMs) / 1000))}) : ''})));
      else out.push(item('nudge', tr(inp, 'nudge'), 'ok', tr(inp, 'standby'),
        n.stopReason === 'legal_reply' ? tr(inp, 'nudgeLegal')
          : tr(inp, 'nudgeNone')));
    }
  }
  // 04 Heartbeat.
  {
    const hb = inp.heartbeat?.value;
    if (!fresh(inp.heartbeat, inp.stale) || !hb)
      out.push(grey('heartbeat', tr(inp, 'heartbeat'), tr(inp, 'hbSampleStale'), inp.locale));
    else if (!hb.running)
      out.push(item('heartbeat', tr(inp, 'heartbeat'), 'bad', tr(inp, 'blocked'), tr(inp, 'hbNotRunning')));
    else if (heartbeatCountdown(inp.heartbeat, inp.now).overdue)
      out.push(item('heartbeat', tr(inp, 'heartbeat'), 'warn', tr(inp, 'delayed'),
        tr(inp, 'hbOverdue', {n: Math.round((hb.lastTickAgoMs ?? 0) / 1000), period: hb.periodSecs})));
    else out.push(item('heartbeat', tr(inp, 'heartbeat'), 'ok', tr(inp, 'normal'),
      tr(inp, 'hbOk', {seq: hb.sequence, period: hb.periodSecs})));
  }
  // 05 Message channel: connectivity only, not queue progress.
  {
    const ch = inp.channel?.value;
    if (!fresh(inp.channel, inp.stale) || !ch)
      out.push(grey('channel', tr(inp, 'channel'), tr(inp, 'sampleStale'), inp.locale));
    else {
      const down = (['gpt', 'muse'] as const)
        .filter(t => ch[t]?.channelOk === false);
      const unknown = (['gpt', 'muse'] as const)
        .filter(t => ch[t]?.channelOk == null);
      if (down.length) out.push(item('channel', tr(inp, 'channel'), 'bad', tr(inp, 'blocked'),
        tr(inp, 'channelDown', {dirs: down.map(dirName).join('/')})));
      else if (unknown.length)
        out.push(grey('channel', tr(inp, 'channel'), tr(inp, 'channelUnknown'), inp.locale));
      else out.push(item('channel', tr(inp, 'channel'), 'ok', tr(inp, 'normal'), tr(inp, 'channelOk')));
    }
  }
  // 06/07 Agents.
  out.push(agentItem('gpt', 'GPT', inp));
  out.push(agentItem('muse', 'Muse', inp));
  // 08 Shell executor: availability + running; one failed command
  // never judges the executor faulty.
  {
    const s = inp.shell?.value;
    if (!fresh(inp.shell, inp.stale) || !s)
      out.push(grey('shell', tr(inp, 'shell'), tr(inp, 'shellNa'), inp.locale));
    else {
      const tools = s.tools ?? [];
      const avail = tools.filter(t => t.available).length;
      const running = s.running ?? s.inFlight ?? 0;
      if (tools.length && avail === 0)
        out.push(item('shell', tr(inp, 'shell'), 'bad', tr(inp, 'blocked'), tr(inp, 'shellNoTools')));
      else if (running > 0)
        out.push(item('shell', tr(inp, 'shell'), 'run', tr(inp, 'running'),
          tr(inp, 'shellRunning', {n: running, avail, total: tools.length})));
      else out.push(item('shell', tr(inp, 'shell'), 'ok', tr(inp, 'standby'),
        tr(inp, 'shellStandby', {avail, total: tools.length, latest: s.latest?.status ? tr(inp, 'shellLatest', {status: s.latest.status}) : ''})));
    }
  }
  // 09 Task management: snapshot task projection availability.
  {
    const m = inp.taskMetrics;
    if (inp.stale || !m)
      out.push(grey('tasks', tr(inp, 'tasks'), tr(inp, 'tasksStale'), inp.locale));
    else out.push(m.inProgress > 0
      ? item('tasks', tr(inp, 'tasks'), 'run', tr(inp, 'running'),
          tr(inp, 'tasksRunning', {ip: m.inProgress, pend: m.pending, done: m.completed}))
      : item('tasks', tr(inp, 'tasks'), 'ok', tr(inp, 'standby'),
          tr(inp, 'tasksStandby', {pend: m.pending, done: m.completed})));
  }
  // 10 Exception recovery: unclosed set from backend projection.
  {
    const r = inp.recovery?.value;
    if (!fresh(inp.recovery, inp.stale) || !r)
      out.push(grey('recovery', tr(inp, 'recovery'), tr(inp, 'recoveryUnknown'), inp.locale));
    else if ((r.unclosed?.length ?? 0) > 0)
      out.push(r.recovering === true
        ? item('recovery', tr(inp, 'recovery'), 'run', tr(inp, 'running'),
            tr(inp, 'recoveryRunning', {n: r.unclosed!.length}))
        : item('recovery', tr(inp, 'recovery'), 'warn', tr(inp, 'delayed'),
            tr(inp, 'recoveryDelayed', {n: r.unclosed!.length})));
    else out.push(item('recovery', tr(inp, 'recovery'), 'ok', tr(inp, 'normal'),
      // Alert removal is not always recovery: only genuine
      // recovery evidence is worded as 最近恢复; parking/clearing
      // is disposition, never recovery success.
      r.lastClearedKind === 'recovered' && r.lastRecoveredKey
        ? tr(inp, 'recoveryOkRecent', {key: r.lastRecoveredKey})
        : r.lastClearedKey
          ? tr(inp, 'recoveryOkDisposed', {key: r.lastClearedKey})
          : tr(inp, 'recoveryOk')));
  }
  return out;
}
