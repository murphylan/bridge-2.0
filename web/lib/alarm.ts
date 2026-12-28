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
