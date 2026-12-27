# Bridge 2.0 原子任务设计
状态：用户已确认的最终设计，替代早期 TASKS.json、ready 状态、独立 Task/Knowledge Skill 方案。参见 [最终裁决](../DESIGN-BASELINE.md)。尚未编码。

## 1 职责
有目标，无固定流程；有约定，无程序门禁；有验收，无复杂结项；有协作，无强制调度。
任务是独立研发目标与交付约定。Agent 自主决定研发活动及顺序；Bridge 记录、查询、统计、展示，不判断业务语义。通信、PM、Heartbeat 与任务完全解耦，无任务也正常运行。

## 2 状态与数据
| 状态 | 含义 |
|---|---|
| Pending | 尚未开始 |
| InProgress | 正在推进 |
| Completed | 实际交付完成 |
| Cancelled | 已取消，不计交付 |

不设 ready、stage、阶段历史、依赖门禁或强制状态转换。DoR 描述准备约定，DoD 描述交付验收约定，均由 Agent 理解及验证。优先级、推荐及阻塞是信息，不是门禁。
SQLite 为任务状态唯一权威来源；不再使用 TASKS.json 或双向同步。tasks 包含 id、project_id、title、description、priority、status、assignee（可选）、branch、pr_number、blocker、created_at、updated_at、completed_at 等必要字段；task_checks 保存 DoR/DoD 项及实际检查结果、证据引用。milestone_id、resolution_note 为里程碑关联及处置说明的候选字段，具体 schema 随实现核实。无 task_stage_history 或任务关系表。
项目配置提供名称、注册目录、仓库；知识使用 AGENTS.md、docs、Git，与任务数据分离。

## 3 动态调整
用户可新增、修改、合并、拆分、取消、延期或调整负责人。无需重建任务、退回阶段、重新派发、重新绑定会话或级联更新。
合并可取消被合并任务并记录目标；拆分创建独立目标；延期调整里程碑。真实技术依赖由 Agent 判断，不由任务状态控制。历史已完成记录保留，后续缺陷或新需求另建任务；当前产品必要时重新验证。变更 DoD 不复用失效 PASS，重大范围或质量变更仍需用户授权。
里程碑以实际能力验收，不以原始任务数量或取消数量计交付。

### 3.1 聊天驱动的动态登记（2026-12-28，确认）
用户在聊天窗口明确要求新增/调整一个研发目标，即按实际授权落实任务，不要求用户另行打开 Web 或复述需求。普通讨论、催办、同一任务返修、一个目标的多个检查或重复回执不是新任务。Agent 先 GET 既有项目及任务，查重并确认是否属于已有任务；新独立目标通过既有 POST /api/v1/tasks 一次提交正式项目和任务 ID、完整 description（需求、目标、范围、正式设计引用）、真实 priority/milestone/assignee（如已知）、随任务创建的 DoR/DoD checks（无证据 Pending），读回 201、GET 详情、列表 total 和 revision；既有目标只 PATCH 原 ID/检查项。通过获准的真实 Agent→本机 API 通道执行，GPT 若无直连能力可交唯一 Muse 执行并回传真实结果，不把发送指令当写入成功。响应未知先 GET 对账，严禁重建、手编总数、伪造历史 PASS。

### 3.2 研发期间的真实维护与展示
Agent 在实际责任交接、分支/PR 创建、阻塞、验收时，按 revision CAS 维护 assignee/branch/prNumber/status/blocker 与独立 checks；完整 description 不因换会话或返修遗失。PR 编号是关联交付物，不是任务 ID；一个目标可能经历多 PR，现有 prNumber 表示真实当前/对应 PR，其他交付证据通过现有描述/检查引用，不增加关系表或硬绑任务。数字工厂读取真实 task list/metrics/detail：新任务随有效快照出现，当前任务与详情显示上述字段，任务方块可悬停查看 ID、标题与已有 PR。通信关联只在存在明确可核实任务/PR关系时可作展示，不反向约束消息、巡检或任务执行。具体展示见 DIGITAL-FACTORY §17。

