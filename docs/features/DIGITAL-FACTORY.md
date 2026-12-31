# Bridge 2.0 · 4.9 数字化工厂
状态：产品设计已确认；技术验证与方法级设计待完成。2026-12-25。

## 1. 定位与边界
数字化工厂是 Bridge 自身能力的可视化窗口及用户交互入口，而非普通项目管理看板。底层架构尽量简单，数据展示尽量丰富，运行过程尽量透明，让用户感觉 Bridge 就是自己的助手。参考 1.0 大屏视觉布局及经验证的资产，在全新工程中独立实现，强化科技感与生命力。仅一个 GPT 与一个 Muse 主会话。Bridge 不做业务语义判断，不恢复复杂结项门禁，不为 UI 改变 PM 或消息通道职责。

## 2. 功能区域
| 区域 | 内容 |
|---|---|
| ① | 顶部导航、全局告警图标、设置；点击告警打开右侧抽屉 |
| ② | 固定空间内自适应任务方块 |
| ③ | 项目研发指标 |
| ④ | 中央角色、真实电流及工厂动态 |
| ⑤ | 当前任务量化进展 |
| ⑥–⑨ | 合并为统一运行指标区，保留有价值的底层信息 |

### 2.1 任务方块（4.9.9）
固定容器，CSS Grid 自适应方块大小，一任务一块，类似俄罗斯方块叠放，按状态分组自下而上组织。完成绿色、进行中蓝色、推荐紫色、待办灰色；推荐是展示属性而非生命周期状态。DoR 缺失可用橙色边框提示，不新增状态。悬停摘要、点击抽屉查看任务、需求、设计、DoR/DoD、交付记录。后端提供事实，前端展示；复用统一刷新，不新增图形引擎。

### 2.2 研发指标（4.9.10、4.9.11-A）
项目级效率与质量指标，紧凑 3×3 为初始布局而非永久数量上限。候选：今日完成、今日交付、项目完成率、平均耗时、评审轮次、返修、测试通过率、DoR、DoD。优先呈现 DoR 就绪任务、未就绪任务、缺失项，具体布局按真实数据调整。DoR 就绪不代表立即启动；抽屉列明缺失项、原因、来源文档，帮助用户补齐。复用已有定义与检查，不新增复杂门禁。Rust API 轻量聚合，禁止前后端各算一套。指标缺失显示 —，真实零显示 0。

### 2.3 中央动画（4.9.11）
选择性参考 1.0 角色、场景和动画资产，不整体迁移组件，提升光效与科技感。Heartbeat 金色脉冲；PM 巡检动画；GPT 蓝色电流、Muse 绿色电流；跟催橙色；自检光环；Shell 工具动作；交付端点亮；故障红色、熔断停止相应流动。通信进入通道、发送、确认送达分别依据真实事件，不能用固定延时假装成功。环境光效可持续，业务动画必须由真实事件驱动。首次加载只建立基线，不回放历史。优先复用轮询和事件记录，确有必要且验证后才考虑 SSE。事件去重、有限播放、高频视觉合并、后台暂停。中央角色及线路可点击查看事实，不承担控制职责。候选事件字段 id/type/source/target/timestamp/correlationId，待实读验证。

### 2.4 当前任务（4.9.12）
高密度量化卡片，五阶段（需求、设计、开发、测试、交付）各节点数量及耗时；DoR/DoD 完成情况、测试、覆盖率、评审、返修、提交、文件、代码行、构建、总耗时、阶段耗时、最近活动、PR、负责人、分支。仅展示真实可取得的数据。消息、跟催、Shell、自检等只有可靠任务关联才纳入任务卡，否则展示在全局指标。PM 和消息通道仍以会话为依据，不为统计强制任务绑定。数字摘要、详情、原始事实三级展示。

### 2.5 统一运行指标（4.9.13）
自适应指标卡片，不强制等高或固定数量。候选指标池：
- Heartbeat：周期、次数、订阅者、最近触发、耗时、错误。
- PM：Agent 与 Message Channel 双对象巡检、成功、跟催、最近活动、异常。
- Message Channel：总量、双向量、排队、发送中、确认送达、失败、延迟、队列深度。
- Agent Self-Check：完整/轻量次数、成功、最近时间、耗时。
- Shell Executor：执行、成功、失败、超时、平均耗时、当前命令。
- Collaboration Skill：版本、加载时间、结果（若有真实记录）。
- Project Knowledge：文档数量、更新、版本。
- System：CPU、内存、进程、运行时长、API、版本、启动时间。
- Alerts：异常、恢复、熔断及待关注事项。
区分运行故障、DoR 缺失、明确待用户决策、推荐任务；不得将后几项伪装成系统故障。临时恢复有记录，持续异常提示。可未来复用统计形成 Bridge 今日工作摘要，不新增智能决策模块，不虚构节省时间或效率倍数。新能力迭代时同步考虑可视化。

## 3. 视觉规范（4.9.14、4.9.14-A）
数字优先，高密度、低文字负担、轻边框、深空蓝背景、青蓝与翡翠绿电流、半透明面板。候选色：总量 #E2E8F0，成功 #34D399，活动 #38BDF8，待处理 #FBBF24，失败 #FB7185，推荐 #A78BFA，耗时/性能 #2DD4BF，缺失 #64748B。状态不能只靠颜色表达。候选字号：核心32–40、主要22–28、辅助14–18、标签11–13；等宽数字，千分位、百分比一位小数、分数、ms/s/m/h/d。具体视觉参数待原型验证。
统一 Number Bounce：旧值退出，新值像小人轻跃、落地回弹；增加向上、减少轻沉回弹、成功绿色微光、失败红色短提示。真实事件联动中央角色、电流、数字；未变化不播放。候选350–500ms、普通3–6px/核心6–10px、增量浮标600–800ms、缩放约5%、微光300–600ms。高频合并，CPU/内存等指标适度节流，后台暂停，尊重减少动态效果设置。共享 React AnimatedNumber + CSS，不新增动画引擎或后端负担。专项规范与可运行模拟原型作为视觉验收依据：
- [数字跃动规范](../BRIDGE-2.0-NUMBER-BOUNCE.md)
- [HTML 动态原型](../NUMBER-BOUNCE-DEMO.html)
原型数据及延时仅用于演示，不能作为生产事件。

## 4. 统一交互（4.9.15 D01–D11）
L1 大屏核心数字、状态、动画、方块；L2 Popover 定义、口径、摘要；L3 Drawer 原始事件、记录、文档、原因。有详情价值的数字可点击，直接打开 Drawer，无须先悬停。统一右侧覆盖式 Drawer，不挤压布局，不嵌套抽屉，内部可导航返回。角色、线路、任务、告警均可查看相关事实。详情按需加载，历史分页；后台刷新不关闭抽屉或打断阅读位置。待关注事项聚合已有事实，不新增业务判断。优先复用 AnimatedNumber、MetricItem、MetricPopover、DetailDrawer、StatusIndicator、EventList 等组件，不强制过度拆分。

## 5. 数据与 Web 架构（4.9.16 D01–D35）
正式选型：Next.js App Router 持久化 Layout + React 独立区域组件 + Zustand 精细化数据订阅 + 统一轮询机制。TypeScript、CSS Grid、SVG/CSS 动画。Parallel Routes/Slots 仅在真实独立路由需求时选用，不作为默认区域划分；Slots 本身不提供实时局部更新。
API 正式选型：REST + JSON + OpenAPI，不引入 GraphQL。统一快照与按需详情接口。
数据链路：2.0 模块权威事实 → Rust API 轻量投影/统计 → 单一 Factory Data Controller → Zustand Factory Store → 字段级 Selector → 独立 UI 组件。State、Metrics、Events、Details、Alerts 五类数据。同一事实唯一权威来源，同口径数值一致。Web 不承担业务统计判断。默认5秒统一轮询，与后端 Heartbeat 独立；详情按需读取。初始快照建立基线，新增事件优先利用已有记录增量读取，去重、有限顺序播放；缺少增量能力先验证最小扩展。动画队列与业务队列分离。
硬约束：统一刷新数据而非页面。禁止周期性 location.reload、router.refresh、整页重新挂载、每指标独立定时器。稳定组件 key、引用复用、字段级订阅、必要 React.memo；只有变化字段驱动相应 UI，中央动画实例不重置，任务方块不无故重排，Drawer/Popover/滚动/输入不丢失。允许 API 返回完整快照，前端轻量比较，不强制差量协议。
区分真实零、缺失、过期、异常、关闭。失败保留最近有效值并标记过期，不将失败转成零，不把过期等同模块故障。每指标明确来源、范围、计算及更新时间；消息送达以有效确认计数，送达率分子分母同范围，巡检按实际完成、跟催按实际发出、Shell 按实际启动统计。不得虚构数据。
候选目录：app/factory/layout.tsx、page.tsx；components/factory/{Navigation,TaskBlocks,ResearchMetrics,FactoryScene,CurrentTask,RuntimeMetrics,DetailDrawer}.tsx；store/factoryStore.ts；hooks/useFactoryRefresh.ts；lib/factoryApi.ts。具体接口、方法和路径待验证后冻结。

## 6. 性能与稳定性（4.9.17 D01–D14）
全天候常驻。单一有效轮询控制器，前次未完成不重叠同类请求，卸载取消请求、清理定时器和订阅；失败适度退避，恢复自动同步。后台暂停动画、降低刷新频率，回前台同步当前状态不补播积压动画。CSS transform/opacity、SVG 优先，不用高频 React State 驱动每帧。高频事件合并视觉但最终统计准确。Store 只保留当前展示数据，历史按需分页，动画队列有限、播放后释放。局部渲染异常隔离，动画故障降级静态数据。Web 不重启后端，不承担 PM/Supervisor/Watchdog 职责。
验收目标：24小时连续运行；周期整页刷新0次；重复控制器0个；未变化数字跃动0次；交互状态丢失0次；前后端同口径对账全部通过；API恢复自动同步；内存无持续异常增长；活跃动画尽量接近60FPS（性能阈值待实测冻结）。准确性优先于视觉性能。

## 7. 1.0 经验参考边界（4.9.18）
继承经验，不继承历史包袱。2.0 前端为全新 Next.js 工程，布局、任务方块、五阶段、DoR/DoD、指标、通信、告警、交互及数据层独立设计实现。仅选择性借鉴经过验证的角色视觉资产、SVG、CSS、动画代码片段及测试经验，不整体迁移旧组件、工程或文档，不继承复杂结项门禁与多 Muse 会话展示。不修改1.0。
不新增独立指标服务、事件总线服务、时序数据库、监控平台、大型动画引擎或不必要的推送协议。

