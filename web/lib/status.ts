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
  stale: boolean; now: number; forwardLevel: 0 | 1 | 2;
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
const grey = (id: string, name: string, detail: string) =>
  item(id, name, 'unknown', '未知', detail);
const dirName = (t: string) => t === 'gpt' ? 'GPT' : t === 'muse' ? 'Muse' : t;

function agentItem(id: 'gpt' | 'muse', name: string, inp: StatusInput): StatusItem {
  const c = inp.communication?.value?.counts?.[id]
    ?? inp.patrol?.value?.[id];
  if (!fresh(inp.communication, inp.stale) && !fresh(inp.patrol, inp.stale))
    return grey(id, name, '样本过期/不可得，保留最后采样');
  if (!c || c.lastReadState == null)
    return grey(id, name, '尚无分类读取结果');
  const fail = c.consecutiveReadFail ?? null;
  switch (c.lastReadState) {
    case 'ok': return item(id, name, 'ok', '正常',
      '读取有效 · 最近观测 ' + (c.lastObservedMs
        ? Math.max(0, Math.round((inp.now - c.lastObservedMs) / 1000)) + ' 秒前'
        : '不可得'));
    case 'busy': return item(id, name, 'run', '执行中',
      '正常 Busy，不告警');
    case 'failure': return fail !== null && fail >= 3
      ? item(id, name, 'bad', '阻塞',
          name + ' 读取失败 · 连续 ' + fail + ' 次')
      : item(id, name, 'warn', '延迟',
          name + ' 读取失败 · 连续 ' + (fail ?? '不可得') + ' 次');
    default: return item(id, name, 'warn', '延迟',
      '读取状态待确认，连续失败计数保留');
  }
}

