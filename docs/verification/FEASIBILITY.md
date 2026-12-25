# Bridge 2.0 核心技术可行性验证计划
状态：计划已确认；截至 2026-12-25 CST，V01–V06 已完成独立原型验证（含模拟及部分验证）；V08/V07 取消独立 POC，转正式研发验收。先验证再进行方法级设计与正式编码。仅验证 Bridge 特有风险，使用隔离的最小原型，不影响 1.0，不允许两个发送者同时操作同一会话。

| ID | 对象 | 验证方法及通过条件 |
|---|---|---|
| V01 | Agent Adapter | macOS 实机识别 GPT/Muse 主会话，GPT 读取最近5 turn AX 静态文本，Muse 使用 CLI 读取历史，不滚动抢焦点；验证 busy、草稿保护、写入回读、发送及 fresh_echo；异常不误发。 |
| V02 | NATS JetStream | 隔离实例验证持久化、目标会话 FIFO、消费 ACK、重投递、重启恢复、资源开销；模拟发送前后崩溃，未知送达不盲重发。 |
| V03 | 双向通信 | 实际 GPT↔Muse 双向独立帧传递，启动基线不追溯历史，真实 fresh_echo 闭环；区分 NATS ACK 与 Agent 送达。 |
| V04 | Heartbeat / PM | 验证订阅取消、慢订阅隔离、Agent 与 Channel 双对象巡检、巡检/跟催热切换、超时及停止告警；不依赖任务绑定。 |
| V05 | Shell Executor | 实际 Git/Node/npm/Rust 常规命令、工作目录、环境、参数、超时、进程树清理及真实退出码；结果经 Channel 返回。 |
| V06 | 服务管理 | 验证 Rust CLI 整体及独立启停、PID归属、端口检查、NATS恢复、Web恢复；LaunchAgent 图形会话与 AX/TCC 权限；手动停止不被自动重启。 |
| V08 | 数据持久化 | SQLite WAL 与迁移、原生一致备份恢复、NATS持久化恢复及实际送达记录一致性；不重复存储队列。 |
| V07 | 数字化工厂 | 参考1.0视觉经验但新建工程；验证持久化 Layout、Zustand精细订阅、统一5秒轮询、局部更新、数字跃动、真实事件动画、交互保留及长期运行。 |

执行顺序 V01→V02→V03→V04→V05→V06→V08→V07。V01–V06 P0，V07–V08 P1。每项记录验证对象、方法、环境/版本、真实结果与技术裁决；失败说明阻塞及设计修订，不伪造通过。原型不必保留为产品代码。正式开发前完成关键风险验证及方法级设计。测试成本遵循 ../development/QUALITY.md；真实客户端与长期稳定性单独记录。

## 实测归档与设计裁决（2026-12-25 CST）

以下数据来自 Muse 上报，GPT 审查裁决，未独立复跑；原型不是正式产品代码。1.0 不修改，不启动生产 PM，不向正式会话注入测试消息。

### V01 Agent Adapter — 技术路线通过，真实发送待验收
- 05:36–05:41，Mac ARM64，隔离 .local/tmp/v01，ChatGPT com.openai.codex 26.1218.51550，Muse com.meta.endo 20.1。GPT AX 读取4行139ms，无滚动抢焦点；空草稿探测2005ms（含1.8s等待）；Rust+薄 Objective-C 静态链接可行。Muse AX 无可用静态文本/编辑器，改用 muse-cli 0.3.14；status 2183ms、history 1964ms，具备 seq/message_id。实际发送未测。
- GPT 使用 AX 静态文本、Muse 使用 Rust 调用 CLI；不引入 Python 包装或旧 PM。会话身份依据窗口/标题/历史连续性，不能视为唯一 UUID；歧义拒绝发送。busy、草稿判空、回读、发送前复核、fresh_echo；除空草稿等已测项外，保护分支主要为代码审查。真实发送、重启与权限恢复留 V03/V06。

### V02 NATS JetStream — D01–D10 已确认
- 05:43–05:50，Mac 隔离 .local/tmp/v02，NATS 2.11.8，async-nats 0.46，Rust 39行，端口14222，独立数据目录，临时进程清理。
- 发布100条23ms，1000条155ms、消费4ms；正常 FIFO 100条；Explicit ACK 后不重投；ack_wait=2s 重投次数1→2；同 Nats-Msg-Id 窗口内去重（120s）；重启续读未消费/未确认消息；独立 audit consumer；重启恢复2259ms含2s等待。空闲CPU 0.0%、RSS16.5MB，负载23.6MB，数据108K（1102条），构建37.3s。
- 正式选用 JetStream + async-nats，锁定已验证初始版本；一个 Stream、agent.gpt/agent.muse 两个 Subject、各自 durable consumer 串行消费；使用原生持久化、ACK、重投、去重，不自研队列/调度/重试，不额外压力测试。长连接自动重连未测（新连接恢复已测），发布去重不等于外部实际送达去重。

### V03 双向通信 — D01–D06 已确认，模拟通过
- 05:51–05:53，隔离原型71行，模拟 Adapter，双向各10条4ms，V3帧校验后 ACK；发送前 NAK、发送后未确认及确认后未ACK的重投路径已模拟；GPT异常时 Muse 正常消费。
- 默认 max_ack_pending 下 a1 先于 a0 重投；设 max_ack_pending=1 后实测 a0→a1→a2。冻结每目标 max_ack_pending=1、独立串行消费、V3独立帧、复用安全发送经验，不自研排序重试。
- 真实双向 fresh_echo、启动基线、真实 busy/草稿/身份异常、崩溃后防重复发送尚未完整验证。未知送达不盲重发，确认后 ACK；最小持久化证据待集成验证。隔离测试会话须授权，避免中断正式会话。模拟通过不等于端到端通过。