## 8. 技术可行性验证与研发顺序
| 编号 | 验证 | 状态 |
|---|---|---|
| V01 | 实读1.0角色、SVG、CSS、动画及组件，验证可借鉴的技术思路、片段及资产，不整体迁移 | 待验证 |
| V02 | 持久化 Layout 与局部更新，不重新挂载骨架 | 待验证 |
| V03 | Zustand Selector，验证无关组件不因 Store 更新重渲染 | 待验证 |
| V04 | 单一轮询、去重、取消、恢复、交互连续性 | 待验证 |
| V05 | 对照 HTML 原型验证数字跃动 | 待验证 |
| V06 | 核查真实 Rust 事件及增量读取，验证动画准确性 | 待验证 |
| V07 | 逐项核查指标数据存在性、来源与统计口径 | 待验证 |
| V08 | CPU、内存、动画、24小时运行及异常恢复 | 待验证 |

产品设计确认 → 正式归档 → 实读仓库与最小原型验证 → 方法级设计（接口、数据模型、组件及方法职责）→ 研发任务拆分及验收冻结 → Muse 正式编码、独立测试与部署。GPT 负责设计、验证、文档、审查裁决。当前不启动正式功能编码，不修改 main，不影响1.0。
本文件为已确认设计的合并归档，不声称技术验证通过。候选指标、视觉参数、接口和目录须在验证阶段明确；设计图最终美术资产仍待确定。


## 9. BRIDGE-2-0016 数字工厂真实指标及动画 — 方法级实施冻结（2026-12-26，GPT）

### 9.1 依据、实际现状及交付

基线 199d411ba3d65b1966dab82f80e48849046d8adf（0015 PR25）。沿用本文件 §1–8、DESIGN-BASELINE.md §3/4/7、ARCHITECTURE.md §5.4–5.5、F02 最新容错/催办裁决、TASK-MANAGEMENT.md §7、BRIDGE-2.0-NUMBER-BOUNCE.md、NUMBER-BOUNCE-DEMO.html、AGENTS.md、QUALITY.md。保留用户已确认的大屏布局、深空蓝科技感、中央两角色与真实电流、统一 Number Bounce；视觉展示采用六个区域（原九区的6–9合并），不再设计产品布局。最终裁决取消五阶段状态/阶段历史，故早期五阶段量化卡不再做阶段跟踪或伪造数量；区域5以实际任务、DoR/DoD、交付事实取代。

已实读基线源码：backend/src/api.rs 只有真实任务/项目 REST 和 OpenAPI；factory.rs 的 Factory::projects/list/get/metrics 等唯一 SQLite 方法；Heartbeat::status 有 running/sequence/last_tick_at；Runtime::run_ticks 为四个独立任务，Patrol::tick_source、Channel::publish/consumer_info、Runtime::deliver_one/maybe_nudge/commit/send_bounded、executor::run_in/agent_run 有真实操作，但无统一展示投影；main.rs 已有同进程 Axum loopback listener、BRIDGE_API_TOKEN 及 Config.api_port/web_port；web/package.json 在此 ref 不存在。Shell 的 agent_run 是现有函数，尚未核实有生产入口持续调用；Skill 是 Agent 文档，无运行时回执。未声称已做真实浏览器 POC 或 macOS 验收。现有 HTML 原型仅供视觉对照。先以本规格在独立环境完成最小真实快照/轮询及 Number Bounce 联动检查，再扩展其余区域，不另立泛化验证工程。

交付为现有 Rust Backend 的只读投影 + 新 web/ Next.js 实际工程，保留 NATS/Backend/Web 三进程。一个任务分支、独立 PR；可先在同一分支完成后端/契约，再实现 Web。不得新增独立指标、事件、监控、Shell 服务、总线、数据库、任务影子状态、SSE/WebSocket、Python、Supervisor/Watchdog、复杂阶段或虚假运行数据。仅为展示增加必要的有界内存观测；不改变业务分支、发送顺序、超时、确认、NATS/Heartbeat 调度、Runtime 持久化/ACK 逻辑或 1.0。0018 催办积压验收独立，0016 不顺手改催办算法。现有设计许可的真实指标来源与无法取值的状态见下表。

### 9.2 数据 DTO、指标口径与唯一权威

新建 backend/src/telemetry.rs（仅进程内观测）和 backend/src/system.rs（OS 采样）或等价最小文件组织；DTO 与聚合 handler 放现有 api.rs / 单一 dashboard.rs，lib.rs 导出必要模块。API JSON camelCase，时间 UTC RFC3339 或明确 *AtMs Unix 毫秒（下列 DTO 使用 sampledAtMs）；持续时间 durationMs、字节 bytes、百分比 cpuPct/memPct 0–100，TaskMetrics.completionRate 沿用 0–1。每个区块统一 Sample<T> = {state:"fresh"|"stale"|"unavailable"|"off", sampledAtMs:number|null, source:string, value:T|null, reasonCode?:string}；fresh 的 0 是真实零，unavailable/null 不伪造零，错误保留上一有效值并 stale（没有上一值则 unavailable），off 只在确知功能关闭时使用。时间/版本/源不同不要求跨模块全局事务；同一模块数值来自同一读取，任务指标和列表独立读取可能遇真实并发修改，Web 不强行校正，以后续快照同步。

| 展示项 | 权威来源与计算 |
|---|---|
| 任务方块、已完成/进行/待办/取消、完成率、DoR/DoD、缺失项 | Factory::list/get/metrics 真实 SQLite，原 DTO 不重算。新增 Factory::recommended_pending(project_id) 只读查询返回一个已具备≥1 DoR且全 Pass 的最高 priority Pending（沿 list 的 priority DESC, created_at ASC, id ASC 排序；复用 metrics 的 DoR 谓词，若无返回 null），只作展示，不写状态/派发；取消任务用中性样式。今日完成仅以当前 Completed 且 completed_at 在明确 UTC 当天的范围计算（标注UTC，不作当地时间推断），在 Factory::metrics 现有事务内可追加字段 completedTodayUtc，禁止另建统计表；取消不计完成。无阶段时间/实际部署事件时不显示“今日交付”、评审/覆盖率/返修等虚假数值。 |
| 当前任务 | 用户点击选中的真实 taskId 或未选择时第一项 InProgress（同现有排序）；没有 InProgress 显示无当前任务，推荐任务不冒充正在进行。Factory::get 返回 title/description/status/assignee/branch/prNumber/revision/checks/blocker/resolutionNote/createdAt/updatedAt/completedAt 等，只显示实际存在字段/引用；createdAt→completedAt 或现在只能称“登记至完成/当前时长”，不是开发净耗时。DoR/DoD 分数来自 checks，缺定义显示未指定，不能用检查数代替任务完成百分比。通信/Shell/自检没有可靠任务绑定时只显示全局。 |
| Heartbeat | Heartbeat::status() 原生读取 running,sequence,last_tick_at；周期 Config.heartbeat_secs；lastTickAtMs 由同次单调时钟 elapsed 换算墙时（无 tick→null），不新启动 Heartbeat。实际 sequence 增加才金色脉冲；stale/停止不动画。 |
| Agent/Patrol | Runtime::run_ticks 的两路实际读取和 Snapshot.observe/invalidate、tick_source 完成处；每目标统计自本进程起真实完成巡检轮数、读成功/失败、最近观测/变化、发布失败。读失败不计成功；未结束不计完成；读取成功而 publish 失败如实分别展示。活动/空闲采用同现有 Snapshot.fresh 和5秒规则，只称观测状态，不猜思考/内部在线状态；无有效快照为 unknown；不向 UI 暴露 Turn/raw history。 |
| Channel | 每目标 consumer_info 的实际 num_pending/num_ack_pending；在已存在 Runtime 巡检读取处更新，查询失败标 stale/unavailable，不能将 ackPending 当发送中或 delivered。发布确认数取实际 JetStream PubAck；两个目标分别统计；broker ACK 与真实送达分列。NATS 失败只显示对应降级，不阻塞任务/Heartbeat/系统。 |
| 转发、发送中、失败、Unknown、Parked、跟催、最近通信 | Runtime 真正启动 Adapter 尝试、成功持久化状态转换、真实结果及 ACK；区分尝试、当前在途、明确失败尝试、Unknown 与隔离终态；只把强回读且 Delivered 持久化成功计入已确认送达。明确失败后合法重试不计为新的已发布消息，补 ACK 不增加 Delivered，Parked 不是 Delivered。跟催单列尝试/实际已确认，不入 Channel 正常统计，不把进入 maybe_nudge 计发送。全部事件计数为本运行实例期间观测（since startedAtMs），不是今天总量/累计历史；可展示真实0，重启清零时明确新实例。不从完整 ledger 补造历史统计、不清理原状态。 |
| Shell、Skill、自检、知识 | 若现有运行入口实际调用 executor::run_in，才取真实 spawn/exit/duration/timeout；未接入同一 Backend 的调用路径无法观测则 unavailable，不新建 Shell API 或平行账本。Skill/自检无独立真实回执，不从“继续”推导成功/次数。知识仅可在确认项目 root 内只读已存在 bridge/KNOWLEDGE.md 的文件存在/mtime，禁止跟随越根链接、扫描整个工作区或暴露正文；元信息无法可靠取得显示 unavailable。不读原生 Memory。 |
| 系统 CPU/RAM/运行时长/版本 | sysinfo（锁定与现有 Rust 兼容版本、Cargo.lock），全机 CPU global_cpu_usage 百分比、used_memory/total_memory bytes 与 100×used/total，首次 CPU delta 未成立 null、无效/分母0 null；采样时间及范围标明“本机全局”，非 Backend 进程。main 真实 pid、CARGO_PKG_VERSION、启动 Instant/startedAtMs/uptimeMs。API成功仅说明此接口成功，不等于所有组件健康；Web 失败保留标过期。 |
| 告警 | 来自真实读取失败、NATS连接/消费失败、发送 Unknown/Parked、明确持久化/采样错误等事实；稳定 code+target 键，恢复后消除当前故障或标恢复，保留有界最近事件；DoR缺失/待用户裁决另作提示，不合成虚假告警或红色故障。未实现主动探测时不冒充健康。 |

### 9.3 Rust 方法级接线（纯观测，不干预通信）

