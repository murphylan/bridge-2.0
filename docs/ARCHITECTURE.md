# Bridge 2.0 总体架构（第五章）
状态：总体设计已确认；六项重点 POC 已有记录，R01/R02 及真实集成仍待验证。继承经验，不继承历史包袱。全新工程、文档、配置、测试及部署；1.0 仅参考经核验的思路、片段和资产，不修改 1.0。

## 5.1 物理架构
macOS 本地 GPT 与 Muse 各一个主会话。三个主要常驻服务：Rust Backend（Axum/Tokio）、NATS Server（JetStream/async-nats）、Next.js Web（React/Zustand）。SQLite WAL/SQLx 内嵌，Markdown/Git 项目知识，TOML 配置。默认 loopback，不引入公网暴露、Tailscale、容器编排、微服务、Redis 或独立监控平台。
统一非驻留 CLI：bridge start/stop/restart/status/version；其他命令按实际需要增加。保留 cargo、npm、nats-server 原生开发命令。Web 重启不影响通信；Backend 重启不清空 NATS；NATS 故障 Backend 降级而非退出，恢复后重连。实际验证后冻结实现。

## 5.2 工程与模块
单仓库 backend/、web/、docs/、skills/、config/、必要 scripts/。Backend 单 Cargo package：src/main.rs、lib.rs、app.rs、bin/bridge.rs、api、heartbeat、patrol、message_channel、agent、shell_executor、task、system、storage、config；migrations、tests。简单模块可单文件，不预建空模块，不强制多层架构。Web 持久化 Layout、独立区域组件、store/hooks/lib/api/types/public/tests；不直接访问 SQLite/NATS。开发运行目录候选 ~/.bridge-2.0，与 1.0 隔离，最终路径待部署设计。

## 5.3 协作与依赖
Heartbeat 提供周期订阅/取消订阅，不判断业务；慢订阅者不阻塞其他模块，不无界重叠。PM 订阅 Heartbeat，巡检 Agent 与 Message Channel 两个对象，支持巡检及巡检+跟催；会话级，不依赖任务绑定。PM 直接经 Agent Adapter 读取，跟催经 Message Channel。Message Channel 统一 Agent 出站消息，NATS 持久化、消费确认、恢复；Adapter 执行实际发送。NATS ACK 不等于 Agent 实际送达。目标会话 FIFO 消费；未知送达不盲重发。按 [F02 最新通信容错裁决](features/F02-PATROL.md)，Heartbeat/Patrol 和两个目标独立推进，单条 Unknown 有界对账后可持久化隔离并释放队头（非 Delivered），其他模块和另一目标继续运行。每目标最多一个实际发送者，无独立死信服务。
Agent Adapter 分别封装 GPT macOS AX 与 Muse CLI，候选方法 discover/read_recent/get_state/send/confirm_delivery；静态文本最近 turn、草稿判空、busy、写入回读、fresh_echo。禁止滚动抢焦点、覆盖草稿。自检由统一 Bridge Skill 指导 Agent 自主执行，不设独立模块、定时器或 Heartbeat 订阅。Shell Executor 经 Channel 返回真实结果。Task 使用 SQLite，项目知识由 Agent 使用 Markdown/Git 维护，System 使用 OS 数据。无循环依赖，不新增通用内部 Event Bus；直接方法、Heartbeat、Channel 各司其职。统一 Bridge Skill 为纯文档，包含协作与自检。

## 5.4 REST 数据契约
REST + JSON + OpenAPI，/api/v1；不采用 GraphQL。Axum/Serde/Utoipa 生成 OpenAPI，openapi-typescript 生成 TS 类型。四类接口：Snapshot、Resource、Operation、System。候选 GET /api/v1/factory/snapshot 每5秒统一读取 tasks/metrics/agents/heartbeat/patrol/messageChannel/shellExecutor/system/alerts/events；详情按需分页，操作 POST/PATCH，长操作 202 + ID 后查询真实结果。健康区分 /health/live、/health/ready 与模块状态。JSON camelCase、Rust snake_case、UTC RFC3339、显式单位 durationMs、字符串 ID、稳定枚举、原生 HTTP 状态及 RFC9457 错误；成功直接返回数据。字段及路径细节待方法级设计。缺失、零、陈旧、错误、关闭区分；部分降级保留最后有效数据，不要求跨模块全局事务。
Web 单一轮询控制器、Zustand 精细订阅、稳定组件及交互状态，局部更新不刷新页面。真实事件驱动动画，初次快照不重放历史；去重、有限队列、后台暂停/恢复同步；不新增事件服务。详见 features/DIGITAL-FACTORY.md。