### V04 Heartbeat / PM — 技术路线通过（模拟）
- 06:00–06:05，Muse VM workspace/v04，41行 Tokio + tokio-util，1090ms。Mac 1.0 Executor 无响应，未恢复或修改。
- 50ms 测试心跳22 ticks；fast13/slow2，panic 隔离，Lagged 跳过2；Agent/Channel 各9次；巡检模式 nudges0→4→关闭跟催仍巡检；闭环2次停止、测试上限3次告警；CancellationToken 退出0。
- Tokio interval + broadcast；每订阅者独立串行循环，跳过积压过期心跳（小容量本身不足），不补跑、不重叠；select CancellationToken 主动停止，不能仅依赖 broadcast 关闭；独立生命周期，跟催复用 Channel，模式热切换。默认生产心跳5s，测试参数非生产配置。异常退出可通过 JoinHandle 报告，自动恢复未验证；不新增 Supervisor/Watchdog 或调度框架。真实双对象巡检、真实跟催待集成。

### V05 Shell Executor — D01–D10 已确认
- 06:07–06:09，Muse VM workspace/v05，52行 tokio::process::Command。Git2.43.0/5ms、Cargo1.100.1/19ms、Node24.22.1/6ms、NPM10.9.4/206ms（工具探测非构建）。cwd=/tmp；npm 默认 PATH 缺失，补入受控路径后通过；env_clear 仅注入 PATH/HOME。
- 500ms超时 kill 进程组，普通 sleep 子进程残留0；stdout200KB/stderr50KB 并发排空，保留4096B、截断标记、6ms；非零7原样返回，命令/目录不存在报告 OS error2；20/20连续执行1079ms。结果入 Channel 仅模拟。
- Rust Backend 内置模块；启动发现验证工具路径、显式 cwd/PATH/受控环境、单次超时与进程组清理、并发排空及限制保留容量、真实结果结构（succeeded/failed/timed_out/spawn_failed，保留真实退出码，原型-124/-1非真实OS退出码）。4KB仅测试参数。不设累计预算、独立设置页、Python、常驻执行器或调度框架。Mac真实工具路径、特殊子进程、实际结果通知待验收。

### V06 服务管理 — VM 通用部分通过，Mac 待验收
- 候选 macOS launchd 用户 LaunchAgent 管理 Backend/NATS/Web 三个独立服务；Bridge CLI 非常驻，bridge start/stop/restart/status/logs [backend|nats|web]，无参数默认整体，固定部署路径、不依赖 cwd 或临时 worktree。
- L01 独立启停重启；L02 幂等；L03 异常自动恢复；L04 手动停止不自动重启；L05 NATS 长连接重连；L06 Backend 优雅停止及消息恢复；L07 固定路径；L08 端口冲突与进程归属；L09 LaunchAgent 图形会话 AX/TCC；L10 Agent 客户端重启安全恢复。
- Web停止不影响 Backend/NATS；Backend停止时 Web保留最后有效数据、NATS保留消息；NATS停止时 Backend通信降级，恢复后重连；Agent退出对应通信暂停；Backend恢复不盲重发。优先操作系统原生能力，不自研 Supervisor/Watchdog。
- VM 优先验证 L01–L08 平台无关部分，L09/L10 必须 Mac 实测；VM 不能证明 launchd 行为。VM 报告已收到，见下方最终裁决。1.0 Executor 故障暂搁置，不恢复或修改。

## 当前进度与待办
V01–V06 独立原型验证结束（6项，非完整验收率）；V08/V07 取消独立 POC，纳入正式研发验收。真实双向发送、异常防重复、长连接重连、Mac AX/LaunchAgent/工具路径及真实模块集成仍为开放项。GPT 优先自行验证通用能力，Muse 独立测试及 Mac 专属验证；环境限制须明确，不将理论或模拟当作真实验收。完成关键风险验证后进入方法级设计，再正式编码。


## V06 最终实测及第六章收尾（2026-12-25 CST）
Muse VM 06:11–06:16，workspace/v06，Rust 30行，NATS 2.11.8。NATS 独立启停、端口释放恢复通过；重复启动 bind 冲突拒绝，CLI 幂等未验证；async-nats max_reconnects=None，同一长连接在 server kill/restart 后恢复 Connected 并 publish 成功，补齐 V02 长连接验证；recovered=[before,after]，NATS 消息恢复通过，不代表 Backend 优雅停止或 Agent 防重复已通过。固定二进制及数据路径启动成功；ss -ltnp 查 PID，Mac 归属检查待验收。临时进程清理，未修改1.0。
D01–D10 用户确认：优先 launchd/LaunchAgent（Mac 实测后冻结具体实现），三个服务独立生命周期，统一 CLI，固定安装路径，async-nats 原生重连，NATS 故障时 Backend 降级运行，CLI 幂等，不终止归属不明进程，不自研 Supervisor/Watchdog，剩余风险纳入正式研发验收。L03/L04/L09/L10 及 CLI 幂等、Backend 优雅停止、真实 Agent 恢复仍开放。

用户确认结束独立 POC 阶段：成熟技术直接采用，特有风险重点验证，实际功能严格验收。V08 SQLite/WAL/SQLx 和 V07 Next.js/React/Zustand/SVG/CSS 不再单独编写 POC；原验收范围保留并纳入正式研发。真实通信、防重复、Mac AX/LaunchAgent、数据恢复、Web 局部刷新与长期运行仍需验收。六项原型已执行，不等于八项完整验收。所有结果来自 Muse 上报，GPT 审查，未独立复跑。下一阶段为方法级详细设计，之后任务拆分、全新工程创建及正式研发；不提前编码。