| 方法 | 输入 → 行为 → 输出/失败 |
|---|---|
| Telemetry::new(started_at_ms), record(event), snapshot(after_cursor) | main 一次 Arc 共享；有界投影小锁只复制/改内存，不锁跨读取/发送/ACK/SQL、不得等待远端或落盘。记录稳定 epoch（进程启动纳秒+PID 等唯一实例标识）、单调 seq、type/source/target/correlationId/atMs/reasonCode；固定方向计数/最新状态，最多128条元数据事件、最近通信最多10条发送记录（按发送时间新→旧，正文仅会话实际发送的最多500字符预览，内存保留，不持久化、不复制普通/历史聊天或 before；后续确认更新同条记录，故障原因脱敏，不暴露 worker stdout/token）。计数不因 ring 淘汰回退；ring 丢失时 cursorGap=true，客户端直接同步最新值不补历史动画。只读 snapshot 无副作用；观测失败/锁异常降级显示，不影响业务或阻断 ACK，不上报原始敏感内容；不另起 event loop 或后台写任务。 |
| main / ApiState | 注入同一 Telemetry Arc、既有 Heartbeat 状态只读句柄、SystemSampler 及 Factory；保留原 token/auth、loopback、唯一发送锁、唯一 Runtime、四子任务与关闭顺序。Runtime 关闭/未启用及 NATS connect 失败通过主流程现有分支观测，不能以 process alive 推断通信正常。API独立失败仍不影响巡检；API state 在停止后释放，不阻碍 Heartbeat/Runtime join；既有测试构造器可通过缺失观测状态明确 unavailable，不启动第二个 Runtime。 |
| Runtime::run_ticks / Patrol::tick_source / Channel::publish | 在既有真实读取返回（成功/失败）及单轮处理完成处调用 record，不因 API 页面开启增加任何窗口读取；复用 run_ticks 原有 consumer_info 查询结果记录目标 p/a 和真实采样时间，失败记录 reason，不重查 NATS、不改变原短路/调用。Channel::publish 现有 PubAck 已等待，可返实际 stream sequence（原 callers 同步调整返回 Result<u64,...> 仍是服务确认才成功）；tick_source 在成功后记 source→target、target:seq、published 事件并照旧推进基线。不得在新帧发现或 publish 提交未确认时算发布成功。 |
| Runtime::send_bounded / deliver_one / commit / maybe_nudge / nudge_intent_blocking | 复用实际调用入口，传入已有 id（正常 target:streamSeq，催办 nudge:target:timestamp）和 kind；在实际调用 Adapter 的任务开始/返回处观测 attempt、outcome，不能在仅持久化意图/读取时称实际发送。失败分类 Wait/Unavailable/Message 仍走原逻辑；Unknown/Parked/Delivered 等业务处置事件只在原 commit 成功后的真实状态转换处记录（旧→新转换一次；Parked ACK确认、Delivered 补 ACK 不再增计；重启恢复已有终态不补历史）。正常 Delivered 记录后 ACK outcome 独立更新；持久化失败即使 native echo 已见也不能计入确认送达。催办 Delivered 及 Unknown 后确认在原 commit 删除成功后记录一次；明确失败只计尝试失败。send_bounded 实际未结束的 handle 不伪造完成。关联正文只在实际送入统一 Adapter 的有限预览，不为观测新增发送或延长生命周期。禁止替换原业务方法、修改尝试、ACK、重试/隔离或 nudge 时机。 |
| executor::run_in / agent_run | 只在既有真实 Backend 同进程调用可用时通过可选共享 observer 记录 spawn 成功及最后实际 exit/timeout；校验拒绝与 spawn 失败不是执行成功；无生产调用链时标 unavailable、保留原方法，不为展示开新执行入口、不采集命令参数/输出。实测必须经现有白名单真实执行，不用伪造计数；若仍无端到端入口，列入0018验证。 |
| SystemSampler::sample(now) | 缓存最近 OS 真实采样；单个 sampler、最短5秒间隔（已知 CPU minimum update interval 也须满足），并发请求复用，首次 CPU 显示 unavailable；必要 spawn_blocking 有界执行、超时保留上一样本标 stale，不占 Runtime 锁、不启动常驻采样线程服务或每指标计时器。CPU/RAM 分别校验，数值超范围/非有限拒绝，不以0补齐。 |
| Factory::recommended_pending / metrics / get / list | 只读推荐查询用现有 DoR 谓词及排序；metrics 在既有只读事务补今日完成真实查询，原字段口径不改；复用 TaskQuery 分页和 TaskDetail，不重注册/改任务，不另算第二套指标。 |
| api::factory_snapshot(State,ApiQuery<SnapshotQuery>) | GET /api/v1/factory/snapshot?projectId=&taskId=&afterEpoch=&afterSeq=&offset=，projectId/taskId 可选；检查任务属于所选项目，未知项目/任务404、非法参数400，项目未指定返回项目列表及全局信息，不伪选；项目存在时复用 Factory::projects/list(limit=200,offset)/metrics/recommended_pending/get，未指定 taskId 可选第一 InProgress（查询 status=InProgress limit=1）。每源独立有界读取，部分异常作为 Sample，不吞鉴权或请求错误；HTTP 200 不等于模块全好。统一输出 {generatedAtMs,epoch,eventCursor,cursorGap,projects,selectedProjectId,tasks,taskMetrics,recommendedTaskId,currentTask,heartbeat,agents,patrol,channel,communication,shell,skill,knowledge,system,alerts,events,recentCommunications}，其中按来源使用 Sample，任务列表保留 TaskPage.total/limit/offset；全局指标明确 global，不随项目切换伪变化，eventCursor 为本轮最大 seq；首读或 epoch不符返回当前状态和 cursor、不回历史事件；afterSeq 在有效窗内返回有界 seq>afterSeq 事件，超窗返回 gap；events 与相应计数同一 Telemetry 快照。后台任务继续，不调用任何控制/发送/消费动作。Utoipa 把真实 DTO/路由/Bearer/错误纳入现有 openapi.json。 |

最近通信只展示最后10条发送记录（包含真实跟催，不包含未发送积压），送达状态可为尝试/明确失败/Unknown/Parked/Delivered；正文预览仅在本机内存、不长期保存。原发送权威状态中未闭环所需证据不清理、不为展示复制到新账本；告警原因只传稳定脱敏 code，详细只保留原有诊断途径。既有通信状态文件不是 UI 历史源。统计和事件无法证明的情况标未知/仅当前运行期，不宣传 exactly-once 或历史完整性。

### 9.4 Web 方法级契约

web/ 全新 Next.js App Router + React/TS/Zustand/CSS Grid/SVG/CSS；版本按实际兼容 Node 24 与锁文件冻结，不引入动画引擎。使用已批准视觉参考和合法自有资产；内嵌角色/线路 SVG 可独立绘制，不复制第三方角色和旧项目整体代码。既有 docs/NUMBER-BOUNCE-DEMO.html 仅验视觉；无生产 mock 或自动随机数。按 Config.web_port（默认值以现有 Config 为准）启动 loopback Web，开发/验收与 1.0 完全隔离。Backend API 凭据仅存在 Next 服务端环境 BRIDGE_API_TOKEN，端口从已确认 Config 映射（非浏览器传入）；不放 NEXT_PUBLIC、JS bundle、localStorage、URL 或日志。单一同源只读 Route Handler 代理固定 loopback snapshot、任务详情及必要项目读取路径，校验项目/任务 ID、查询参数、Host 为实际本机地址/端口、同源请求/拒绝跨源、无透传任意 URL/方法/Authorization，禁止缓存敏感响应、CORS 或公网监听；服务端请求 abort/timeout，失败返回真实错误，不暴露 token/内部异常。现有 Agent 写 API 不由 Web 开新写口。以真实 OpenAPI 生成 TS 类型（受控本地构建或生成步骤，产物可提交，不带凭据）。

| 方法/文件（可合并最小组件，职责不变） | 契约 |
|---|---|
| app/factory/layout.tsx / page.tsx | 根路径到 factory（仅一次导航），持久布局挂载一个 FactoryController，六个区域与一个 DetailDrawer；页面设置/项目切换不重挂载根、中央场景及无关卡。Selector 与组件 stable key 用真实 ID，默认选择首个实际项目，仅 UI 偏好可本地保存项目 ID；已存 ID 不在列表时回退有效项目/空，不硬编码 bridge-2.0。项目选择只影响任务数据，不改变 PM。 |
| lib/factoryApi.ts::fetchSnapshot(query,signal), fetchTaskDetail(id,signal) | 同源 GET Route Handler，no-store，5–8秒有界请求，验证返回基本契约，取消/错误不当空数据；按真实 generatedAtMs 与请求 generation 防旧响应覆盖新项目。详情按需，读回最新 revision；任务分页保留 total，未加载页不得显示“全部已展示”。 |
| hooks/useFactoryRefresh.ts::start/refreshOnce/stop | 根 Layout 唯一控制器：首次立即获取，完成或失败后 setTimeout（默认5秒，失败指数退避上限30秒）；仅一个在途同类请求，unmount/项目切换 abort，旧 generation 结果丢弃，timer/visibility listener 清理；隐藏页暂停动画并把刷新降至30秒或暂停，回前台立即单次同步、重建事件基线。StrictMode 重挂验证无重复定时器、不用 router.refresh/location.reload、不在各卡片开 timer。 |
| store/factoryStore.ts::applySnapshot / setSelection / markStale / setDetail | 分离 server 数据、selectedProject/task、Drawer/Popover/scroll 等 UI 状态；只替换实际变化的 slice（比较数据值而非 sampledAt 每次强迫全部卡重渲染），任务按 ID 内容比较、未变引用复用；项目切换取消旧任务数据，局部 loading 不重置全局场景。网络错误保留最近有效值、stale 标时，第一轮缺失显示—；真实源 off 区分；比较当前项目与 epoch，重启/初次/gap/前台恢复或 stale→fresh 均静态同步本次数值和 cursor，不追播。字段级 Zustand selector，避免整个 store 订阅；高频事件视觉合并且最终数据准确。 |
| components/factory/Navigation,TaskBlocks,ResearchMetrics,CurrentTask,RuntimeMetrics | 顶部项目切换、真实全局告警与设置入口，区域2 CSS Grid 固定容器按容器尺寸和当前页任务数量自动计算方块边长，按状态分组自下而上，完成绿/进行蓝/推荐紫/待办灰/取消中性、已知 DoR 缺失橙边；有 hover 摘要和可访问状态文本，点击真实 ID 打开抽屉。区域3 3×3 初始密集指标按真实字段，区域5 当前真实任务卡，区域6合并 Heartbeat/双巡检/Channel/双向通信/Shell/Skill/知识/CPU/RAM/告警。系统资源固定单独显示 CPU%/内存%，不藏在详情。不可得用“—/未知/关闭/过期”与来源说明，不硬编码15/18/16/18或虚构效率。设置中提供现有 Skill 的 GPT/Muse INIT 标准提示词和项目公开定位/复制，不自动发送或修改配置、不宣称未接线热切换已可用。 |
| AnimatedNumber.tsx::AnimatedNumber(value,format,semanticColor,importance,stale,animate) | 一套共享组件，立即呈现新值；前值保存在 ref，只比较真实格式化显示且数值有效的新旧变化，初始化/epoch reset/缺失切换/后台/降动态/陈旧静态；增加 upward、减少 gentle downward，CSS transform/opacity 预压→跃起→落地回弹→原位，默认420ms，普通5px、核心8px（允许按正式规范微调），tabular-nums，固定容器/不移动标签。高频更新仅合并视觉、显示始终最新，不堆积 timeout 或动画；CPU/内存只按5秒采样及一位小数变化。语义色按状态非数值增减。动画结束清除 class，prefers-reduced-motion 静态。 |
| FactoryScene.tsx / useSceneEvents::ingest | 两角色 GPT 蓝/Muse 绿、Heartbeat 金、跟催橙、异常红；真实 published 只点亮对应源→Channel；实际 Adapter attempt 点亮 Channel→目标发送线路（未完成不得点亮送达端），Delivered 事件才目标确认回光/送达数字；ACK 单独标识 broker，Unknown/Parked 不显示成功；Shell 确有真实事件才工具动作、自检无证据不播。事件用 epoch+seq 和 correlationId 联动，同一 seq 不重播；一次轮询最多播放同方向/同类型合并脉冲（有限队列≤16，溢出只合并视觉不丢计数），CSS duration 350–500ms，播放完释放，后台/断线/重启/gap丢弃视觉队列而非业务数据。环境光可持续但明显不同于业务脉冲；中央实例不随轮询重建；用户点击角色/线路看全局真实事实。 |
| DetailDrawer/MetricPopover/EventList | 一个右侧 overlay Drawer，显示指标口径、采样范围/时间、真实 task checks/证据、近10通信、当前告警与有界事件；允许抽屉内部导航返回，不嵌套，不挤压布局/丢滚动。异步详情取消过时请求，错误/过期与空分开，不自动关闭。全部清空、配置热切换等会改变真实业务的操作不在本任务补造：已有可用权威入口方可后续接线，经裁决；本任务不新增删除或写通道。 |