export function deriveStatuses(inp: StatusInput): StatusItem[] {
  const out: StatusItem[] = [];
  const counts = inp.communication?.value?.counts;
  // 01 PM patrol: rounds + consecutive read failures, both directions.
  {
    const p = inp.patrol?.value;
    if (!fresh(inp.patrol, inp.stale) && !fresh(inp.communication, inp.stale))
      out.push(grey('patrol', 'PM 巡检', '样本过期/不可得，保留最后采样'));
    else {
      const bad = (['gpt', 'muse'] as const).filter(t =>
        (counts?.[t]?.consecutiveReadFail ?? p?.[t]?.consecutiveReadFail ?? 0) >= 3);
      const warn = (['gpt', 'muse'] as const).filter(t =>
        (counts?.[t]?.consecutiveReadFail ?? p?.[t]?.consecutiveReadFail ?? 0) >= 1);
      const rounds = (p?.gpt?.patrolRounds ?? 0) + (p?.muse?.patrolRounds ?? 0);
      if (bad.length) out.push(item('patrol', 'PM 巡检', 'bad', '阻塞',
        bad.map(dirName).join('/') + ' 连续读取失败 · 共 ' + rounds + ' 轮'));
      else if (warn.length) out.push(item('patrol', 'PM 巡检', 'warn', '延迟',
        warn.map(dirName).join('/') + ' 读取失败重试中 · 共 ' + rounds + ' 轮'));
      else out.push(item('patrol', 'PM 巡检', 'ok', '正常',
        '双向巡检推进 · 共 ' + rounds + ' 轮'));
    }
  }
  // 02 PM forwarding: consumption/delivery/ACK progress (30/60s levels).
  {
    const ch = inp.channel?.value;
    if (!fresh(inp.channel, inp.stale))
      out.push(grey('forward', 'PM 转发', '通道样本过期/不可得，保留最后采样'));
    else if (inp.forwardLevel === 2)
      out.push(item('forward', 'PM 转发', 'bad', '阻塞',
        '消息等待处理 · 无进展 ≥60 秒'));
    else if (inp.forwardLevel === 1)
      out.push(item('forward', 'PM 转发', 'warn', '延迟',
        '消息等待处理 · 无进展 ≥30 秒'));
    else {
      const pend = (ch?.gpt?.pending ?? 0) + (ch?.muse?.pending ?? 0);
      const ack = (ch?.gpt?.ackPending ?? 0) + (ch?.muse?.ackPending ?? 0);
      out.push(pend + ack > 0
        ? item('forward', 'PM 转发', 'run', '执行中',
            '转发处理中 · 待消费 ' + pend + ' · 未 ACK ' + ack)
        : item('forward', 'PM 转发', 'ok', '正常', '待消费 0 · 未 ACK 0'));
    }
  }
  // 03 PM nudge: backend read-only projection only.
  {
    const n = inp.nudge?.value;
    // F03: no real observation time = uninitialized, grey unknown.
    if (!fresh(inp.nudge, inp.stale) || !n || n.updatedAtMs == null)
      out.push(grey('nudge', 'PM 催办', '催办状态未初始化/不可得'));
    else if (n.enabled === false)
      out.push(item('nudge', 'PM 催办', 'unknown', '未启用',
        '催办未启用，不判故障'));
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
        ? '连续失败不可得' : '连续失败 ' + n.consecutiveFailures + ' 次';
      if (outcomeCurrent && n.lastOutcome === 'unknown')
        out.push(item('nudge', 'PM 催办', 'warn', '延迟',
          '最近催办结果未知，等待对账 · ' + consec + ' · ' +
          (n.lastReason ?? '原因不可得')));
      else if (outcomeCurrent &&
          (n.lastOutcome === 'failed' || n.lastOutcome === 'recoverable'))
        out.push(item('nudge', 'PM 催办',
          (n.consecutiveFailures ?? 0) >= 3 ? 'bad' : 'warn',
          (n.consecutiveFailures ?? 0) >= 3 ? '阻塞' : '延迟',
          '最近催办未送达 · ' + consec + ' · ' +
          (n.lastReason ?? '原因不可得')));
      else if (n.stage === 'waiting' || n.stage === 'sent')
        out.push(item('nudge', 'PM 催办', 'run', '执行中',
          '等待 ' + dirName(n.awaiting ?? '') + ' 回复' +
          (n.idleSinceMs ? ' · 空闲 ' +
            Math.max(0, Math.round((inp.now - n.idleSinceMs) / 1000)) + ' 秒' : '')));
      else out.push(item('nudge', 'PM 催办', 'ok', '待命',
        n.stopReason === 'legal_reply' ? '已收到合法回复，停催'
          : '无等待对象'));
    }
  }
  // 04 Heartbeat.
  {
    const hb = inp.heartbeat?.value;
    if (!fresh(inp.heartbeat, inp.stale) || !hb)
      out.push(grey('heartbeat', '心跳', '样本过期/不可得'));
    else if (!hb.running)
      out.push(item('heartbeat', '心跳', 'bad', '阻塞', '心跳未运行'));
    else if (hb.lastTickAgoMs !== null &&
        hb.lastTickAgoMs > hb.periodSecs * 2000)
      out.push(item('heartbeat', '心跳', 'warn', '延迟',
        '最近 Tick ' + Math.round(hb.lastTickAgoMs / 1000) + ' 秒前 · 周期 ' +
        hb.periodSecs + ' 秒'));
    else out.push(item('heartbeat', '心跳', 'ok', '正常',
      '序列 ' + hb.sequence + ' · 周期 ' + hb.periodSecs + ' 秒'));
  }
  // 05 Message channel: connectivity only, not queue progress.
  {
    const ch = inp.channel?.value;
    if (!fresh(inp.channel, inp.stale) || !ch)
      out.push(grey('channel', '消息通道', '样本过期/不可得，保留最后采样'));
    else {
      const down = (['gpt', 'muse'] as const)
        .filter(t => ch[t]?.channelOk === false);
      const unknown = (['gpt', 'muse'] as const)
        .filter(t => ch[t]?.channelOk == null);
      if (down.length) out.push(item('channel', '消息通道', 'bad', '阻塞',
        down.map(dirName).join('/') + ' 方向通道不可用'));
      else if (unknown.length)
        out.push(grey('channel', '消息通道', '通道可用性不可确认'));
      else out.push(item('channel', '消息通道', 'ok', '正常', '双向连接可用'));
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
      out.push(grey('shell', 'Shell 执行', '执行器样本不可得'));
    else {
      const tools = s.tools ?? [];
      const avail = tools.filter(t => t.available).length;
      const running = s.running ?? s.inFlight ?? 0;
      if (tools.length && avail === 0)
        out.push(item('shell', 'Shell 执行', 'bad', '阻塞', '无可用工具'));
      else if (running > 0)
        out.push(item('shell', 'Shell 执行', 'run', '执行中',
          '运行中 ' + running + ' · 工具可用 ' + avail + '/' + tools.length));
      else out.push(item('shell', 'Shell 执行', 'ok', '待命',
        '工具可用 ' + avail + '/' + tools.length +
        (s.latest?.status ? ' · 最近 ' + s.latest.status : '')));
    }
  }
  // 09 Task management: snapshot task projection availability.
  {
    const m = inp.taskMetrics;
    if (inp.stale || !m)
      out.push(grey('tasks', '任务管理', '任务数据过期/不可得'));
    else out.push(m.inProgress > 0
      ? item('tasks', '任务管理', 'run', '执行中',
          '进行中 ' + m.inProgress + ' · 待办 ' + m.pending +
          ' · 完成 ' + m.completed)
      : item('tasks', '任务管理', 'ok', '待命',
          '无进行中任务 · 待办 ' + m.pending + ' · 完成 ' + m.completed));
  }
  // 10 Exception recovery: unclosed set from backend projection.
  {
    const r = inp.recovery?.value;
    if (!fresh(inp.recovery, inp.stale) || !r)
      out.push(grey('recovery', '异常恢复', '恢复状态未知'));
    else if ((r.unclosed?.length ?? 0) > 0)
      out.push(r.recovering === true
        ? item('recovery', '异常恢复', 'run', '执行中',
            '恢复执行中 · 未闭环 ' + r.unclosed!.length + ' 项')
        : item('recovery', '异常恢复', 'warn', '延迟',
            '异常状态待确认 · 未闭环 ' + r.unclosed!.length + ' 项'));
    else out.push(item('recovery', '异常恢复', 'ok', '正常',
      // Alert removal is not always recovery: only genuine
      // recovery evidence is worded as 最近恢复; parking/clearing
      // is disposition, never recovery success.
      r.lastClearedKind === 'recovered' && r.lastRecoveredKey
        ? '无未闭环异常 · 最近恢复 ' + r.lastRecoveredKey
        : r.lastClearedKey
          ? '无未闭环异常 · 最近处置 ' + r.lastClearedKey +
            '（非恢复成功）'
          : '无未闭环异常'));
  }
  return out;
}
