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
