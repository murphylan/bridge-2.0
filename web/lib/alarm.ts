// 0116 pure alarm/heartbeat grading. No simulated data: missing or
// stale inputs yield null levels, never a fabricated live value.
export type PendingLevel = 0 | 1 | 2 | 3;
// Independent per-direction pending grading (frozen ruling):
// 0-2 normal, 3-4 static #FF0000, 5-10 #FF0000 flashing,
// 11+ threshold exceeded. ackPending is graded separately, never
// added into pending.
export function pendingLevel(pending: number | null | undefined): PendingLevel | null {
  if (typeof pending !== 'number' || !Number.isFinite(pending) || pending < 0) return null;
  if (pending <= 2) return 0;
  if (pending <= 4) return 1;
  if (pending <= 10) return 2;
  return 3;
}
export const pendingLevelText = (level: PendingLevel | null): string =>
  level === null ? '不可得' : level === 0 ? '正常（0–2）' : level === 1 ? '正红（3–4）'
  : level === 2 ? '正红闪烁（5–10）' : '阈值超限（11+，自动处理未可用）';
// Independent no-progress tracker for ONE queue (pending or
// ackPending) in ONE direction. Stale/missing input resets timing
// and yields null: old snapshots never keep accumulating.
export type QueueTrack = {epoch: string; progress: number;
  backlog: number; since: number | null} | null;
export function trackQueue(prev: QueueTrack, epoch: string,
  fresh: boolean, backlog: number | null | undefined,
  progress: number, now: number):
  {track: QueueTrack; backlog: number | null;
   blockedMs: number | null; level: 0 | 1 | 2} {
  if (!fresh || typeof backlog !== 'number' || !Number.isFinite(backlog))
    return {track: null, backlog: null, blockedMs: null, level: 0};
  let t = prev;
  if (!t || t.epoch !== epoch)
    t = {epoch, progress, backlog, since: backlog > 0 ? now : null};
  else if (backlog <= 0) t = {...t, since: null, progress, backlog};
  else if (t.since === null || progress > t.progress || backlog < t.backlog)
    t = {epoch, progress, backlog, since: now};
  else t = {...t, progress: Math.max(t.progress, progress), backlog};
  const blockedMs = backlog > 0 && t.since !== null
    ? Math.max(0, now - t.since) : backlog > 0 ? 0 : null;
  return {track: t, backlog, blockedMs, level: durationLevel(blockedMs)};
}
// Separate no-progress duration alarm: 30s yellow, 60s red.
export function durationLevel(blockedMs: number | null | undefined): 0 | 1 | 2 {
  if (typeof blockedMs !== 'number' || !Number.isFinite(blockedMs)) return 0;
  return blockedMs >= 60000 ? 2 : blockedMs >= 30000 ? 1 : 0;
}
// Real heartbeat countdown anchored to sampledAtMs-lastTickAgoMs+period.
// Exactly at the deadline the value is a real 0; overdue only after a
// further full period without a fresh sample. Stale/off/not-running
// yields null, never a simulated tick.
export function heartbeatCountdown(
  hb: {state: string; sampledAtMs: number | null;
       value: {running: boolean; periodSecs: number; lastTickAgoMs: number | null} | null} | undefined,
  now: number,
): {secs: number | null; overdue: boolean} {
  const v = hb?.value;
  if (!hb || hb.state !== 'fresh' || !v || !v.running || !(v.periodSecs > 0)
      || typeof v.lastTickAgoMs !== 'number' || typeof hb.sampledAtMs !== 'number')
    return {secs: null, overdue: false};
  const deadline = hb.sampledAtMs - v.lastTickAgoMs + v.periodSecs * 1000;
  const diff = deadline - now;
  return {secs: Math.min(v.periodSecs, Math.max(0, Math.ceil(diff / 1000))),
          overdue: diff < -v.periodSecs * 1000};
}