## 4 方法级设计
Rust task 模块使用 SQLx/SQLite 直接 SQL，不建通用 ORM 或调度器。
- create：校验数据格式、项目及唯一标识，保存独立任务。
- get/list：读取权威数据，按项目、里程碑及状态筛选，分页。
- update：更新指定任务，保留未修改字段，记录真实更新时间；不级联。
- update_check：更新指定 DoR/DoD 项及真实结果；不自动判定业务验收或完成。
- metrics：按实际状态统计；取消不计完成，检查项数量不等于完成百分比。
写入须有授权，事务保证数据一致性；并发更新不得静默覆盖。具体冲突策略随实现验证。
API：POST /api/v1/tasks，PATCH /api/v1/tasks/{id}，PATCH /api/v1/tasks/{id}/checks，GET /api/v1/tasks/{id}；工厂快照提供摘要，详情按需读取。无阶段 API。

## 5 交付与展示
Agent 依据实际 DoD、代码、测试、PR 或交付物验收，Bridge 不签发回执。保留必要证据引用，不额外制造结项包。核心覆盖率及测试要求见质量规范和任务 DoD。
数字工厂展示四状态、优先级、当前任务 DoR/DoD 真实项目及统计、耗时、实际测试/覆盖率/提交/PR 等可靠数据；取消五阶段 UI。5秒统一快照，失败标记旧数据，未知不显示为零。
统一 Bridge Skill 指导任务及知识操作，GitHub 用于正式文档、代码及附件；不建自动备援或任务调度。

## 6 验收
T01 创建查询及持久化；T02 动态调整不级联、不影响通信；T03 DoR/DoD 实际结果与 API/Web 对账；T04 并发、异常、恢复及数据完整性；T05 真实 Agent 协作交付、需求中途调整及里程碑实际验收。均为待执行验收，不代表已通过。
旧 task.svg 与本设计冲突，暂不引用，待统一 SVG 修订。


## 7 BRIDGE-2-0011 / 0214 方法级实施规格（2026-12-26，GPT 冻结）

### 7.1 基线、实际缺口与实施边界

冻结依据：94ab4705ad8e8c23177d6973b40229f842066f33（0005 完整 Skill 合并），本文件 §1–6、DESIGN-BASELINE.md §7、ARCHITECTURE.md §5.4–5.5、AGENTS.md、QUALITY.md。实际读取 backend/src/factory.rs（Project/Task 两个 HashMap、TaskStatus 四态、add_project/add_task/set_status/tasks/project/project_count）、backend/tests/factory_acceptance.rs（4 个既有场景）、backend/src/config.rs（绝对 data_dir；默认 ~/.bridge-2.0、API 18765）、backend/src/executor.rs（agent_run 通过 Factory::project 绑定 root）、backend/src/main.rs（只打印 api_port，没有真实 HTTP listener）、backend/Cargo.toml（无 SQLx/Axum）。因此不能认为已有原子任务持久化或对外 API；本任务为它们补齐正式实现。

2026-12-26 GPT 在本轮工作环境用 SQLite 3.55.0 临时磁盘库做最小验证：WAL、两个连接的 revision 条件更新（陈旧版本影响0行）、外键错误回滚同一事务、关闭后重新打开读到持久化记录均 PASS。验证仅 SQLite 机制，非 SQLx/Rust/Mac 真实集成；不接触实际运行数据。沿用已确认 SQLx/SQLite、Axum REST/JSON、OpenAPI，无新技术选型。版本由 Muse 根据现有 Rust/Cargo 兼容性锁定，实际编译验收。

