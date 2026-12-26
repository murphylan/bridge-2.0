# BRIDGE-0204 Heartbeat 方法级设计（冻结）
- 任务：BRIDGE-2.0-0003（规划 0204），目标分支 bridge2.0。
- 基线：4948e3ec；依据 docs/DESIGN-BASELINE.md §7、ARCHITECTURE.md、verification/FEASIBILITY.md V04、development/QUALITY.md；设计责任 GPT，编码及独立测试 Muse。
- V04 已在 VM 模拟验证 interval/broadcast、Lagged、独立慢订阅隔离及 CancellationToken 退出；这不是实机产品验收。

## D1 职责及最小改造
Heartbeat 仅提供进程内周期信号，可独立订阅及取消；不执行巡检业务，不判断任务、Agent 或 Channel，不持久化，不新增独立进程、通用事件总线、调度器、Supervisor/Watchdog、设置模块或热更新机制。0208 后续 PM 独立订阅处理。
实读：backend/src/config.rs 已有 heartbeat_secs（默认5，>0），直接复用 Config::load/defaults/validate；backend/src/main.rs 现在是无限 thread::sleep，替换为实际 Tokio Backend 生命周期；backend/src/lib.rs 已注册 config、factory。现无 Heartbeat 重复模块。
新增单文件 backend/src/heartbeat.rs，lib.rs 加一个模块导出。Cargo.toml/Cargo.lock 引入已验证 Tokio（macros、rt-multi-thread、sync、time、signal；测试 test-util）与 tokio-util rt/CancellationToken 两项必要依赖；已核对 Mac 离线缓存存在。保留既有 CLI、Config、Factory 的接口及所有权检查，不新增配置字段。main 不再保留并行的 thread::sleep。

## D2 方法/数据合同
- Heartbeat::start(period: Duration) -> Result<Heartbeat, HeartbeatError>：仅在 Tokio runtime 内创建一个 bounded broadcast（capacity=1）、CancellationToken、一个 ticker task 与 join handle。0 或无法表示的周期明确返回错误，不 panic；不使用固定周期之外的设置。Backend 每次启动只拥有一个实例，不引入全局单例/可动态重启的第二条计时线路。
- Tick { sequence: u64, emitted_at: tokio::time::Instant }：sequence 从1开始，仅实际生成 tick 才增加；emitted_at 是单调时钟的实际发布时间。用于内部时序，不序列化 Instant 为 UTC 或假造跨进程时间。
- subscribe(&self) -> Result<broadcast::Receiver<Tick>, HeartbeatError>：每个调用独立 receiver；停止/异常退出后拒绝新订阅；不维护订阅清单。订阅前历史不追发；drop receiver 即取消该订阅。
- status(&self) -> HeartbeatStatus：running、已发布 sequence、last_tick_at: Option<Instant>，初始 sequence=0、last_tick_at=None。用一个短持锁快照（绝不跨 await）与 join handle 实际状态确保数据一致，异常 task 已结束时不得仍报 running。无消费者仍真实生成 tick，broadcast send 无接收者不算故障。未来 API 序列化另行设计。
- shutdown(&mut self) -> Result<(), HeartbeatError>（async）：取消 token、释放实例持有的 sender、await 唯一 JoinHandle；task 退出同时释放自己的 sender。停止后 channel 可在排空剩余一个 tick 后关闭，无后续发送；重复 shutdown 幂等，不重建 task。JoinError 原样转换为错误，不伪称成功。Drop 仅兜底 cancel，不取代显式 await shutdown。
- 类型和方法按现有 Rust 命名规范；可用单一 thiserror enum，不造 trait 或 facade。无业务回调或按订阅者保存 state，不引入额外管理器。

## D3 周期/背压/停止语义
start 用 interval_at(Instant::now()+period, period)，首次 tick 在一个完整周期后，默认5秒；配置显式传入 Config::heartbeat_secs。MissedTickBehavior::Skip，唤醒后最多生成当前实际 tick，不补发已错过的历史次数。生产用 monotonic Instant，测试用 paused time，不在生产把周期改成50ms。
publish 是同步 bounded broadcast send，无 await，无按订阅者执行回调；receiver 慢/丢弃/异常不能阻塞发布或其他 receiver。后续每个业务订阅者单独串行循环：select cancellation 和 recv；Lagged(_) 仅记录/跳过，不直接触发补跑；成功收到 tick 时若 now-emitted_at >= period 继续跳过过期事件，同一订阅者不并发重叠。Closed/取消结束。容量1降低积压，但不能代替 Lagged 和过期保护；本任务用模拟订阅者验证，不提前写 PM。
ticker tokio::select! biased（cancel 优先），退出前更新 running；shutdown await 完成后保证不再发送。不要靠 channel close 才停止消费者，不引入 watchdog 或自动拉起。

## D4 Backend 实际接线
backend/src/main.rs 使用 Tokio main，仍经原 Config::load/defaults，配置无效退出非0。建立 SIGTERM（现有 bridge stop 发 TERM）和 Ctrl-C 的信号接收后启动唯一 Heartbeat，再进入等待信号的实际运行循环。信号注册失败应退出非0；任一停止信号到达调用 shutdown().await，成功退出0，异常返回非0并输出明确错误。用当前同一 Backend 进程，不建外部 worker、额外端口或后台脚本，不修改 bridge CLI start/stop/restart/status。
0204 验收针对独立 Heartbeat + Backend 运行/停止接线，不宣称 PM 双巡检、跟催、真实适配器、Web 或 NATS 已实现。未来热切换仅 PM 模式，Heartbeat 周期按启动配置，不研发通用热更新。

## D5 DoD 及验收
新增最多5项（可合并多断言，测试 fixture 不接真实外部服务），至少覆盖：
1. 零/不可表示周期拒绝，默认配置5秒、首 tick 延时、递增序号/真实 status（paused time）。
2. 两独立订阅者；慢订阅者 Lagged/跳过积压，不影响快订阅者或 ticker；停用一个 receiver 不影响其他。
3. 大步推进时间 / MissedTickBehavior::Skip：没有补发 tick 突发、只核算实际发布；模拟消费者跳过超期 tick。
4. CancellationToken 停止、重复 shutdown、channel Closed、停止后拒绝订阅且无后续 tick；Drop 兜底取消。
5. Backend/CLI 接线验证：隔离配置/目录及测试进程 start/status/stop，SIGTERM 正常退出，PID 所有权与原 CLI 行为不回退。可用独立实机验收替代额外自动测试；不得调用1.0生产服务或真实Agent。记录实际过程及耗时。
运行 cargo fmt --check（仅受影响文件范围）、cargo test --offline（15项既有回归加新增），cargo llvm-cov --offline --json --summary-only 验证 heartbeat 核心行≥90%，必要场景全部通过。普通单元≤1秒、相关模块≤30秒、全量≤3分钟为目标；首次编译、实机进程验收单列，不混用。以独立真实测试输出和准确HEAD交 GPT 终审；合入目标仅 bridge2.0，main 不动。
