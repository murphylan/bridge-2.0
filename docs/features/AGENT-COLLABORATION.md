# Agent 自动协作（产品设计）

## 3.1 协作定位与职责边界

Bridge 提供通信、巡检、催办和状态展示；Agent 自主分工、执行、验收与交付，用户负责目标、授权和必要裁决。沿用已确认的 GPT 与 Muse 单协作主线，业务角色不硬编码，Bridge 不判断业务语义，不建设独立协作引擎或流程编排引擎。

### 已确认：第三个官方 Skill
用户明确批准新增 Bridge Collaboration Skill。与 Bridge Task Skill、Bridge Knowledge Skill 一样，由产品维护、Agent 执行，Bridge 核心不执行 Skill。协作 Skill 指导角色恢复、标准通信标记、Bridge 优先通信、GitHub 资源共享及 PR 备援、主动反馈、连续推进、阻塞处理和必要用户裁决。项目特定角色、返修上限、审批权限由项目规则定义，不作为通用硬编码。已验证经验可沉淀到 bridge/KNOWLEDGE.md，正式项目规则由项目文档维护。不新增 COLLABORATION.json 或协作数据库。

建议产品目录 skills/bridge-collaboration/SKILL.md，与 bridge-task、bridge-knowledge 并列；具体 Skill 内容、兼容性、初始化引用及方法级验证待后续设计。用户项目仍使用 bridge/TASKS.json 与 bridge/KNOWLEDGE.md。底层基础能力保持稳定，上层工作方法持续进化。

本次归档为产品设计，不创建实际 Skill，不授权编码。3.2 角色定义与初始化机制待确认。