- 保留现有 factory.rs 作为唯一项目与任务入口，将内存任务 Map 替换为 SQLite，不增加平行 task registry、任务影子表、JSON 同步、编号映射或任务状态账本。现有 Project 注册也是内存 Map，故在同一 SQLite 中持久化最小 projects 表，替换该 Map；不是新增项目管理系统。其余模块使用同一 Factory::project 查询。原有四态不变，不恢复五阶段、ready 状态、审批、依赖门禁、调度、状态历史、任务级通信绑定。
- 单 Rust Backend 内增加最小 Axum 路由（backend/src/api.rs）及 SQLx migration（backend/migrations/0001_atomic_tasks.sql）。不启动新服务，不引入独立数据库进程、ORM、通用 repository 层、全局事件总线；不修改 Patrol/Runtime/Channel/Heartbeat/Adapter 业务。在现有 main 单实例锁之内初始化 Factory 与监听，真正接线。Web、完整 /api/v1/factory/snapshot、动画及指标页面归 0016，本轮只交付任务 CRUD/检查/统计与项目注册查询接口及真实可用 API，不假装已有 Web。0014 Shell 只适配 Factory::project 新签名，不改执行或白名单。
- 使用 Config.data_dir/bridge.sqlite3，必须属于 2.0，绝对路径，不使用工作目录作隐式数据根。不读写 1.0 .local/state、atomic-tasks.json 或旧 TASKS.json，不自动导入/重置既有数据。空数据目录是正常初始状态，损坏/权限失败不是空状态；明确 degraded，不影响独立通信与 Heartbeat。

### 7.2 数据契约与唯一身份

数据库由 SQLx migrations 顺序创建，连接启用 foreign_keys=ON、WAL、busy_timeout=2000ms，单池小规模（最大4连接），短事务。使用 SQLite INTEGER/TEXT，不保存任意复杂 JSON；所有 SQL 参数绑定。项目、任务 ID 是调用方提交的一个稳定、全局唯一字符串，大小写按原字符串保留，不自动改写；允许数字、字母、点、横线、下划线（首字符字母/数字，长度1–128），不强制 BRIDGE- 前缀，允许已存在的 bridge-2、bridge-2.0 等合法 ID，但同一项目不得再次注册别名。正式任务只有一个 ID（如 BRIDGE-2-0001）；0201 等规划号仅可作为标题/描述的说明，不建立第二套编号、映射表、分配编号但没有任务卡的中间状态。一次客户请求可新建一项或批量任务，注册即真实可查的任务记录。

| 表 | 字段、约束和含义 |
|---|---|
| projects | id TEXT PRIMARY KEY；name TEXT NOT NULL 非空；root TEXT NOT NULL UNIQUE（已存在本机目录的绝对 canonical 路径，注册时检查，防止同一 root 被另一个 ID 再登记）；repository TEXT NULL（仓库 URL/标识，纯数据，不自动拉取或执行）；created_at TEXT NOT NULL。修改根目录/删除项目不在本轮范围，重复 id/root 返回 conflict，不创建影子项目。 |
| tasks | id TEXT PRIMARY KEY；project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT；title TEXT NOT NULL 非空；description TEXT NOT NULL DEFAULT ''；priority INTEGER NOT NULL DEFAULT 0（i32，数值大优先，非门禁）；status TEXT NOT NULL DEFAULT 'Pending' CHECK IN('Pending','InProgress','Completed','Cancelled')；assignee TEXT NULL；branch TEXT NULL；pr_number INTEGER NULL（如提供必须正数）；blocker TEXT NULL；milestone_id TEXT NULL；resolution_note TEXT NULL；created_at TEXT NOT NULL；updated_at TEXT NOT NULL；completed_at TEXT NULL；revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1)。id/project_id/created_at 不可 PATCH；revision 是并发控制版本，不是任务编号。completed_at 仅当 status=Completed 非空；无自动完成、无依赖级联。 |
| task_checks | task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT；id TEXT NOT NULL（该任务内唯一、同 ID 不换任务）；kind TEXT NOT NULL CHECK IN('DoR','DoD')；text TEXT NOT NULL 非空；result TEXT NOT NULL DEFAULT 'Pending' CHECK IN('Pending','Pass','Fail')；evidence TEXT NULL（证据引用，如 PR/commit/实际输出位置）；PRIMARY KEY(task_id,id)。检查结果不是任务生命周期状态。 |
| 索引 | tasks(project_id,status,priority,created_at,id)、tasks(project_id,milestone_id)；task_checks 主键可按 task_id 查询。除此按实际查询需求，不预建冗余索引。 |