## 5.5 数据与知识
唯一权威来源：NATS 管队列及消费；SQLite WAL/SQLx direct SQL/migrations 管任务、实际交付事实及必要记录；Markdown/SVG/Git 管正式知识与定义；TOML 管配置；OS 管资源数据；Rust 内存管瞬态；日志用于诊断；Zustand 非权威。模块拥有各自表，不引入 ORM 或复制完整队列。发送或隔离终态持久化后、ACK 前崩溃时只补 ACK；Unknown 先对账，不盲目重发。记录 reason、首次未知时间及隔离处置，状态写失败不放行，恢复须验证，不宣称 exactly-once，不引入分布式事务。原子任务及 DoR/DoD 项保存在 SQLite，项目文档可作为约定及证据引用。四状态 Pending/InProgress/Completed/Cancelled；无阶段字段、阶段历史、依赖门禁及级联状态。Agent 理解维护知识，Bridge 定位展示；不做 RAG/向量库。过时文档核查引用后删除，保留 Git 历史。必要记录保留策略待设计，不清除未闭环事项；SQLite/NATS 原生备份恢复待验证，不持久化高频性能采样。

## 5.6 配置及生命周期
bridge.toml 统一用户配置，Backend/CLI 共用加载逻辑，Web/NATS 映射原生配置；默认值与覆盖、绝对路径、明确错误、密钥独立。整体启动检查配置、目录、权限、端口，再 NATS→Backend→Web，停止反序；优雅取消、持久化、退出。独立启动允许明确降级。Tokio CancellationToken 与有界等待。仅 PM off/patrol/patrol+nudge 为已确认的模块热切换；Heartbeat 间隔通过配置确定，不建设通用热更新机制。关闭巡检停止新触发，安全完成在途；关闭跟催仅停止新跟催。验证、保存、应用、反馈实际状态。
Rust CLI + macOS launchd LaunchAgent 为候选，需验证图形会话及 AX/TCC 权限；不自研常驻 Supervisor/Watchdog。幂等命令，核实 PID/端口归属，不杀无关进程，手动停止不自动重启，异常恢复有退避。开发/生产隔离数据端口，不允许 1.0 与 2.0 同时向同一会话发送。

## 5.7 安全可靠性
本地敏感操作使用受控通道/凭据，CORS 非授权，NATS 本地认证，密钥不入 Git。Shell 受控常规研发命令、参数、项目路径、环境、超时、进程树清理、输出及真实退出码；无累计预算、无独立 Shell 设置或逐条人工审批；可信项目不等于任意代码沙箱。
发送前确认目标、busy、空草稿、写入回读、再次安全检查，实际 fresh_echo 才确认送达；会话串行、唯一消息 ID、未知不盲重发。NATS 接收/消费 ACK/客户端发送/实际送达分别记录。局部故障隔离、跟催上限告警、AX 权限失败停止相关操作、NATS 降级、DB 写失败如实返回、Web 陈旧标识。无通用安全引擎、复杂结项门禁、伪造证据。具体恢复与去重策略待验证。

## 5.8 工程质量
以 [工程质量与测试规范](development/QUALITY.md) 为唯一正式定义：质量、数量、时间、范围四维控制；按需测试及有效历史结果复用；正式发布全量回归。无需新增运行时测试管理模块。

## 5.9 架构冻结与后续
十二章设计讨论已确认，参见 [最终裁决](DESIGN-BASELINE.md)。完整方法级设计归档及 R01 Skill 实际加载、R02 Agent 到本地 Shell 请求结果通道验证完成后，才开始正式编码。参见 [可行性验证](verification/FEASIBILITY.md)。成熟通用技术不重复做泛化验证。候选实现不得冒充已验证结果。依赖按需引入：Tower/Tower HTTP、Reqwest、tracing、Sysinfo、Clap、thiserror/anyhow、time、UUID、objc2/Core Foundation；Cargo.lock、rust-toolchain.toml。无独立 API 网关、Swagger 服务或复杂监控平台。

## 5.10 最新部署裁决
第十章精简版优先：三进程、统一基础命令、稳定 Tag、数据保护及环境隔离为必要能力。上述具体目录、端口、启动顺序、launchd、局部命令、恢复及备份实现均为候选，实际研发时调整，不作为提前冻结的额外要求。禁止多个实例同时向同一 Agent 会话自动发送。详细任务设计见 [原子任务](features/TASK-MANAGEMENT.md)。
