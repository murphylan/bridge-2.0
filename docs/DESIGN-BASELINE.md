# Bridge 2.0 最终设计裁决基线
2026-12-25 · 十二章讨论已确认；本文为优先归档的裁决索引，不是完整生命周期指导文档。旧文档冲突处以本文及最新用户裁决为准，后续逐文件修订。尚未开始正式编码。

## 1 产品愿景
继承经验，不继承历史包袱。智能交给 Agent，基础能力交给 Bridge。能删减就不新增，能简化就不重构。真实交付、唯一权威数据、持续进化。

2026-12-28 用户补充确认：核心是用户聊天驱动的持续动态研发，而非固定任务清单。已授权新独立目标通过现有原子任务 API 实时登记并读回、随任务完整记录 DoR/DoD，既有任务实时维护真实责任人/PR/证据，不重复创建；统一快照展示动态任务方块、完整任务详情、真实通信关联及可解释运行指标。任务和通信仍解耦，无新增流程引擎或自动改码机制。以 [产品愿景 §5.1](PRODUCT-VISION.md)、[任务管理 §3.1–3.2](features/TASK-MANAGEMENT.md)、[协作 §3.10](features/AGENT-COLLABORATION.md)、[数字工厂 §16–17](features/DIGITAL-FACTORY.md) 及统一 Skill 为具体最新裁决。
## 2 用户与场景
个人及小团队本地研发；GPT 默认负责需求、架构、方法级设计、文档、审查，Muse 默认编码、独立测试、验收、部署。同一缺陷两轮返修仍失败由 GPT 接手编码。单主线、一 GPT 一 Muse；单 Agent 可在实际权限内继续，不能把自审称为独立验收。
## 3 功能边界
有目标，无固定流程；有约定，无程序门禁；有验收，无复杂结项；有协作，无强制调度。任务与通信、会话解耦。取消五阶段、stage 字段、阶段历史及门禁、级联状态。技术安全约束仍有效。
## 4 数字化工厂
六区域：导航告警、固定空间自适应任务块、研发指标、真实事件驱动工厂动画、当前任务 DoR/DoD 与耗时及实际数据、合并运行指标。统一快照每5秒刷新，局部更新，数字变化才动画；未知不显示为零；不伪造活动。详情抽屉。SVG/CSS，非独立动画引擎。
## 5 架构
三进程 NATS、Rust Backend、Next.js；SQLite 嵌入。六模块 Heartbeat、Agent Adapter、Message Channel、PM Patrol、Shell Executor、Atomic Task。统一 Bridge Skill。Tokio/Axum/async-nats/SQLx/Serde/TOML/tracing；React/TS/Zustand/OpenAPI。无 Python 新后端、独立 PM/Shell 服务、知识服务、流程引擎或自定义运维平台。
## 6 可行性
参见 verification/FEASIBILITY.md。V01 基础读取、V02 NATS、V03 模拟消息、V04 模拟巡检、V05 基础 Shell、V06 基础生命周期；不等同真实产品验收。V07 Web、V08 SQLite 采用成熟技术。编码前 R01 实际 Skill 加载、R02 Agent 到本地 Shell 请求结果通道仍待验证。真实双向发送、崩溃恢复及 Mac 集成待实际验收。
## 7 方法级设计基线
- Heartbeat：Tokio interval/broadcast，默认5秒，start/subscribe/status/shutdown；跳过过期 tick，独立订阅，无持久化。
- Adapter：read/send/confirm_delivery/status；GPT AX 静态文本最后5 turn，不滚动抢焦点；Muse CLI。校验会话、busy、空草稿、写入回读、单次发送、fresh_echo。未知不盲重发。授权继承既有合法方式，实际替代实现待验证。
- Message Channel：publish/consume/deliver/status；JetStream 每目标独立 FIFO，持久化、显式 ACK、max_ack_pending=1；先记录发送意图，实际确认后记录 Delivered 再 ACK；Unknown 按 [F02 最新通信容错裁决](features/F02-PATROL.md) 默认30秒有界只读对账，未确认则持久化隔离状态/原因再 ACK，消费处置不代表送达，终态重投只补 ACK。巡检及两目标独立有界推进，单条异常不得永久阻塞队头，局部故障降级且可见；不建第二队列或 GitHub 自动备援。
- PM：patrol_agent/patrol_channel/check_nudge/set_mode；巡检 Agent 与消息通道，后者只读；V3 独立行帧，启动不追溯，成功发布后推进基线。off/patrol/patrol+nudge 热切换；已送达无回复30秒催办“继续”，最多10次，关闭或闭环取消，不按任务阶段判断。
- Shell：discover_tools/validate/execute/terminate/status；project_id 解析注册目录，不接受任意 cwd；结构化 argv、受控命令、必要环境、超时进程组终止、并发读取输出、截断、去重、真实退出码；结果通过 MC，未知不重执行。无累计预算或独立设置模块。
- Task：create/get/list/update/update_check/metrics；Pending/InProgress/Completed/Cancelled，DoR/DoD 灵活约定，允许新增修改合并拆分取消，不设固定转换及依赖门禁；历史完成记录保留，新缺陷另建任务。SQLite tasks/task_checks，必要 message_deliveries/shell_executions；无 task_stage_history。
- API：/api/v1/factory/snapshot 统一快照；任务、消息、Shell、告警详情按需读取；异步202不代表成功；loopback 与敏感操作授权，RFC9457，OpenAPI 生成 TS。前端持久 Layout、独立区域、单轮询、细粒度 Zustand 订阅，错误保留标记过期的最后有效数据。
- Skill：统一 skills/bridge/SKILL.md，协作与自检；INIT 完整恢复、REFRESH 轻量恢复后实际推进。无独立自检定时器、知识库或 Skill 平台。
## 8 实施计划
V0.1：0201 基础配置、0202 CLI、0203 工厂基础、0204 HB、0205 GPT Adapter、0206 Muse Adapter、0207 MC、0208 PM 双巡检、0209 基础 Skill、0210 真实集成稳定版本。
V0.2：0211 Shell、0212 催办、0213 完整 Skill、0214 原子任务、0215 弹性协作、0216 知识积累恢复、0217 工厂真实指标动画、0218 自我研发与切换验收。编号为规划，非已创建任务。V0.3 自主能力提升、V0.4 完整体验、V2.0 正式验收；后续动态规划。
## 9 质量
核心覆盖率≥90%，必要测试全部通过。新增测试每任务≤5、模块≤8、活跃总量≤150为优化原则非门禁，不删必要测试。单元≤1秒、相关模块≤30秒、全量自动回归≤3分钟为目标，首次编译和实机长跑另计。增量测试按风险，发布全量回归。DoR/DoD 灵活、真实交付、最小验收记录；无签名包及质量引擎。稳定性30分钟/4小时/24小时按风险选择。
## 10 部署（精简版）
保留三进程；bridge start/stop/restart/status/version，尽量无参数。里程碑稳定 Tag；开发与稳定环境隔离，保留配置数据及安全回退，同一会话不得有多个自动发送实例。目录、端口、launchd、恢复及备份细节均为候选，实际研发时调整，不提前建设运维平台。
## 11 知识与进化
Bridge 自身与客户项目知识隔离，同一机制：Skill、原生 Memory、Markdown/Git，AGENTS.md 入口。四层方法、项目、经验、工作上下文为逻辑模型。有效用户裁决 > 项目权威文档 > Skill > Memory > 历史聊天；安全约束始终有效，事实实测。仅积累长期价值，过时文档更新或删除。按根因改进 Skill、Memory、Docs、Code 或工厂展示，不建自动进化引擎。
## 12 最终裁决
六模块三进程一 Skill，原子任务、无固定研发流程、真实交付、弹性协作、持续知识积累。设计先行，关键风险验证后编码。只在 bridge2.0 开发分支归档，不修改 main 或 1.0。完整方法级文档、SVG、旧文档一致性修订及 Word/PDF 尚待交付。

## 13 通信连续性优先（Murphy 2027-01-01 裁决）
Bridge 仅保障 Agent 间消息正常传递，允许偶尔滞后、重复，由 Agent 自行智能判断。通信连续性优先，不追求绝对零重复、零延迟；能删除的门禁就删除，能简化的逻辑就简化，但不得破坏已有功能；不增加复杂状态机，不承担 Agent 业务判断。确认自有残留草稿后直接复用现有发送方法恢复通信（maybe_submitted 允许一次恢复性提交，持久化标记防无限重试）；人工草稿保护与 0115 最小化机制不回退。
异常恢复可能重复发送时，重新组装的恢复消息可末尾追加统一 Bridge 通信恢复备注，提示 Agent 自行判断、避免重复执行业务操作；已残留自有草稿直接提交，不为加备注重写；正常转发不加备注。不增加独立模块、复杂状态机或额外通道，不影响通信协议与 0115。