时间统一服务器 UTC RFC3339（可用 SQLite strftime('%Y-%m-%dT%H:%M:%fZ','now')，同一事务共用一次产生的时间），写入时真实记录，不伪造原历史开始/完成时刻。create 默认 Pending，允许经用户/Agent 实际验收证据明确提交其他四态；如初始 Completed，completed_at 表示本平台登记完成的时刻，而非未核实的历史事实。update 首次进入 Completed 置 completed_at，保持 Completed 的普通编辑保留它，显式离开 Completed 清空；已完成历史正常保留，新缺陷另建任务，不由系统自动回退。所有状态可显式任意转换（原 4 态测试），DoR/DoD、阻塞或负责人均不作自动门禁。弃用任务通过 Cancelled+resolution_note 保留，不提供物理删除任务；被合并任务可 Cancelled 并在 resolution_note 引用目标任务 ID，无关系表；拆分调用 create 新独立任务，延期改 milestone_id，均不影响其他任务或通信。

### 7.3 Rust 方法级契约（直接替换现有 Factory 实现）

Factory 为 Clone 的 SQLite pool 句柄，项目和任务均以 SQL 查询返回 owned struct，不保留可分叉的 Map 或缓存。替换旧 Factory::new/Default 到 open；已有 add_project/project/project_count 保留名称、改为 async/Result，add_task/tasks/set_status 由下列 create/list/update 直接替换，更新全部调用及测试；不保留兼容内存实现、不为单个状态新增平行方法。Project/TaskStatus 沿用原类型，扩充 Task 字段、TaskCheck、ProjectCreate、TaskCreate、TaskPatch、CheckPatch、TaskQuery、TaskPage、TaskDetail、TaskMetrics、FactoryError 等必要 DTO，与 HTTP JSON 保持 serde camelCase 字段。表中 Result 错误统一 typed FactoryError，不用 bool/空数组吞错误；方法级签名允许常规 Rust 借用写法调整，不改变契约。