### 9.5 实施顺序及五组验收（真实源优先）

Muse 同步本冻结 SHA；先核实锁文件/现有启动参数、Config 默认端口、Web 不存在的事实及合法视觉资产；先完成 Rust 真实 snapshot/事件观测与 OpenAPI，验证后再实现 Next 生产数据链路与各区域、共享跃动、中央动画。部署用实际现有环境和端口、保留 NATS/任务 SQLite/Runtime 状态；只在 GPT PASS 后按当前正式入口启动 Web、必要时受控升级 Backend，不双实例、不重启1.0、不清账本；Web单独停止不影响通信。启动/回退及 24h 运行列0018的整体验收，不声称已验证。未证实完整 Shell 外部调用/Skill 内部记录及阶段数据仍为明确不可得，不为填表硬加功能。

| 组 | 真实可观察标准 |
|---|---|
| W01 REST/指标源 | 隔离 data_dir/端口、BRIDGE_RUNTIME 非1，真实 GET snapshot+OpenAPI/Bearer、空项目、真实 SQLite 18项口径或隔离不同状态/DoR 数据；项目切换、分页、推荐、当前任务与既有 list/get/metrics 对账；关闭/失败/0/null 各不同；CPU首采样 null、连续有效采样对照 Mac OS，CPU/RAM 页面可见，错误保留过期值。校验 token 不进客户端，拒绝任意 URL/非本机/跨源、无并发业务写。 |
| W02 真实通信观测 | 隔离 NATS、真实发布/消费或获准的同一实际会话唯一正文双向实测；发布确认、实际尝试、Delivered 后 ACK、Unknown/Failed/Parked 与重投补 ACK分别记录，与 Runtime/NATS 实际记录逐项对账；首次不重放、ring gap/epoch 重启不补播、近10展示、无历史正文持久化；正常操作未增加 Agent 读取/发送且无行为变化。不可安全模拟真实发送故障时用既有 Runtime 测试/隔离受控异常，标明不同证据。 |
| W03 Web真实页面 | tsc、Next production build、实际 loopback 浏览器（目标桌面1440×900、窄屏980/移动可滚动不溢出）；核对六区、项目切换、任务ID/数量/DoR/DoD、CPU/RAM、双向运行卡、告警与抽屉来源，不用 demo 当生产。一次实际任务/API变化仅相关数字/方块更新，场景和抽屉滚动/交互不丢；真实0与未知明显区分。 |
| W04 视觉/刷新/恢复 | 对照已批准 NUMBER-BOUNCE 原型，增/减/不变/首次/断线恢复/epoch/后台/降动态设置/高频合并，未变跃动0次，数值准确；真实 publish→attempt→Delivered 联动，Unknown 不显示成功；浏览器 Network 确认唯一5秒控制器、请求不重叠、无整页刷新/重复挂载，丢包后自动恢复且陈旧值标记；在隔离环境停止 API 或模拟网络阻断，不影响生产发送；可记录渲染次数及前后 15–30分钟运行内存变化，非24h结论。 |
| W05 交付与现场 | 五项自检、独立 PR 的最终精确 HEAD、Rust/TS/Web必要回归按 QUALITY；复用现有测试，新增最多5有效组（Rust/TS合计按有效用例计数，不人为拆分/隐藏，必要先治理）。GPT 对照实际 diff、真实来源及截图/网络证据终审，PASS 即合入 bridge2.0；Muse 同步、实际部署/确认单 Backend/单 NATS/Web、API/页面真实项目数量、双向联动与独立测试；24小时稳定、跨账号、完整自我研发和催办积压不重放归0018必过项。未实际运行的部分不假 PASS，未达到本任务 DoD 不标 Completed。 |

0016 DoD：真实 Backend 快照及 OpenAPI、真实 Web 大屏全区、真实任务/运行指标和事件联动、CPU/RAM 可见、统一 Number Bounce、唯一轮询与故障恢复全部有本任务证据；真实 Shell/Skill 等未接线数据明确不可得并列后续实测；不把未确认历史统计/今日送达硬造。上述接口 DTO、环形观测容量/采样/分页、防重放、只读 Web 代理及推荐规则是对原已确认设计的待定实现细节冻结，不改原业务架构。纯观测不可改变实际交付行为，若验证发现必须改变原方法语义，先提供证据给 GPT/Murphy 裁决。

## 10. 用户视觉修订裁决（2026-12-27，冻结）

用户对当前 2.0 大屏视觉不满意，明确要求中央协作沿用 1.0 SVG、全页面 UI 参考 1.0（字体、颜色、大小等），数字跃动保持现状。本节仅修订 §2.3、§3、§7、§9.4 中的视觉资产选择与视觉参数，以本节为准；不改变功能、数据及技术架构。

- **中央协作**：以 1.0 已验证的 Web 稳定 Tag `web-stable-20261224` 为视觉参照，实读 `workbench/components/digital-factory/` 及相关样式/资产，定位真实 GPT/Muse 角色 SVG 和电流视觉；直接选择性复用自有 SVG 资产及必要 CSS/动画片段，替换当前简化圆形笑脸示意。保持原角色形态、比例、细节、配色及线条光效；仅根据2.0 Channel/Heartbeat真实事件接线调整必要部分。不得整体迁移1.0组件、旧数据层、多Muse逻辑、状态机或修改1.0。具体资产路径由实际仓库读取确认，不臆造。
- **全页视觉**：从同一稳定1.0 Web实际页面/源码提取字体族、字号层次、字重、数字大小、文字/状态色、背景与面板色、边框/圆角、间距、卡片标题/按钮/表单/抽屉表现及布局密度；在现有2.0 CSS/组件中复用对应视觉值，减少大块空白及厚重边框，强化中央场景而非六张同质大卡片。尊重已确认的六区功能和任务方块颜色语义，布局尺寸/比例可按1.0参考适度调整，不删减指标、导航或现有交互，不继承1.0冗余文字。
- **保持现状**：现有 Number Bounce 组件、跃动曲线/节奏/方向/触发规则保留，不改动画行为；字体大小/颜色仅按视觉统一调整。真实事件驱动、电流方向及确认/Unknown/ACK差异保留，禁止模拟成功。现有 REST、Store、唯一轮询、业务逻辑、Backend/NATS/PM/Shell 均不变。
- **验收范围**：独立Web视觉修订PR，提供同尺寸1.0与2.0实机截图对照（中央SVG和字体、配色、字号、密度），核对实际SVG来源、现有指标/按钮/抽屉完整性、Number Bounce与真实通信联动未回退，并执行既有TypeScript检查及Web build。不得为视觉修订重复后端实机全量验收或重启Backend/NATS；待GPT审查通过后再按正式入口切换Web。单主线执行，若当前通信验收仍未闭环，先完成该验收，随后切换视觉任务。

## 11. 用户二次视觉修订：统一组件主题与中央 Channel/Heartbeat 显形（2026-12-28，冻结）

依据 Murphy 实机截图（13200/factory，26项、当前0107、snapshot已连接），用户指出中央 Channel 图缺失、浅色外围与深蓝中央割裂，并要求选成熟互联网 UI 库统一美化、借鉴1.0 UI设计 Skill。截图指向的底部区域实际在 `web/app/factory/page.tsx::Scene` 是 `heartbeat` 的透明 `scene-hit` 矩形（290,440,140,80），仅有瞬时 heartbeat electric path，没有常驻可见节点；中心平台目前仅显示 Rust PM，而 channel 点击区覆盖平台，无清晰 Message Channel 图标/名称。两项均核实为视觉缺口，不表示真实 NATS/Heartbeat 停止。其它截图标识的 Agent/巡检过期仍按真实数据呈现，不能通过样式掩盖。

### 11.1 选型与视觉方向

