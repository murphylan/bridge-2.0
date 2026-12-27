# PM 催办忙碌信号与恢复入口补充裁决

2026-12-27；代码审查基线 659d0a0。本文件仅补充现有 F02/0212 实现，不重新设计 PM。

## 实测依据（Muse 回报，GPT 未独立复跑）
CLI 0.3.14：history/status/threads 无可靠 busy；AX 不可行。watch 按 --thread 限定主会话，初始 snapshot 可见 running，长执行持续有效，重连可恢复；空闲 completed 且 agent online；--n3 有限采样约1.8秒退出，连续任务未见残留。失败/取消未观测。恢复 PID18462 时 ps-eww 解析截断 BRIDGE_MUSE_CLI_CMD，117/117 Muse 巡检失败；按原配置恢复 PID19511 后双向巡检正常。非消息基线缺陷。

## 冻结状态映射
有效、当前、目标会话一致的 running → Busy；completed 且 agent online、无冲突 → Idle；其他、失败、取消、缺失、超时、断开、冲突 → Unknown。复用 AdapterState。Busy/Unknown 中断连续空闲；恢复 Idle 从当前有效观察重新计时。正文变化同样重置计时。仅连续有效 Idle 满30秒且原有门禁满足才发送固定“继续”。有限采样内若状态冲突按 Unknown；不得使用历史缓存冒充当前状态。

## 方法级边界
- muse_adapter.rs：复用 run_bounded，增加有限 watch 状态读取，使用现有 session_id 与 --thread、--n3（实际参数拼写以实测帮助为准）。不新增常驻订阅。解析真实事件结构，不能臆造字段。保留 history/send/status_ok 原语义。
- patrol.rs：Snapshot::observe 结合状态与正文变化；invalidate 保持失效；fresh 同时约束催办状态时效。状态读取失败只使催办状态 Unknown，不丢弃有效 history，不推进失败 history 的基线。tick_source/new_frames/advance 的消息语义不变。
- runtime.rs：run_ticks 复用现有巡检任务与5秒周期，history 与 watch 共用有界时间预算；优先保障 history，状态采样不得延迟有效消息发布，不允许跨周期重叠读取或遗留子进程。maybe_nudge 在发送前使用最新有效状态，保留队列、unknown、发送互斥、回执、间隔与资格门禁。正常转发不受 watch 状态影响。
- nudge.rs：should_nudge 增加明确 Idle 条件，保留30秒阈值。GPT 方向现有行为不在本次修改范围，后续真实状态能力单独验证；不得声称 GPT 忙碌问题已解决。
- 不新增服务、巡检线程、配置项、数据库；不修改 Channel/ACK、消息基线、Shell Executor。activity_text 暂不接入 UI。

## 恢复入口
禁止 ps-eww 重建环境。复用 bridge.rs preflight/base_cmd/launch_cmd/start_inner 及原始配置；独占窗口恢复需遵守原授权、单实例锁、服务范围，不能为恢复单服务擅自重启其他服务。恢复后验证双向巡检、绑定与真实通信，HTTP 200 非充分证据。不得重放、清队列。

## DoD（新增测试最多5项）
1. running 超60秒无催办。
2. running→completed 从新观察计时，30秒前无催办，满足门禁后可催办。
3. Unknown/超时/冲突/失败取消未验证值禁止催办，恢复后重新计时。
4. 普通对话变化重置计时。
5. watch 失败不影响正常消息发布、送达与 ACK，验证时间预算及无重叠读取。
复用现有测试，遵守5/8/150上限。Muse 提交独立 PR、测试结果和脱敏实机证据，GPT 终审。生产 PID19511 不动；实机候选如需独占窗口另行授权。未授权部署或修改 main。