| 现有/正式方法 | 输入、处理顺序、输出 |
|---|---|
| Factory::open(data_dir: &Path) -> Result<Factory,FactoryError> | 校验绝对路径，创建属 2.0 的 data_dir（缺失才创建），连接 bridge.sqlite3，连接级 foreign keys/busy timeout、WAL、迁移、读回 schema。失败保留原库及错误路径，不删除、重建或回退内存。测试使用独立临时目录实际文件。 |
| add_project(&self, input: ProjectCreate) -> Result<Project,...> | 校验 ID/name/root，root 必须绝对且 canonicalize 后为现存目录；repository 可空；一事务 INSERT、读回。ID 或 canonical root 冲突返回 Conflict。禁止更新另一个项目的 root；失效 root 的后续 Shell 调用仍应如实失败。 |
| project(&self,id:&str) -> Result<Project,...> / projects(&self) -> Result<Vec<Project>,...> / project_count(&self) -> Result<u64,...> | SQL 单项目读取、按 id 稳定排序列表及 count，未知 ID 返回 NotFound；数据库失败不是空列表。executor::agent_run 改 await project，仍将同一注册 root 交给既有 run_in，不接受调用者指定 cwd；相关 Shell 测试必须无回退。 |
| create(&self,project_id:&str,items:Vec<TaskCreate>) -> Result<Vec<TaskDetail>,...> | 单项/批量同一方法（1–200项）；先校验项目、重复 ID、状态、字段及各项初始检查（1个任务内检查 ID 不重复），同一短事务 INSERT tasks 和 task_checks，任一失败全部回滚，按输入顺序返回已持久化的详情；不预分配编号、不留半个登记。默认 Pending、priority=0、文本描述空、检查 Pending、revision=1；允许显式初始四态及检查结果（真实证据约定，不新增门禁）。重复已有 ID 返回 Conflict，说明冲突 ID；请求回执丢失时先 get/list 核对实际记录，不按新 ID 重发。 |
| get(&self,id:&str) -> Result<TaskDetail,...> | 一读事务取得指定任务和按 kind/id 稳定排序的检查项，返回 revision 与完整字段，不存在 NotFound。project_id 来自数据库；无需第二编号或另一路径查询。 |
| list(&self,query:TaskQuery) -> Result<TaskPage,...> | 必填 project_id，验证真实注册项目；可选 status/milestone_id 精确筛选，limit 默认50、1–200，offset 默认0；同一 read transaction 计算匹配 total 并返回摘要 items，按 priority DESC,created_at ASC,id ASC 稳定排序。已知项目确无任务才 true empty/total=0；未知、错误区分。检查详情 get 按需加载，不复制全量检查。 |
| update(&self,id:&str,expected_revision:i64,patch:TaskPatch) -> Result<TaskDetail,...> | 校验至少一个允许修改字段、拒绝未知字段、不可变字段；缺失保持旧值，明确 null 只清可空字段（使用能区分 omitted/null 的 DTO）。使用短事务读取旧值并以 UPDATE ... WHERE id=? AND revision=? 条件写入，revision+1、updated_at 同事务；已完成时间按 §7.2 处理。影响0行区分 NotFound/Conflict（提供当前 revision）；不覆盖另一写者，不改其它任务、不自动更改检查或状态。重大 DoD 变更由调用者更新相关检查。成功同事务读回。 |
| update_check(&self,id:&str,expected_revision:i64,changes:Vec<CheckPatch>) -> Result<TaskDetail,...> | 至少1项；明确 upsert 或 remove 已有检查 ID（不存在的 remove 返回 NotFound）；同一任务内不得重复 change ID。先 CAS 更新 task revision/updated_at（比较任务全体版本），再按输入应用 checks，任一错误回滚全部含 revision。upsert 新项需要 kind/text，可选 result/evidence；修改已有 kind 或 text 时旧 Pass/Fail 与 evidence 清为 Pending/null（即使输入同时传新 PASS，必须另一次明确检查记录以避免复用失效 PASS）；仅更新 result/evidence 时保留定义；明确 remove 才删除该检查，无检查历史表。不因检查结果改变 task.status，不签发验收，成功读回详情。 |
| metrics(&self,project_id:&str,milestone_id:Option<&str>) -> Result<TaskMetrics,...> | 在同一只读事务从 tasks/task_checks 聚合同一项目/可选里程碑的事实：total=四态和；pending/inProgress/completed/cancelled；completionRate=completed/(total-cancelled)，分母0→null，比例0–1；DoR/DoD 各 total/pending/pass/fail；dorReadyTasks=存在≥1项DoR且全部Pass的非取消任务数，dorNotReadyTasks=存在DoR但未全部Pass，dorUnspecifiedTasks=无DoR的非取消任务数；三者和为非取消任务数，指标只是展示非门禁。检查汇总排除 Cancelled（明确同口径），错误返回异常，不制造零/百分比。updatedAt 为本次真实采样时刻。无需构造当前任务绑定、完工预测或五阶段。 |

并发原则：所有写入事务内使用 revision CAS，成功只递增一次；CAS 是写入安全，不是业务状态门槛。并发 SQLite BUSY/LOCKED 超出 busy_timeout 返回可诊断 503，不当成功；读→写遇 BUSY_SNAPSHOT 同样失败，调用者读新版本后决定是否重试。不同任务的操作无业务耦合，无锁跨 NATS/Agent 调用；不无限重试。回执丢失优先 GET 核对，不能把超时当未执行。

### 7.4 REST 对外契约（同一 Backend、真实可调用）