- 选用开源 **Radix Themes**（https://www.radix-ui.com/themes/docs/overview/getting-started；主题 https://www.radix-ui.com/themes/docs/theme/overview）。1.0 `workbench/package.json` 已使用 Radix Dropdown Menu，2.0 使用 Next 15.5.31 / React 19.1.10 / Zustand 5 / CSS，无 Tailwind；因此不引入 shadcn/Tailwind 全量迁移、AntD 主题混搭或动画引擎。Muse 在当前 Node/React/Next 版本实测单独引入 `@radix-ui/themes` 的 peer dependencies、生产 build，锁定实际兼容版本/lockfile，不从 CDN 加载；若版本或供应链有真实阻塞回报 GPT，不自行切库。
- 1.0 源码可核实 `workbench/app/globals.css`、`workbench/components/digital-factory/FactoryDashboard.tsx`、`docs/skills/bridge-development/SKILL.md`；公开树未定位专门 UI 设计 Skill，Muse 在1.0既有本地 Skill 安装和知识库只读查找实际名称/版本，优先遵循其设计 token、层次/密度及验收规范，未找到明确说明，不编造 Skill，不恢复/运行1.0。
- 整个数字工厂采用统一深海蓝/深石板的科技运维主题，延续用户此前批准的深空蓝、青蓝/翡翠电流风格与现有中央原 SVG。背景建议 #08131F，面板 #102234，边框 #274057，正文 #E6EDF5，辅助 #A3B5C7；Radix dark、blue 主色、slate 灰阶、medium radius，统一语义 token，以上起始色可在对比度测试后在同色系微调。标题20–24px、卡标题16–18px、正文13–14px、指标数字26–32px/等宽数字、边角8–12px、间距以4/8px节奏为基础。无过亮面板/过度阴影/多余装饰；中央仍是视觉中心。完成绿、进行蓝、推荐紫、待办灰/取消中性，Unknown/告警/失败有可识别颜色及文本，不因装饰改变语义。对齐紧凑布局减少大块空白，响应式沿原六区。
- 只选择必要组件：Theme、Card、Button、Select/Dropdown、Badge、Tooltip、ScrollArea/现有 Drawer 的视觉样式；保留原业务组件和抽屉行为，必要时逐一适配，不复制第三方整个 dashboard 模板、不重写现有状态层。一个统一 token 权威，不叠加第二套主题。字体沿1.0系统字体（中文使用系统 PingFang 等），不引入远程字体。主站、项目选择、设置/告警/详情抽屉均同一视觉语言，焦点/键盘/文字对比度保留。

### 11.2 方法级实施边界

| 现有入口 | 必须实现 |
|---|---|
| `Scene` / bl-map SVG | 保留1.0角色、基座、既有几何与真实 electric，不重画整张图。中心 Rust PM 平台上/内补明确可见的 Message Channel / NATS JetStream 视觉标识及状态，正常静置仍有形状、文字和可点击范围；按既有 channel sample 状态展示实时/过期/未知，不假造业务连接；若布局需要轻调整标签或图标位置，不改变真实事件指向。底部绘制独立常驻 Heartbeat 小节点（金色/中性）、真实可用/未知状态及合适的点击范围，与 Channel 区分；透明 hitbox 只能覆盖实际可见图元，不单独显示空矩形，鼠标/Tab/Enter/Space 可打开原详情。避免文字/角色重叠、SVG裁剪；保留时序、方向、颜色、真实事件动画有限播放，不额外模拟流量。 |
| `app/layout.tsx`、现有页面与共享CSS | 在既有根布局/工厂范围接入 Radix Theme 和基础样式，统一原 CSS token 与实际组件，不新增平行 FactoryController、轮询、页面或 API；先在同一真实 snapshot 下改视觉，不把数据空白或 stale 隐藏。既有六区域、指标、任务全貌、当前任务、项目选择、设置、抽屉和交互保留；卡片密度、对齐、留白和响应式适配。 |
| 共享 `Num` / Number Bounce / store | 完全保留数字跳跃触发、幅度、方向、时序、降动态和真实事件来源，CSS仅视觉值；不改zustand、polling、DTO、Backend/NATS/PM/Shell、不清任务或通信状态。 |

### 11.3 验收

独立视觉PR，真实隔离 Web 构建/预览，不与 A06 PR49 混合，不改现有已完成0108历史。先完成当前 A06 实测回报，再按单主线推进本视觉修订；A07保留待办。Muse通过现有正式任务入口新登记一项视觉任务（先核查唯一未用 ID，不重开旧完成项），关联真实 PR/分支与负责人。
1. 实际源代码核对：1.0 SVG/Style/本地 UI Skill 来源、Radix 兼容版本、锁文件及实际组件、无后端差异。
2. 同一真实数据、同尺寸至少1600×1000与1440×900对照截图，另980窄屏；统一深色主题、全卡片及详情可读、中央 Channel 和 Heartbeat 静态明显可见；无空透明 hover框、遮挡、滚动溢出。对比当前截图和1.0参考。
3. 页面实际连接 snapshot，项目选择、真实任务数/当前任务、全部指标与按钮/抽屉正常。明确 stale/unknown，不用 HTML 200 替代真实数据；Number Bounce 行为与事件联动复验，静置不假播。
4. 既有 tsc/build、键盘/焦点和真实浏览器检查；GPT视觉终审后申请 Web-only正式切换，保持 Backend/NATS/任务状态不变。没有实际截图或生产验证不能声称通过。


## 12. 用户第三次视觉修订：以 1.0 原版样式为准并恢复实时通信（2026-12-28，冻结）

Murphy 在 PR50 后明确要求 Web 采用 1.0 原有样式、风格、字体、颜色等，并补回“实时通信”。§11 的深色主题仅作为中间交付，不能替代 1.0 的视觉语言。保留 PR50 功能成果，不重新设计 2.0 产品或架构。

### 12.1 已核实来源与实现

- 1.0 的数字工厂真实样式来源是 `murphylan/bridge` 的 `workbench/lib/live-board-css.ts`（末尾 V4 overrides 为准），与 `workbench/components/digital-factory/FactoryDashboard.tsx::RecentCommunications`；非通用 `globals.css` 浅色主题。复用原版实际 token：背景 #0b1628、面板 #101e32、边框 #26394f、辅助文字 #93afce、正文 #e5f4ff、主强调 #62ebff、绿 #4ce6ba、琥珀 #ffc267；原系统字体栈 -apple-system/system-ui/Segoe UI/PingFang SC/Microsoft YaHei，数字 SF Pro Display/Arial + tabular-nums；参考原 clamped 字号、行高、圆角、边距、按钮和抽屉层次。以 1.0 实际源文件与参考截图为准，覆盖 Radix 默认黑灰色，不引入另一套 UI 库，不大段复制 1.0 业务代码。
- `web/app/factory/page.tsx`：现有六个业务区均保留，按 1.0 大屏比例（左右约1，中间约2）合理组织，中心图最大、侧边紧凑；建议左任务全貌/当前任务，中间中央协作/通信指标，右研发指标/运行与系统/实时通信。窄屏继续正常流式折列，字号可读，避免横向溢出和等高卡片造成大片空白。只调整 Web 排版、样式和已存在组件；保留 Radix 交互、抽屉、PR50 Channel/Heartbeat、真实电流和 Number Bounce 原行为。
- 将 1.0 `RecentCommunications` 的常驻滚动列表样式适配到 2.0，区块名“实时通信”，真实消息在主页面直接显示。复用 `Snapshot.recentCommunications` 已有 `id,target,kind,state,preview,atMs,reasonCode`；现有 store 和统一刷新，不新增 API、轮询、WebSocket、账本或独立状态源。当前字段仅为 preview，不假称完整正文；沿已有抽屉逻辑解析 GPT→Muse、Muse→GPT、PM→目标催办，显示时间、方向、摘要、送达/Unknown/Parked 等真实状态；含失败原因时展示已有 reasonCode。稳定 id 去重、时间倒序，最新有限记录（沿现有 snapshot 容量），列表内滚动，复用原“通信详情/近10条”抽屉。首次快照/重新连接不制造新消息动画；仅有真实新增记录才可作一次有限入场提示，保留 reduced-motion。明确未加载、无记录、过期，不把 Broker ACK 当送达。
- 不恢复/运行 1.0，不导入其任务或运行时数据，不做全量历史同步，不改 Backend/NATS/PM/Shell、Store DTO、巡检及任务状态。PR50 已合并，从最新 bridge2.0 独立 Web PR 实施，实际任务 ID 按正式入口登记并关联 PR。

### 12.2 验收

1. 在真实 snapshot 下同屏确认 1.0 原版样式（实际 CSS/截图来源）、中央图和所有指标，检查 1600×1000、1440×900、980 宽，抽屉及键盘可用；不要只换色或展示无数据页面。
2. 实时通信常驻可见，至少核对真实 GPT→Muse、Muse→GPT 两方向、状态与既有抽屉一致，更新时无需刷新页面；无新消息时不新增或假播，断连明确过期。Number Bounce/真实电流不回退。
3. tsc/build PASS，提交实际截图和证据链接供 GPT 视觉终审；Web-only 正式切换需现有授权/裁决，Backend/NATS 不动。A07 保留，单主线顺序执行。


## 13. Murphy 最终视觉交付基线：直接移植已确认原型（2026-12-28，冻结）

用户明确要求“严格按照这个样式进行交付”，并提供完整离线设计源包 `Bridge-2.0-UI(1).zip`。以包内 `index.html` 为完整视觉权威，不再依据 §11/§12 自由美化或猜测截图。原始 HTML（CSS、SVG 生成图元、图标、抽屉、样例交互）已逐字归档至 [docs/references/bridge-2.0-ui/index.html](../references/bridge-2.0-ui/index.html)，commit `88a3dca56382bddd1aa5f990b92b18dc1272ba15`，Git blob `0020c66307dd102dddb03a760282fad744a4a29d`；原文件 SHA-256 `a684cb4aceb77ae92d532175d1bdad3616ff92a790bc60212cf388d6a3b5f115`。包内 HANDOFF 要求保留现有架构、真实数据、全屏无滚动、抽屉详情；发布仓库仅保留设计 HTML，不复制其中交接文件的私有预览链接。§13 覆盖 §12 建议的右侧实时通信列表及 §11/§12 旧视觉/比例/中央图，既有功能及真实事件契约仍有效。此文档及原型不是生产部署授权。

### 13.1 唯一视觉规格

