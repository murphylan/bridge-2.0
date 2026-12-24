# Agent 自动协作（产品设计）

## 3.1 协作定位与职责边界

Bridge 提供通信、巡检、催办和状态展示；Agent 自主分工、执行、验收与交付，用户负责目标、授权和必要裁决。沿用已确认的 GPT 与 Muse 单协作主线，业务角色不硬编码，Bridge 不判断业务语义，不建设独立协作引擎或流程编排引擎。

### 已确认：第三个官方 Skill
用户明确批准新增 Bridge Collaboration Skill。与 Bridge Task Skill、Bridge Knowledge Skill 一样，由产品维护、Agent 执行，Bridge 核心不执行 Skill。协作 Skill 指导角色恢复、标准通信标记、Bridge 优先通信、GitHub 资源共享及 PR 备援、主动反馈、连续推进、阻塞处理和必要用户裁决。项目特定角色、返修上限、审批权限由项目规则定义，不作为通用硬编码。已验证经验可沉淀到 bridge/KNOWLEDGE.md，正式项目规则由项目文档维护。不新增 COLLABORATION.json 或协作数据库。

建议产品目录 skills/bridge-collaboration/SKILL.md，与 bridge-task、bridge-knowledge 并列；具体 Skill 内容、兼容性、初始化引用及方法级验证待后续设计。用户项目仍使用 bridge/TASKS.json 与 bridge/KNOWLEDGE.md。底层基础能力保持稳定，上层工作方法持续进化。

本次归档为产品设计，不创建实际 Skill，不授权编码。3.2 角色定义与初始化机制待确认。

## 3.2 Agent 角色定义与初始化机制（用户已确认）
Agent 身份与业务角色解耦；首版 GPT 默认主导、Muse 默认执行，具体职责由项目定义，不硬编码。复用 F01：Web 设置分别提供标准初始化提示词，复制时填入项目名称、本地根目录、GitHub 地址，用户手动发送到对应会话；初始化独立于 Bridge 后台及另一 Agent。提示词提供身份、协作对象、通信协议、自检规则、项目定位及官方 Skill 获取指引，不重复存储完整知识。Agent 自主获取并按需使用 Task、Collaboration、Knowledge 三个官方 Skill；Bridge 不安装、加载、执行或监控 Skill。原生 Memory 保存项目定位、角色和关键约定；Skill 保存通用方法；项目正式文档为需求、架构、规则及裁决权威；TASKS.json 为任务状态权威；KNOWLEDGE.md 积累经验。日常复用 F01/F02 固定“继续”，Agent 按需恢复身份、项目、职责、当前进度并推进，不要求每次全量读取。无新增初始化服务、角色数据库、记忆同步、初始化状态机或独立定时器。GPT/Muse Skill 兼容性、获取方式、提示词具体内容及实际恢复效果待技术验证。3.3 自主协作与工作推进机制待设计。

## 3.3 Agent 自主协作与工作推进（用户已确认）
Agent 主动通信、反馈、执行、验收、交付并推进下一任务，PM 仅保障协作。Bridge 优先传递普通消息，GitHub 共享资源及 PR 备援，由 Agent 选择通道，不新增路由引擎。Collaboration Skill 指导纠偏、重新分工、能力接管及必要裁决；Bridge 自身项目继承同一缺陷最多两轮返修后 GPT 接管、Muse 独立测试验收，简单错误可提前接管；不作为通用硬编码。Agent 在既有授权内自主推进，重大需求/设计变更、超授权及项目规定事项请求用户裁决。完全复用 F02 统一 Heartbeat、5秒读取及30秒条件催办“继续”，不新增业务阶段、任务状态、返修次数相关催办条件。完成 DoD 后更新 TASKS.json，按需积累 KNOWLEDGE.md，选择下一可执行任务，直至目标完成或确需裁决。三个官方 Skill 协同，不强制每任务产生知识记录。不新增协作引擎、调度器、业务状态机、审批引擎、返修计数或计时器。Skill 实际效果待验证。