绑定 Config.api_port 的 127.0.0.1，复用既有 Config，无 Web 页面、额外守护进程或公网暴露。任务/项目 API 使用同一个部署凭据 BRIDGE_API_TOKEN（由本机已有授权的环境配置提供，不加启动命令参数、不提交 Git/日志/Skill，缺失/空值时明确任务 API unavailable/503，不开启无授权写入口；Authorization: Bearer <token> 无效/缺失 401）。本轮采用同一凭据保护项目路径与任务读写，非按角色多租户授权系统。客户端只能请求已配置权限的本机 API；不加任意 CORS、远程代理、MCP 或外部模型调用。布署时凭据由受权执行者配置，不在通信帧传递。未来外部 Agent 接入沿同一契约，GPT 无本机网络时用现有 Muse 执行授权通道，不假称可直接访问。

| 方法/路由 | 请求及响应（JSON camelCase） |
|---|---|
| POST /api/v1/projects | {id,name,root,repository?}，201 Project；同 ID/root 409。 |
| GET /api/v1/projects | 200 {items:[Project...]}（稳定排序、无隐藏过滤）。 |
| POST /api/v1/tasks | 单一请求形状 {projectId,tasks:[{id,title,description?,priority?,status?,assignee?,branch?,prNumber?,blocker?,milestoneId?,resolutionNote?,checks?:[{id,kind,text,result?,evidence?}]}]}，1项或批量均走 Factory::create 同一原子事务，201 {items:[TaskDetail...]}。 |
| GET /api/v1/tasks?projectId=...&status=...&milestoneId=...&limit=50&offset=0 | 200 {items:[Task摘要...],total,limit,offset}；total 与筛选范围一致，摘要含 revision，不含完整 checks；没有第二套任务读取/过滤。 |
| GET /api/v1/tasks/{id} | 200 TaskDetail（完整任务字段及 checks）；未知 404。 |
| PATCH /api/v1/tasks/{id} | {revision,patch:{title?,description?,priority?,status?,assignee?,branch?,prNumber?,blocker?,milestoneId?,resolutionNote?}}；200 TaskDetail，新 revision；输入中的 null/omitted 语义见 update。 |
| PATCH /api/v1/tasks/{id}/checks | {revision,changes:[{op:"upsert",id,kind?,text?,result?,evidence?} 或 {op:"remove",id}]}；200 TaskDetail；非空 changes，原子。 |
| GET /api/v1/projects/{id}/task-metrics?milestoneId=... | 200 TaskMetrics（§7.3 口径）；统一工厂快照未来直接复用同一方法，不另算。 |

API handler 只做 auth、提取/校验 DTO、await Factory 方法、映射 HTTP；不写 SQL、不自建缓存、不判断业务完成。全部写入成功响应必须在 commit 成功后才返回；201/200 不是业务 DoD 认证。400 非法 JSON/字段/缺少必填/非法枚举/空批次；401 无效凭据；404 未知项目、任务、显式删除的检查不存在；409 revision、重复 ID/root（返回当前 revision 或冲突 ID）；413 JSON 超过256KiB；503 任务数据库/API配置不可用或 BUSY；500 未知内部错误。失败统一 application/problem+json，{type:"about:blank",title,status,detail,code,instance}，冲突可带 currentRevision/conflictingId，不返回 token、SQL 或私有凭据细节。HTTP 超时不自动判定写失败。使用现有设计选定的 Axum/Serde/Utoipa 生成真实 OpenAPI（文档包含所有上述路由、DTO、Bearer 与错误）；本轮可在 API 模块提供生成的 OpenAPI JSON（同样受 auth），不做 Swagger 网页、独立文档服务和前端 TS 生成，后者归 0016。

### 7.5 生产调用顺序、降级及验收

main 取得唯一进程锁后，从已有 Config.data_dir 调 Factory::open；将唯一 Factory clone 交给 Axum Router state（或明确 unavailable 状态），在 Config.api_port 实际监听；任务 API 初始化/监听失败显式报告组件与原因，通信 Runtime、NATS、Heartbeat 仍独立工作。NATS 不可用不阻止已可用任务 API。请求不等待巡检或会话；健康只报告任务模块实际状态，不宣称 API 未监听时健康。使用现有 CancellationToken/信号，在同一 Backend 内保留并 join HTTP server task，停止接收新请求、等待有界在途事务，正常关闭池；不为此改写通信调度和重启服务机制。无对 1.0 的操作；测试启动使用隔离 data_dir、端口、BRIDGE_RUNTIME 非1，不发 Agent 消息；上线由 GPT 终审后 Muse 经已有正式入口部署，保持生产 NATS 和 Runtime 投递状态，不自动清理。