- 从原型 CSS 直接提取并 scoped 到现有 factory 根节点（而非使用旧 1.0 色值或 Radix 默认黑灰覆盖），背景 `#070f1d`、顶栏 `#0c1627`、卡片 `#0e1a2c`、正文 `#eef5ff`、辅文 `#92a8c3`、边线 `#21334b`、蓝 `#60b6ff`、青绿 `#40dfba`、紫 `#b39aff`、琥珀 `#ffc06a`。字阶、字重、字体栈、间距、13px卡片圆角、图标及抽屉按原 HTML；已有 Radix 仅维持交互，不改变此视觉。布局按原型：顶栏8vh，主区域92dvh，三列24:51:25，中列 hero 跨两行，底部实时通信跨三列，桌面三行比例1:1:1.19。左上任务全貌、左下当前任务、中央协作网络、右上通信指标、右下运行与系统。禁止把底部实时通信移回右侧、重新采用旧三等分六卡和任意重画。
- 原型 SVG 的 Bridge 标志、左 GPT 青绿机器人、中央蓝色 Bridge 立方体、右 Muse 紫色机器人、三层等距平台、辉光和线路必须直接适配原 `index.html` 图元/坐标/渐变/颜色；保留三个节点的真实可交互区和底部四指标条（心跳周期、待消费、未ACK、巡检），按原有详情能力展现 Rust PM/NATS Channel/Heartbeat，不额外塞回旧人形图、隐形点击框或独立节点占用布局。原型静态装饰线路可低亮保留；动态高亮、电流/方向及有限播放只绑定真实 snapshot events，不复制示例的持续亮光/伪包；保持既有 Number Bounce 的动作、触发、高频合并、降动效。已有真实业务功能如研发指标、任务信息、项目选择、设置、告警、清队列、PM配置、复制提示词等用原型入口的现有抽屉承载，不删除。
- 大屏满屏：1366×768、1440×900、1920×1080 同尺寸对照原型，主屏不出现横纵滚动条，不通过简单 overflow:hidden 掩盖截断；窄屏沿原型响应规则，任务超容量通过“全部任务”抽屉查看。底部实时通信显示当前视口可容纳的最新记录（原型4条），更多内容到右抽屉独立滚动。标题、数字、状态、消息列无重叠；长摘要单行省略，点击后抽屉纯文本显示现有完整可得字段及摘要；抽屉右侧滑出、遮罩、Esc、关闭、键盘焦点回归、全屏切换照原型。

### 13.2 数据映射和边界

1. 将 HTML CSS/SVG转为现有 Next/React 组件；保留 Zustand/store/现有 refresh/REST，禁止静态HTML替换线上工厂、直接拷贝原型 `innerHTML` 脚本、样例数组或数字入生产。每个卡片/图形/按钮均由真实 snapshot/已有 API 提供信息。当前任务 PR/负责人/进度/DoR/DoD 只使用实际已有字段，清晰显示未定义；进度不可从耗时或状态推断。任务完成比例、方块颜色/编号/推荐与真实记录对应，超容量抽屉保留分页。
2. 右侧通信主数字是本实例真实确认送达，分方向、催办、失败、Unknown、Parked 与 Broker ACK 严格分离；运行 CPU/内存条按真实采样。示例折线必须移除或替换为现有真实历史数据；没有可靠时序时同一区域用“不可得”占位，不补造历史、不新增接口。快照过期/不可得明确展示，不伪造正常巡检。
3. 底部实时通信严格复用 `Snapshot.recentCommunications`，原型四个筛选全部/GPT→Muse/Muse→GPT/异常、时间/方向/摘要/关联任务/送达状态列及箭头保留；异常用真实状态或原因，催办在全部并标明PM→目标；缺真实task关联显示“—”，不得拿当前任务冒充；只可展示已有preview，完整正文未提供则明确“仅摘要”。“全部记录”入口表示当前可访问记录范围，若只有最近10条则准确标注，不能新增日志查询架构、伪造历史/逐阶段送达。点击行展示真实明细（状态/原因/时间/方向/已有可核验关联），不可把通道ACK当会话送达。真实新增才更新，高频合并，重连/静置不假播。
4. 独立Web任务/PR；先核查当前任务是否已登记，沿用对应任务，不重复登记；在最新bridge2.0上实现，不动main。A07若仍在研，按单主线现行规则完成后再推进本任务；不得改Backend/NATS/PM/Shell、不启动1.0、不改DTO/新增服务。保持用户已确认的完整功能。

### 13.3 强制对照验收

- 解压后的原始HTML与候选真实页面在相同 viewport 同屏截图对比（1366×768、1440×900、1920×1080）；至少逐项核对整体构图、原图SVG、位置、色值、字阶、卡片尺寸、间距、底部通信、抽屉、无主屏滚动/遮挡/截断。用 CSS 实测 scrollWidth/Height 与 viewport，不只看 HTML200 或 build。另核查无证据字段和数据过期场景。
- 检查真实双向通信/异常筛选、实际任务方块与抽屉、项目切换、告警、设置原功能、Esc/焦点、全屏切换、数字跃动与真实事件联动。静态样例仅供参考，不用作生产测试结果。
- `tsc` 与 `build`、实际截图/对照、关键交互证据以同一 PR HEAD 交 GPT 终审，视觉效果不得再自行降级。经用户授权才正式 Web-only 切换，保持 Backend/NATS 等进程和队列不动。


## 14. 最终中央图局部修订（Murphy，2026-12-28）

用户最后裁决：中央图以当前已部署 Web 的 1.0 延续版 SVG 为视觉基础，不使用 §13 原型机器人/立方体。去掉 Murphy 节点及其线路；GPT 左、Muse 右、Rust PM/Message Channel 居中、Heartbeat 下，沿用当前平台、人物图标、网格、环、通道标签、Heartbeat卡片的图元及颜色；适配至原型中间宽面板，四指标条保持原型布局。GPT→PM 发布、PM→目标投递、目标→PM 送达/ACK、催办/失败颜色区分；实际 Heartbeat→PM 心跳及真实 Agent 巡检事件分别点亮对应线路，有限播放、不在静置时假造消息；断连停止事件动效，状态按真实快照。节点/线路/Heartbeat 打开现有详情，移除 Murphy 不代表改变用户产品负责人权责。其余 §13 原型的字体、配色、页面布局、底部满宽实时通信及抽屉等仍严格保留。用户明确授权 GPT 直接实施 Web 独立 PR，Muse 执行独立测试和部署验收；不包含生产切换授权。


## 15. 中央图最终源码交付（Murphy）

以用户直接提供的 `Bridge-2.0-UI-Network(1).zip` 为最终中央图视觉及电流源码，替代 §14 手工适配版本；其余 §13/§14 不变。原始 `index.html`、`bridge-flow.mjs`、`bridge-flow.d.mts` 留存于 `docs/references/bridge-2.0-ui-network/`（HTML SHA-256 `dfe462e9e341643fe9180e6a3d1157c978ce8d7e11f1d9d7af55c6461972d94d`）。不公开交接文件中的私有预览链接。

原样移植 SVG 700×350、GPT 左/Muse 右/Rust PM 与 Message Channel 居中/Heartbeat 下，保留几何、图元、色彩、辉光与点击详情。原始模块 `connectBridgeFlow` 连接现有 Zustand pulses 订阅；实际发布/投递/确认/催办/异常及巡检事件按源角色/目标、状态和方向有限播放，Heartbeat 依最终源码中央至下方线路；加入真实巡检类型与 stale 初始状态适配、明确无填充，去除原型回放按钮和旧电流层。无事件不播、过期和 epoch 重置停止播放，支持 reduced motion。保留 Number Bounce 与主屏真实数据/全宽实时通信。沿用 §13.3 实机验收，不授权生产切换。


## 16. 标准化组件输入与真实通信电流/指标同步（2026-12-28，Murphy 确认，GPT 冻结契约）

### 16.1 职责与范围

沿用 §14–15 的中央 SVG、现有 REST snapshot、Telemetry、Zustand、独立组件与 Number Bounce，不重新设计架构。用户要求电流、待消费及未 ACK 指标真实对应，且前端组件通过规范化输入独立展示。后端提供事实，接口传递事实，组件仅负责表现。Heartbeat 只表示真实心跳/巡检触发；消息经 Rust PM/Message Channel（NATS JetStream），不将 Heartbeat 当作消息队列。保留现有 5 秒统一快照，不增加服务、轮询、业务账本、计时器、WebSocket 或第二消费者；不为了视觉锁住/延迟正常通信，不改变 ACK、FIFO、Unknown、催办或清队列语义。PR59 字重上限400和任务卡修复先独立完成，不混入本专项。本节不是生产切换授权。

已静态复核实际现有方法：Channel::publish_inner 在非重复 PubAck 后记录 published（target:stream_sequence）；Runtime::deliver_one 通过 fetch_next_held 取得消息及 metadata，目前未记录独立消费事件；Runtime::ack 使用 double_ack 成功后记录 ack。Telemetry::channel 读取 consumer_info 的 num_pending/num_ack_pending，当前采样在巡检 read 后、capture 前，非消息各阶段原子采样。Telemetry::record 的 seq/epoch 与128容量环、store.apply 的 kind+target 合并及 bridge-flow.mjs 的方向映射目前不能证明逐条真实队列变化与动画同步。不能把5秒内已经结束的消息凭视觉推测成当前积压。该结论为代码审查，实机可行性仍需下述验证。

### 16.2 标准化输入契约与最小方法

- 保留现有 Event 的 seq（与 epoch 共同唯一）、kind、source、target、correlationId、atMs、reasonCode。通信 source/target 明确实际逻辑节点及方向，以已有 target:stream_sequence 关联真实消息全程，催办使用现有 nudge ID。复用已有 published/attempt/delivered/ack/failed/unknown/parked、巡检类型与心跳序列；必要时补一个明确的 broker fetched 事件，记录实际成功取到消息后的元数据，区分首次取得、重投/未知（不把重复拉取记成新待消费减量）。禁止因显示要求新增消息标识体系或重复发送。技术字段命名遵从现有 Rust/TS/OpenAPI 契约；统一 snapshot 增量字段如需补充仅兼容扩展，不新建平行接口。组件不读取 NATS、不自行请求或解释业务状态。
- 后端事件来源：published=非重复 broker PubAck；fetched=真实 fetch 成功；attempt=实际发送调用开始；delivered=现有真实送达验证/持久化；ack=double_ack 成功。失败、Unknown、Parked、补ACK、显式清空、催办按实际事件分类，不能归为正常已送达。Heartbeat 只以真实触发/序列更新点亮 Heartbeat→PM，无人为按秒假播；心跳和巡检事件不增减队列。
- 消息电流：Agent→Channel 表示已确认发布；Channel→目标方向表示实际消费/转发，区分 fetched 与 attempt，真实 delivered 才显示成功；ack 指向 Channel 的确认效果仅表示 broker 消费确认。重投/重复 PubAck、隔离补 ACK、清空与催办不冒充普通消息发布/送达；未发生实际 Agent 写入不得画成功流量。
- 队列状态以真实 NATS consumer_info 为权威，同目标 pending=num_pending、ackPending=num_ack_pending。典型单条、无并发且可证明的首次发布 pending+1，首次 fetch pending−1、ackPending+1，double_ack 确认后 ackPending−1；Agent 实际收到与 ACK 分开。上述是可验证的转换预期，不是前端执行的加减规则。双目标各自计数，仅两边有效时相加。事件后的真实状态可通过既有采样/Telemetry 最小增强提供（标记采样时间及适用目标）；禁止把异步 consumer_info 返回值无条件标成某事件前后原子状态。仅当后端能以真实 broker 元数据、连续完整事件及可证明顺序/状态边界给出逐事件队列状态时，才作为同一观测帧的可选队列状态输入并同步展示；否则不提供中间数值，只呈现最近权威快照、真实事件及明确采样边界。并发、重投、清空、外部变化及断线可使简单±1不可证明；不得为获得精确动画而串行化业务、假造队列或用最终总数吻合冒充中间态证明。
- 前端 store.apply：统一接收快照、有序 event cursor/epoch，保留每个新真实事件的身份，不按 kind+target 丢掉不同消息。传给既有 connectBridgeFlow 的规范化输入是事件/状态帧而非 NATS 客户端；帧中精确状态只在后端有证据时提供，Number Bounce 同步使用同一权威数值，动画组件不加减数字。高频可合并视觉轨迹或标记批量数量，但不得合并成不存在的新消息，最终实际数值不滞留；没有可证明中间值时不回放虚构数字或制造逐条同步的假象。断线、epoch变化、cursor gap、后台恢复、首次加载只同步状态不追播，reduced-motion 保留。保留统一数据接收层和已有组件接口，不为每张卡新增请求。

### 16.3 实际可行性验证与验收出口

先独立隔离验证现有 NATS broker 原生实际序列与计数：清晰基线 (0,0)，非重复发布一条 (1,0)，首次 fetch (0,1)，确认送达但未 ACK (0,1)，double_ack (0,0)，记录真实操作、stream/consumer 序列、采样时刻及关联事件。再检查双方向并发、重复 PubAck/重投、快速发布消费同周期、清空与隔离 ACK、无消息心跳、断线/状态跨 epoch；不得影响生产或使用演示数据冒充实机。首先证明是否能以现有接口取得可信逐事件状态；如不能证明，提交准确限制，GPT/Murphy 裁决可接受的同步展示边界，禁止承诺严格逐条±1或擅增机制。验证通过才实施上述最小范围，独立 PR。验收：真实双向事件方向/阶段与计数对账，已证逐事件帧同源联动，无法证实的中间状态不造；无新事件零假播、高频不漏实际事件语义、断线不回放；tsc/build、相关 Rust 与现有测试、三分辨率实机截图/录屏及事件对账证据。GPT 审查后合并与生产切换按现有授权，不修改 main/1.0。

## 17. 动态任务全貌、完整任务抽屉及指标事实详情（2026-12-28，Murphy 确认）

### 17.1 动态任务与 PR
数字工厂不是固定任务清单。用户聊天提出的已授权新独立目标按 TASK-MANAGEMENT §3.1 登记，统一 5 秒有效 snapshot/list/metrics 反映真实总数、新增方块与状态，不用固定26/28个方块或预造任务；在固定容器内继续自适应，超容量通过已有分页抽屉访问。小方块可无常驻文字，悬停/键盘及点击展示真实 taskId、标题、状态及已有 PR，任务 ID 与 PR 不混淆。当前任务卡读取同一个真实 currentTask 详情，显示实际 assignee、当前 PR、DoR/DoD 通过数/总数和已有耗时；已定义但无通过显示0/总数，未登记/未取得分别明示。PR仅在有真实 prNumber 及项目仓库时提供安全链接。新任务登记、实际接管、检查结果、完成以 API/SQLite 为准，不以动画、通信或 PR 合并自动推断。

**0113 事实投影补齐（GPT 终审，2026-12-28）**：现有 `api::factory_snapshot` 在指定 `taskId` 时将所选任务详情填入旧 `currentTask`（§9.3 兼容语义），不能让查看历史任务改变 `当前任务` 卡。复用原 `Factory::list(status=InProgress,limit=1,offset=0)` + `get` 查询，保持原优先级排序；同一个 snapshot 兼容新增 `activeTask: TaskDetail|null`，不依赖 `taskId` 或列表分页，永远只表示真实当前进行中任务。未指定 taskId 时复用 activeTask 作为旧 currentTask；指定 taskId 时旧 currentTask 仍为所选详情，ID 相同时复用查询结果。前端 Current 仅消费 activeTask，旧后端不提供该字段时仅在未指定 taskId 的有效快照中使用确认 InProgress 的旧 currentTask，否则明确不可得，绝不拿点击任务/分页首项冒充。任务详情仍使用 currentTask 匹配请求 ID。保持同一轮询、同一 API、既有查询/权限/错误边界和排序，不新增调度/服务/独立请求。OpenAPI/TS 契约同步兼容扩展。验收：当前进行中 A，点击已完成 B（含不同 PR/DoR/DoD）及翻页，卡仍显示 A、抽屉显示 B；实际切换至 C 后按有效快照更新，零进行中显示无当前任务。通信若没有可验证关联字段，标记“关联不可得”，区别于明确未关联；不按文本/当前任务猜测，不在本 PR 引入通信关联写入机制。

### 17.2 任务详情抽屉
点击任意任务按真实 taskId/项目读取同一 TaskDetail；完整显示任务描述（需求、目标、范围、设计引用）、负责人、状态、优先级、里程碑、实际分支/PR、创建/更新时间及可证明耗时、阻塞/处置说明、DoR/DoD 分组、结果及证据链接。安全 Markdown 支持段落、标题、列表、引用与代码块，不插入任意 HTML/脚本；抽屉独立滚动。无定义或缺详情不造数据，Agent 按已有正式设计补录缺失 description/checks，保持历史状态，禁止补造 PASS。全站字重上限400，当前任务标题1.05em；保留既有布局、字号层级和 Number Bounce。

### 17.3 实时通信关联
通信列表/详情的关联任务仅在有明确可验证的实际 taskId/PR 关联时显示，优先显示 PR 标识并可查看对应任务；无 PR 显示已知 taskId，无真实关联显示 —。不以当前任务、消息文本偶然命中、时间相近推断关联；普通对话、催办不强制绑定任务，不改变合法帧协议及通信投递契约。现有 Recent/事件字段缺可靠关联时先核查可用证据，需补充的可选观测数据契约由 GPT 方法级冻结后最小实现，不引入任务依赖或平行账本。

### 17.4 指标详情抽屉：待消费、未 ACK 等
任何可点击运行指标都应解释其真实技术含义、单位、来源、分方向状态、采样时间、当前已知事实与限制，不能只重复一个数字。待消费=JetStream consumer.num_pending（尚未被取出的消息）；未 ACK=consumer.num_ack_pending（已交付给消费者、尚未得到 broker 消费确认的消息）。例如未 ACK=1 不等于已经发送失败，也不等于目标 Agent 已确认收到；可能等待空闲/转发、正在确认、重投/未知对账或等待 ACK。按 GPT/Muse 两个目标分别展示真实 pending/ackPending；结合 §16 已有 Runtime/Telemetry/broker 信息仅在可靠关联时列出消息 ID、方向、可用摘要、实际状态/原因、时间及已知任务/PR，明确区分 broker 消费确认、Agent 送达与隔离。若只有聚合计数而无法唯一定位具体消息，明确“有 N 条未 ACK，具体记录不可得”，不拿最近通信或任意消息冒充未确认项。点击详情只读：不为查看而 fetch/ACK/重发，不改变队列。沿用既有 snapshot/详情组件及 §16 标准数据契约；如果确需补只读观测字段，先确认现有可取得的权威来源，最小兼容扩展，不新建业务模块或平行状态。

验收：真实新增/修改任务后在有效快照显示正确数量及卡片，任意任务详情与 API/SQLite 对账，长描述、PR链接、未知项、≤400字重及三分辨率可读；选择真实有待消费/未 ACK 的受控隔离实例，核对分方向计数、状态/原因及准确可取得的关联内容，不能定位时明确限制，打开抽屉无业务副作用。0109/0110 登记及 total=28 为本轮 Agent 报告的实际示例，页面和完整元数据仍按实机证据验收，不固定数量或提前宣称 I02/I03/0018 PASS。

### 17.5 设置抽屉 Tab 分组（Murphy 确认）
复用现有设置抽屉及 Radix Themes Tabs，按现有内容分为「项目」「Agent 初始化」「PM 管理」「消息通道」四个 Tab：项目显示真实已选项目与仓库定位；Agent 初始化保留 GPT/Muse 两份正式提示词、自检提示及复制操作；PM 管理保留现有巡检/跟催配置及实际状态、保存/生效反馈；消息通道保留现有全局待处理消息清空及确认、真实结果。只调整信息布局，不新增设置、API、自动初始化、自动清空或运行时行为。Tab切换不触发保存、发送、清空、重复请求或丢失真实操作结果；操作中的状态应保留，关闭/重开仍按现有真实数据与确认边界。默认项目页，保留键盘导航与焦点、抽屉内独立滚动、全站字重≤400。当前真实项目切换时提示词和项目数据一致，避免显示上一项目内容。验收已有所有设置功能、Tab键盘/鼠标切换及三分辨率无重叠；不影响后台通信。

## 18. 中央协作网络回归首版视觉（2026-12-28，Murphy 最新裁决）

用户明确取消 §16 的逐消息电流与队列数字精确同步专项，将研发资源集中于真实产品交付与通信稳定性。以用户本次截图所示首版中央图为视觉权威（既有归档 [首版原型](../references/bridge-2.0-ui/index.html)：左 GPT 青绿机器人、中央蓝色 Bridge 立方体/消息通道、右 Muse 紫色机器人、分层平台、发光线路、底部心跳周期/待消费/未 ACK/巡检四指标）。本节替代 §14–16 的中央图视觉及逐事件联动实施要求，不撤销全站其他已交付功能和 §17 的动态任务、真实数据、PR、完整详情、指标解释及设置 Tab 设计。字重上限400仍有效。

复用原型已归档静态图元与现有 Web 组件，最多沿用现有轻量表现；装饰光效不代表真实消息，不显示虚构方向、数量、送达成功或逐事件计数。若已有真实事件动画能够直接复用且无需新观测机制可保留，但不作为验收门禁，不为视觉再改 Runtime/NATS/Telemetry、采样频率或生产通信。底部指标、真实通信记录及可点击详情始终由真实既有快照提供，明确未知/过期，不复制原型样例数值。标准接口/独立组件原则仍适用。只调整中间协作网络区，不回退整站或撤销其他 PR。已暂停的 PR61 不再合并；0109 用现有任务 API 按本次用户裁决更新范围与 DoD（或取消原专项并复用已有归属任务完成视觉恢复），保留真实历史，不虚构完成、不重复登记。Issue33/D07 通信稳定性仍第一优先；之后以最小 Web 改动恢复首版视觉，实际 tsc/build、截图及真实指标对账即可，不重复验证取消的逐事件动画目标。未经终审不部署，不改 main/1.0。