一次注册示例（说明请求体而非已在生产执行）：
- POST /api/v1/projects：id=bridge-2、name=Bridge 2.0、root=实际已核实绝对仓库根、repository=实际 GitHub 仓库。
- POST /api/v1/tasks：projectId=bridge-2，tasks 数组可包含真实已有的 BRIDGE-2-0001..0018 正式编号、标题及有证据的状态/检查；只用一个入口，批量原子登记，GET list total 与真实数组一致。开发/验收先用临时虚构项目和测试 ID，真实 2.0 任务的首次导入由 GPT/Muse 核对已登记列表及实际完成证据后另行受权执行，绝不从 1.0 文件盲导、重复登记、借历史 PASS 或伪造完成。400/409 保持数据不变，修正后才重试。普通 CRUD 不依赖工厂 UI、任务卡或聊天状态。

自动化新增最多5组、复用/改造既有 factory_acceptance 四项测试，不叠加重复模块测试；所有新增测试使用临时磁盘 SQLite 和真实 Router/loopback 请求或等效实际 handler 测试，不只测 DTO/伪内存函数。测试入口及断言必须经过生产 Factory 方法，最终 cargo fmt/check/test 及原有 Shell/通信回归按 QUALITY.md。

| 组 | 验收标准 |
|---|---|
| T01 注册/持久化 | 真实 API 注册项目、同 root/ID 冲突、一次注册多任务（含点号/连字符 ID）、重复项或非法项目使整个批次0写入；关闭重开同路径 ID/字段/checks/版本一致，GET list total/分页与数据库一致。验证现有 Shell agent_run 通过同一 Factory project 查询实际根目录，不回退。 |
| T02 动态调整 | 实际 PATCH 测试标题、优先级、负责人、里程碑、Cancel 合并说明、拆分 create、四态任意显式转换；完成时间正确、不自动检查门禁、不影响其他任务/项目；unknown project 不是假0。 |
| T03 检查与统计 | 同一任务 DoR/DoD 创建、更新、明确 null 与 omitted、定义变化清除旧 PASS、删除、非法 changes 整体回滚；完成不由 checks 自动驱动；metrics 各口径（含取消、空分母 null、三种DoR就绪统计）、API 与 SQL 权威读回一致。 |
| T04 并发/异常/授权 | 两个 caller 对同 revision 写，只有一个成功，另一个409，check/task 共享版本，回执丢失读回，故障/写回滚不产生半任务；无/错 token401、配置缺失503，非法 JSON/状态400、未知404、数据库损坏/不可写真实异常、loopback 监听与 OpenAPI 契约匹配。数据库故障和 NATS 离线分别验证局部隔离，不启动额外发送实例，通信代码与回归不受影响。 |
| T05 真实 Agent API | Muse 在隔离 2.0 实例使用受权本机 API：注册一次项目、批量登记可验证测试任务、GET/PATCH/检查/metrics、重启只该隔离实例后数据保留，证明 API 实际存在并工作；GPT 据真实请求/响应和 GitHub HEAD 审查。SHELL/Agent 外部通道不可用应如实标明；本任务不宣称 GPT 云端直连能力、Web 对账或三项真实自研发任务已完全通过（0016/0018 负责），不伪造真实项目完成。 |

DoD：迁移/Factory/REST/真实生产接线、T01–T05 中本任务范围全部有证据，旧 Factory Map/平行路径清除；最终分支精确 SHA、独立 PR、全量必要回归，GPT 对照冻结设计终审 PASS 后合并 bridge2.0；Muse 才按既有部署入口执行实际版本、首次真实登记和用户可见后续集成。新 API 的凭据、版本策略、路径及分页/批次限制是本轮对既有待定技术细节的冻结值，不改变既有四态与产品边界。