## 19. BRIDGE-2-0116 · 首页 GPT 读取失败与详情（2026-12-29 方法级冻结）

0115 暂停，调度 0116。承接 [ea887d2 的 §19](https://github.com/murphylan/bridge-2.0/blob/ea887d2d6d82f4dccd54da5daf02462dbcaf799f/docs/features/DIGITAL-FACTORY.md) 与 [PR81](https://github.com/murphylan/bridge-2.0/pull/81) 已实现的连续计数，基线 [6d43dd4](https://github.com/murphylan/bridge-2.0/commit/6d43dd46b8dfd8d3071791f0ddf761edf35f7689)。本节统一两种口径。沿用 §17.4 抽屉及 §18 首页布局。仅改 Web，禁止为此调整 PM、AX、Telemetry、投递、催办、API 或采样频率。保留现有转发失败指标。当前任务投影及通信关联独立处理，不作为打开指标详情的前提。

### 19.1 计数与样本

后端 Runtime 在真实巡检结果上调用 Telemetry::record。factory_snapshot 将同一份 Counts 同时投影到 communication 和 patrol。下表中 g 指同一快照的 `communication.value.counts.gpt`，单位为次，范围为当前 Backend epoch。计数按读取目标 GPT 取值，不按项目、消息方向、当前任务筛选。

| 首页字段 | 取值 | 展示含义 |
|---|---|---|
| GPT 连续读取失败 | g.consecutiveReadFail | 当前连续失败次数。有效成功归零，最近失败原因与时间可保留作历史事实 |
| 本次累计 | g.patrolFail | 本次运行中所有 GPT 真实巡检失败的次数，恢复后不减，不跨 epoch 累加 |
| 转发失败（原通信指标区） | 既有 failed 指标 | 双向明确失败的发送尝试数，与读取失败分开。Unknown、Parked、未 ACK、待消费均不能相加替代 |

| 后端事件 | lastReadState | 连续值 | 累计值 |
|---|---|---|---|
| patrol_fail，含后端分类为失败的空历史 | failure | 已知值加 1，首次失败为 1 | 加 1 |
| patrol_ok | ok | 归 0 | 保持 |
| patrol_busy | busy | 保持，标明忙碌 | 保持 |
| patrol_unknown | unknown | 保持，标明未知 | 保持 |

后端负责分类，前端不按 exit code、agentValid、时间差、日志或事件数量推算。两指标独立判空，未产生过有效连续值显示“—”，确有数字 0 才显示 0。样本 off、unavailable、目标缺失或字段非法显示“—”及原因。全局或计数样本 stale 只显示最后采样与“过期”，不报当前正常。切换 epoch 清除旧数据显示和旧事件，等待同一新快照。页面刷新、切项目、开关抽屉不清零。

巡检健康由 patrol / agents 单独表达。一次失败可使 agentValid=false，任一 Agent 异常也可能使整个 patrol 样本 stale。不能因此吞掉 fresh 通信样本中的计数或把 GPT 标成读取失败。反之，计数采样新鲜也不能证明 GPT 健康。若两处均有计数但同快照不一致，按 communication 展示，记录差异，禁止拼接不同轮次。

### 19.2 Web 方法与交互

1. `web/lib/store.ts` 复用 Counts、Sample、Snapshot、Event、已有统一刷新与 epoch 处理。不得另设累计器、轮询、localStorage、并行请求或模拟生产值。
2. `web/app/factory/page.tsx` 的 metricDefs 保留 gptConsecFail ID，读取上述连续字段；补 gptReadFailTotal 读取上述 GPT 专属累计字段。两者 source 均为 communication。沿用 metricValue / useMetric，校验非负安全整数，不能用双向聚合 patrolFail 或缺失兜底 0。保持其他指标原有含义。
3. Runtime 在「运行与系统」既有失败行内显示“GPT 连续读取失败 2 · 本次累计 17”（数值为示例）。连续值为主，累计为次，紧凑排列；连续大于 0 时提示，恢复后累计非零不延续当前故障色。Busy、Unknown、过期用文字区分，窄卡可用短标签，保留完整可访问名称。复用 Num / Number Bounce，仅同 epoch 新鲜真实数值变化时触发。鼠标及键盘均可打开对应指标，复用 OpenDetail 与 metric 选择，不挤掉巡检模式、CPU、内存、会话及通道巡检。
4. eventMatches 在通用 source 分支**之前**处理两个指标 ID，严格匹配 `e.source === 'patrol' && e.target === 'gpt' && e.kind === 'patrol_fail'`。指标取值来自 communication，事件仍来自 patrol。保留旧入口；从巡检详情进入时结果一致。
5. MetricDetail 在同一右侧抽屉中突出选中口径，同时列出两值、单位、恢复规则、epoch / 运行开始时间、计数样本来源与 sampledAtMs、GPT 的 lastReadState / lastReadReason、agentValid、lastObservedMs、lastReadFailAtMs 与 lastReadFailReason。区分“当前读取”“最近一次失败”和“样本时间”，不可将采样时间充作失败时间。恢复后明确展示最近失败是历史记录。缺失原因或时间显示“不可得”。仅展示已有脱敏原因和可信时间，无会话原文、令牌或草稿。
6. 事件区按最新优先列出可取得的时间、序号与 reasonCode。仅展示当前 epoch 已取得的近期事件；无记录、cursorGap 或窗口截断明确提示“近期记录不可得 / 不完整”，累计数可大于列表条数。不得用 Muse、发送失败、Busy 或最近一条通信填充。保持抽屉打开时随同一 store 更新；不触发 fetch 消费、ACK、发送、清理或任务修改。

### 19.3 验收

- 在可控样本中，以已知 0/0 起步，按“连续/累计”核对：两次失败 2/2 → Busy 2/2 → Unknown 2/2 → 成功 0/2 → 再次失败 1/3。单独改变 Muse 失败或转发失败均不改变 GPT 读取数。覆盖首次未知、真实 0、缺失、off、unavailable、全局过期、计数 fresh 但 patrol stale、恢复、刷新和新 epoch。补一组首页、已打开抽屉与同次真实快照的三方对账，注明时间和版本。不得破坏生产巡检制造故障。
- 1366×768、1440×900、1920×1080，浏览器 100% 缩放，各留首页及详情截图。核对页面 scrollWidth / scrollHeight 不超视口，不能靠隐藏溢出掩盖截断；无重叠、数字或状态裁切，字重 ≤400，长原因可换行。九区、中央图、底部实时通信及既有指标可见。抽屉内部独立滚动，验证 Tab、Enter/Space、Esc、关闭和焦点回归。检查多位数、长原因、过期提示和空列表。
- 在 web 运行 `npm test`、`npx tsc --noEmit`、`npm run build`，记录版本与结果。优先扩展已有用例，验证数据口径、事件隔离与无副作用；无需为本任务重跑 0115 的发送测试。

### 19.4 DoR / DoD 回填

沿用任务 BRIDGE-2-0116 与原检查 ID，保留 PR81 历史。通过现有任务 API 读取最新 revision，按 [TASK-MANAGEMENT](TASK-MANAGEMENT.md) 使用 PATCH /api/v1/tasks/{id} 和 PATCH /api/v1/tasks/{id}/checks 的 upsert 更新；使用返回的新 revision，409 重读后比对，提交后 GET 核验。不直接写库，不重复建任务。任务描述同步本节、实际分支及关联 PR，新增实现 PR 确立后更新 prNumber 并在证据保留原关联。暂停 0115 不等于完成或取消，保留原证据。

| ID | Pass 条件及应填证据 |
|---|---|
| dor-1 | 引用本节冻结提交与 §19，明确连续及本次累计的不同恢复口径 |
| dor-2 | 引用 Telemetry::record、factory_snapshot 与同一份实测快照，列出 epoch、两个 GPT 字段、状态和采样时间 |
| dor-3 | 记录 2026-12-29 Murphy 明确暂停 0115、转 0116 的调度指令及任务状态回读，不要求 0115 Completed |
| dod-1 | 首页两个读数与快照一致，附 §19.3 状态序列、恢复归零、累计保持、Muse 隔离及刷新验证结果 |
| dod-2 | 附三种分辨率首页 / 抽屉截图、尺寸实测、事件筛选、缺失与过期、键盘和无副作用验证 |
| dod-3 | 记录实际实现 HEAD、三条 Web 命令、退出码和测试结果 |
| dod-4 | GPT 对实际实现 HEAD 及验收材料终审 Pass 的链接或可追溯记录，不能用设计冻结代替 |

无证据维持 Pending，实测不符填 Fail 及原因，复验通过再填 Pass。检查项文案若调整，按 API 规则重新核实结果。设计冻结不自动结项、不代表部署授权。

## 20. BRIDGE-2-0122 全站抽屉与协作 Switch（GPT 冻结，2027-01-01）

统一抽屉：右侧、自适应宽 480–640px、背景 #0E1A2C、字重 ≤400、内边距 24px、标题及 Tab 固定、内容独立纵向滚动、数据刷新不重置 Tab/展开/滚动位置。复用现有抽屉组件，不新增平行组件。

各抽屉：Settings 保留四 Tab，提示词按需展开及复制，明确项目定位；任务详情含基础信息、完整描述、DoR、DoD、执行进度、耗时、关联 PR；实时通信含正文摘要、方向、处理节点、时间、送达及 ACK 证据；指标详情含定义、当前数值、最近失败原因、历史记录；告警含等级、来源、发生时间、当前状态及真实诊断。内容只来源于真实数据，不推测关联、不模拟状态；快照未提供字段如实标注不可得。

协作 Switch：48×26px；运行中绿底、白滑块靠右、左侧对勾；已停止灰底、白滑块靠左、右侧叉号；保留状态文字；请求期间禁重复；以服务端实际生效状态为准，失败重读真实状态；复用 0121 启停接口，不新增后端接口，不改变 PM 巡检/催办/转发。

约束：保留大屏布局、配色、Number Bounce 与刷新机制，首页全屏无滚动条；能删减不新增、能简化不重构。验收：1366×768、1440×900、1920×1080 覆盖五类抽屉、实时刷新、Switch 正常切换及异常恢复。未经 GPT 终审不合并、不部署。
