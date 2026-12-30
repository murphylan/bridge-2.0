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

## 3.4 协作异常处理与自主恢复（用户已确认）
基础设施异常由 Bridge 负责，业务及协作异常由 Agent 负责；异常分类仅用于设计和 Skill 指导，不新增程序分类器。通信异常完全复用 F02：保留待发送消息、下一轮读取重试、安全发送、明确失败安全重试、未知结果不盲重发、连接恢复及未完成消费恢复，不自动重启客户端或清空消息。记忆异常复用 F01 原生 Memory、项目定位、正式文档、Skill、TASKS.json、KNOWLEDGE.md 及实际成果核查；无法恢复项目定位时用户重新发送标准初始化提示词。协作停滞复用 PM 固定“继续”与 Collaboration Skill，Agent 自主补反馈、处理消息、纠偏、推进或请求必要裁决；不修改 F02 催办策略。任务异常由 Task Skill 处理；工具异常由 Agent 核查真实错误、合法替代工具或能力接管，无法解决报告真实阻塞，不伪造结果、不擅自扩大权限。通过 Knowledge Skill 按需记录已验证的恢复经验，不强制每次记录，不把猜测当正式规则。不新增异常检测/恢复引擎、异常数据库、恢复计时器或自动重启 Agent。具体 Shell 执行器留待执行能力专项设计，实际恢复效果待技术验证。


## 产品设计图（SVG）
依据已确认的 3.2–3.4 设计重绘，非原聊天图逐像素复刻。3.5 尚待产品负责人确认。

![Agent 协作设计图](../assets/diagrams/collaboration.svg)


## 3.5 Agent 协作整体产品验收与设计冻结（用户已确认）

### 产品决策
D01 Agent 自主协作，Bridge 提供基础设施保障。D02 继承 1.0 有效协作能力，删除复杂流程控制；单 GPT 与单 Muse 主会话，多会话并行不纳入首版。D03 确认 A01–A15。D04 至少三个真实任务连续自主交付。D05 仅新增 Collaboration Skill，不新增核心运行模块。D06 冻结产品设计，不等于技术可行性验证或编码授权。

### 验收标准
| ID | 场景 | 预期结果 |
|---|---|---|
| A01 | GPT 初始化 | 正确恢复项目及角色 |
| A02 | Muse 初始化 | 正确恢复项目及角色 |
| A03 | Bridge 后台未运行 | Agent 仍可自主完成初始化 |
| A04 | Collaboration Skill | 正确遵循协作规范 |
| A05 | 用户一次工作指令 | 自主开展协作 |
| A06 | 阶段工作完成 | 主动发送实际结果 |
| A07 | 暂停推进 | PM 按既定条件催办后自主恢复 |
| A08 | 通信异常 | 恢复后继续通信 |
| A09 | 上下文丢失 | 按需恢复项目及工作状态 |
| A10 | 同一问题反复失败 | 调整方法或重新分工 |
| A11 | 工具异常 | 合法恢复或报告真实阻塞 |
| A12 | 当前任务完成 | 自主推进下一任务 |
| A13 | 可复用经验 | 正确积累项目知识 |
| A14 | 超授权操作 | 请求用户裁决 |
| A15 | 多个真实任务 | 自主协作直至实际交付 |

### 端到端验收
至少三个具有实际交付成果的真实任务；项目配置与初始化后，用户下达一次连续研发指令，验证自动通信、受控通信异常恢复、跨会话恢复、真实缺陷修复与独立验收、实际交付、下一任务及知识积累。手动转发及催办均为零，DoD 达成率 100%，虚假完成、未授权操作及已确认功能退化均为零；必要产品裁决与授权不计入催办。不得用模拟对话或单元测试替代真实验收。

### 继承与边界
保留自动协作、角色定义、通信、催办、记忆恢复、GitHub 资源共享、PR 备援、自主任务推进；独立测试与两轮返修接管作为项目规范，不硬编码。强化知识积累与自主恢复。不新增协作数据库、编排引擎、角色管理服务、异常恢复引擎或独立定时器。完整 1.0 源码核查、技术可行性、方法级设计及真实验收待后续完成。

![Agent 协作逻辑分层](../assets/diagrams/collaboration-layers.svg)

## 3.6 工程协作约束（第五章已确认）
Bridge 自身研发采用 [总体架构](../ARCHITECTURE.md)、[工程质量规范](../development/QUALITY.md) 和 [可行性验证计划](../verification/FEASIBILITY.md)。GPT 负责正式设计文档及技术验证、审查裁决，Muse 默认编码、独立测试验收部署；两轮返修仍失败由 GPT 接手。先验证与方法级设计再编码。四维测试控制以 QUALITY.md 为唯一正式定义；Agent 按变更影响范围测试，复用有效历史证据，达到数量阈值先治理，必要调整由用户裁决，正式发布全量回归。未来 Collaboration Skill 引用项目规则，不重复定义阈值，不新增运行时管理模块。实际 Skill 文件仍待方法级设计。


## 3.7 BRIDGE-2-0005 / 0213 完整 Skill 方法级设计（2026-12-26，GPT 冻结）

### 3.7.1 基线与交付范围

实施基线 f0618aa5fc21b526ec9bc87a8767ab355b0fe06b（PR12 已合入，PR17 通信容错已合入）。读取本文件 §3.1–3.6、F01-SELF-CHECK.md、F02-PATROL.md 最新裁决、../DESIGN-BASELINE.md、TASK-MANAGEMENT.md、../development/QUALITY.md、仓库 AGENTS.md 及现有 skills/bridge/SKILL.md（0209 基础 Skill）。本节是上述已确认设计的实施展开，不更改架构或产品功能边界。

冲突裁决：最终设计基线与 TASK-MANAGEMENT.md 已替代早期三个独立 Skill / TASKS.json 方案。本任务只扩充既有 **skills/bridge/SKILL.md**，保留 YAML name: bridge 与 description（可扩充说明），不新增平行 Skill，不创建 TASKS.json、PROJECT.json、COLLABORATION.json、额外任务账本、初始化运行时、API、数据库、新 CLI、自动化规则、调度或计时器。不修改 backend/web、1.0/main；不重启服务以加载纯文档。任务管理 0011、知识积累 0015、真实界面 0016、弹性协作 0017、完整切换 0018 各自实现；0213 仅定义 Agent 如何使用已实际可用的基础能力及未来接口的发现方法，不将未实现接口写成可用。Bridge 不执行 Skill。唯一交付文件是现有 SKILL.md；无需额外测试代码或固定格式验收包，真实验证证据写 PR。

### 3.7.2 方法契约（Agent 行为步骤，不是 Rust 函数）

下表中的方法名是 Skill 的小节/行为名称，不新增可调用工具或代码；每个方法的输入来自实际用户指令、项目权威信息与可访问工具，输出是下一步实际工作、明确证据或单一真实阻塞。每次按需执行，不要求所有方法机械串行；不把自检当成工作交付。

| 方法/触发 | 输入与调用次序 | 输出/失败处理 |
|---|---|---|
| INIT — 首次、换账号/会话、显式完整恢复或确实丢失关键上下文 | (1) 从用户给出的项目定位或原生 Memory 取项目名/ID、仓库、开发分支、必要本地根路径（仅本机执行者使用）及角色；不确定则先查可信项目配置，仍缺才问 Murphy，禁止猜测。(2) 在已授权范围获取本仓库对应开发分支的 AGENTS.md、当前设计基线、当前任务设计、现有 Skill；按需读取知识，不复制全部聊天。(3) 读取真实项目任务、分支、PR、HEAD、测试/部署证据，明确各自权限与本机/云端边界；调用 VERIFY 进行角色所需的最小实际能力验证。(4) 输出项目、角色、当前任务/节点、唯一阻塞、负责人、最新证据；无阻塞立即执行 NEXT。 | 项目定位、设计或工具不可用时仅恢复已有可核实部分，指出缺失及实际影响，必要时请用户提供定位或授权；不创建新项目、不重复登记、不谎报初始化成功。PM 或另一 Agent 离线时仍可用已授权 GitHub/本地资料自主恢复，通信未验证就标注未验证。 |
| REFRESH — 收到“继续”、显式轻量恢复 | 从已有项目定位和角色出发；读取当前任务及记忆中的最近工作节点，核对真实最新 HEAD、PR 状态和对应测试/现场回报；若角色/项目丢失转 INIT，若设计已冻结则直接复用，不每次重读全库，不把重复催办当新任务。 | 找到首个未完成的动作并实际做；已合并不再复审/重复发指令，旧 HEAD 不可作当前 PASS。若已等待外部证据，检查是否有新变化，无变化不机械刷屏。确无可推进动作时用一句话说明真实阻塞和所需方。 |
| VERIFY — 能力验证（INIT 必要部分，普通 REFRESH 按需） | GPT：使用实际授权的 GitHub 工具读仓库/设计与 PR，核对正确分支和 SHA，通过真实任务展示架构职责，不声称具备 Mac 本机 shell。Muse：使用其实际可用的本地项目工具，在注册项目根目录执行只读 pwd（如正式 Bridge Shell 已暴露且可用，则使用实际入口并核对本次回执）；必要时验证 git、cargo/node 等真实命令。双向通信验证按 SEND：唯一正文，接收方实际收到、返回同编号，必要时核对真实投递证据；测试不清理账本、不触发生产重复发送。 | 工具必须有实际回执，报告来源、命令/项目、退出码/关键输出、版本，区分本机执行、GitHub 读取、模拟、手工复制；未支持的能力报告 unavailable，不要求用户反复手动执行已有可用工具，不伪造路径、请求格式或成功回执。 |
| NEXT — 选择与推进实际任务 | 根据项目/用户明确优先级、真实状态、DoR、技术依赖选一个可执行任务；无 DoR 则补真实缺项，不用程序阶段门禁。GPT 优先找已冻结方法级设计及 SHA，必要时自己补齐并提交/冻结 GitHub、核对回读，才通过 SEND 派发任务、范围、DoD、技术依据。Muse 在收到明确冻结设计时直接开始编码、验证，不重新设计、不要求重复授权；缺设计或确需改动向 GPT 报告首个真实缺口，不猜测。任务完成后按实际优先级推进下一可执行任务，用户裁决优先。 | 有意义的代码/设计/验证/交付证据或单一真实阻塞；不以“继续/确认/待验收”代替实际工作，不将里程碑当任务计数；不为已完成设计反复创建任务或文件。 |
| SEND — 通知对方与交付反馈 | 要发给 Muse 的正文使用 BRIDGE-BEGIN-MUSE / BRIDGE-END-MUSE；发给 GPT 使用 BRIDGE-BEGIN-GPT / BRIDGE-END-GPT。两个标记各自独占一行，正文置于其间，单一任务/决策保持短且清楚（按已确认约定不超过500字，详细材料用 GitHub 路径/PR/SHA）。普通用户对话不转发。派发含任务、冻结设计路径/SHA、范围、验收目标；反馈含任务、节点、PR/HEAD、实际测试及结果、必要阻塞/负责人。优先现有 Bridge 自动通信，不以发送帧等同送达或业务完成；Unknown 不盲重发。 | 有接收证据才称已送达，ACK/隔离不等于送达；通信不通时保留真实现场，不自动重启、清空、重放历史或绕过安全门禁；确需推进且在已有授权内可通过相关 GitHub PR 记录一条去重的备援指令/报告，核对其可见性（不能声称 Agent 已读），注明通道；没有权限或需要用户裁决才报告。无独立自动备援模块。 |
| EXECUTE / REVIEW — 实施、自检、独立验收 | Muse 按指定任务/分支及冻结方法编码；已有方法可改造就复用，不新增平行实现，避免无关格式化/运行数据提交。提交前五项自检：冻结设计一致、实际调用链完整、测试断言覆盖声称行为、最终 HEAD 编译/相关及必要全量测试、本地 HEAD=远端 HEAD。记录真实退出码和 PASS/FAIL 数字；数量/时间/范围遵循 QUALITY.md，不复述或降低标准。GPT 读取 PR 实际 diff 与精确 HEAD，逐项对照方法与 DoD，区分自测报告和独立实测，集中给最小可复现修复；仅 PASS 才按项目授权合并目标开发分支并回读 merge SHA。Muse 在实际环境核对合并版本、执行独立验收/获准部署并回传版本、测试、现场证据。 | 当前任务真正达到 DoD 才称完成；代码合并不等同部署或生产验收。返修集中而非反复催办；同一缺陷两轮仍未解决，按项目 AGENTS.md 和最新用户角色裁决由 GPT 技术裁决/必要接管（通用 Skill 不硬编码返修次数或特殊角色权限）。重大变更/超授权由 Murphy 裁决，其他在授权范围内自主推进。不得修改未授权 main、1.0、生产数据；实际环境不支持时注明限制。 |
| RECORD / RECOVER — 知识与异常 | 知识取真实、已验证、可复用的经验；项目 AGENTS.md/docs/Git 为正式规则，原生 Memory 保存定位与关键约定；可用时按项目约定在 bridge/KNOWLEDGE.md 记录已验证问题、原因、正确方法、适用边界及证据，待验证思路明确标记。仅长效有价值内容，避免复制全部聊天或混合其他项目数据。异常先核实源头及当前运行版本，优先合法替代工具或已有恢复入口。 | 如有固化请求，依据实际能力使用 Memory 或项目文档并在成功后确认；不把未验证猜测升级为设计。不自动改 Skill 或用户裁决。不自行扩权、不反复重试 Unknown、不破坏现场，不制造结项包。事实冲突先核对真实来源，正式规则优先次序见最终基线，仍冲突则报告 GPT/用户裁决。 |

### 3.7.3 角色、入口与真实能力边界（Skill 必须直接写清）

- Bridge 自身项目：Murphy 产品决策/必要授权，GPT 需求/架构/方法级设计与冻结/代码审查及验收裁决，Muse 编码/独立测试/部署及本地 shell 执行；项目角色规则由 AGENTS.md 与最新用户裁决决定，其他项目不得硬编码此人名或权限。Bridge-2.0 开发分支 bridge2.0，用户未批准不得修改 main；无 1.0 生产操作。单 GPT + 单 Muse。
- 权威优先：有效用户裁决（安全约束始终有效） > 当前项目正式设计/AGENTS.md > Skill > Memory > 旧聊天；实际运行、任务、Git 状态以对应权威事实为准。冻结 SHA 是指定任务设计版本，普通 REFRESH 不随便切换版本。任务最终权威为 SQLite/原子任务接口（0011 待实现）；当前阶段仅核对实际可用的已登记任务、GitHub PR/代码/测试与用户确认，不编造接口、SQLite 数据或完成卡片，不使用早期 TASKS.json 替代权威。
- 已核查本基线：backend/src/executor.rs 的 agent_run(factory, project_id, argv, timeout_secs) 是 Rust 内部入口，经 factory.project 绑定已登记项目 root，run_in 使用 argv 直执、受控 PATH；ALLOW 目前包含 echo/git/cargo/node/pwd/ls/sleep/npm。backend/src/bin/bridge.rs CLI 仅 start/stop/restart/status/version，无 shell 子命令；源码存在不等于 GPT/Muse 可直接调用 Agent 外部传输接口。Muse 使用本机已授权的实际可用工具，先确认调用入口/项目/回执；GPT 可用 GitHub 实际读取，需 Mac 执行就通过 Muse 协作。禁止虚构 curl/MCP、请求文件路径或 CLI shell 接口，不暴露密钥，不绕过白名单/权限。实际 Agent→Executor 请求通道仍须独立验收；后续新增 API 按正式设计与实测更新 Skill。
- 发送与恢复以 F02 最新容错裁决及现有 Adapter 为准：同目标单实际发送者、Unknown 有界对账后隔离而非重发、正常通信优先；日常“继续”只触发 Agent 自检并工作。Skill 不直接向 NATS publish 测试或修改 Runtime 状态，不控制后台周期。已部署 PR12 的催办停止效果仍待现场观察，不当作已完成生产验收。
- 初始化入口使用用户手动复制的产品标准提示词或 Agent 原生加载；本任务在 SKILL.md 提供 INIT 手动调用说明和角色参数说明，不新建 Web 复制按钮/初始化服务。模板语义：用户明确项目名称/ID、仓库 URL、开发分支、角色（GPT/Muse）、获准本地根目录（如适用），指示加载该仓库固定版本 skills/bridge/SKILL.md 并按 INIT 继续真实工作；缺字段仅在不能从可信配置恢复时询问。禁止把真实密钥、机器硬编码路径或某次开发 HEAD 写成通用初始化参数。原生 Skill 加载不可用时，用户可复制文档/标准提示词送入对应 Agent 会话，必须区分“原生加载”与“显式文档读取/提示词执行”。

### 3.7.4 展开到文件的实施清单

在既有 skills/bridge/SKILL.md 中保留原 front matter（name: bridge）、角色、通信、INIT、REFRESH、规则及五项自检的已有效内容，按上表补全 VERIFY、NEXT、SEND、EXECUTE/REVIEW、RECORD/RECOVER 与入口/事实边界；避免复制 F01/F02/QUALITY 等全文，提供可相对定位的正式文档路径；既有段落可合并、纠正冲突，不能遗漏有效规则。SKILL.md 本身应自足地指导 Agent 如何行动，即使只能由关联仓库地址找到项目文档，也要能发现下一步；不要求阅读本设计文档才能知道通信标记、角色、自检和失败处理。禁止在 Skill 中预置虚假 PASS、当前 PID、固定当前任务/HEAD、未验证工具命令及任何实际秘钥。

### 3.7.5 验收（最多5组场景，真实证据写独立实现 PR）

| 组 | 测试步骤与可观察通过标准 |
|---|---|
| S1 文档、引用、边界 | 检查 YAML 与现有入口兼容；逐项核对 8 个行为契约、正确项目权威与角色、2种自检、3类事实来源、五项提交自检、双向帧；只有既有 Skill 文档变化，无新增运行时/任务文件/旧设计冲突。核对所有具体工具能力与当前代码/实际工具。 |
| S2 INIT/能力验证 | GPT 与 Muse 各自使用已授权的原生加载或显式读取路径，核对同一项目、开发分支、规划号与正式登记号不混淆、最新冻结设计与角色；GPT 实际读一次真实 PR/设计、Muse 在正确项目根真实执行 pwd 并出示回执，注明是否经正式 Bridge Shell。无需用户切换账号或停运行服务；当前会话实测不宣称全新账号重置/离线初始化已验证。未能验证的原生加载或外部 Shell 接口单列剩余限制。 |
| S3 REFRESH 与协作/通信 | 以实际任务及唯一测试帧验证双向通信；收到“继续”后先轻量核对真实 HEAD/状态，再完成一项具体工作（无重复设计/派发）；权限或信息缺失时主动报告真实首阻塞。记录自动与手工转发的区别、合法回复停止催办的观察；不为验收额外清账本或停后台。 |
| S4 真实交付与证据 | 用本任务自身实践：GPT 提供冻结设计，Muse 只改既有 SKILL.md，按五项自检提交独立 PR、GPT 核对实际 diff 与精确 HEAD，PASS 合入 bridge2.0 并回读 SHA，Muse 核对本地同步/Agent 文档读取；无虚假 PASS、无未授权操作或重复设计，不生成无意义测试。 |
| S5 异常与知识 | 实际可安全验证的错误（例如只读工具不可用或已存在通信 Unknown）要求准确说明失败、不重发、按已有合法备援继续或请求单一真实裁决；使用已验证经验作为 RECORD 示例，明确正式规则/未验证思路边界。若只能用文档走查，标明静态验证，不故意制造生产故障，不声称实机通过。 |

0005 DoD：S1 与 S4 必须实际完成，S2/S3 的当前会话能力和实际协作须有证据，S5 至少静态方法走查及已有真实异常证据；无法安全完成的跨账号、离线初始化、真实 Agent 外部 Shell 请求通道及长期连续三任务验收标记未验证，保留至对应 Shell 集成/0018 或获准专项，不宣称产品整体 A01–A15 完成。S2/S3 当前会话真实能力若失败则报告首个阻塞，不伪造通过。纯文档变更按 QUALITY.md 核查影响范围，无新增 Rust 测试，不以无关 cargo test 数量代替实际 Skill 验收。最终由 GPT 终审并在用户已授权范围合并开发分支，Muse 同步及实测；无需重启生产服务。


## 3.8 BRIDGE-2-0017 / 0215 弹性协作方法级设计（2026-12-26，GPT 冻结）

### 3.8.1 已确认依据、当前基线和最小交付

以 e801614b763aef072dbfbb1975fa91cf02034d03（0011 PR21）为代码基线；沿用本文件 §3.1–3.7、最终设计基线 §2/§3/§11、TASK-MANAGEMENT.md §3/§7、F01 自检、F02 最新通信裁决、AGENTS.md 与 QUALITY.md。0005 PR19 完整 Skill 已合并，0011 已交付 SQLite/真实 REST；Muse 用户侧报告真实项目18项（Completed14/Pending4）与 API 一致，本设计不独立声称已复验运行数据。GPT 已核查此 SHA 的 backend/src/api.rs 实际注册路由与 factory.rs::update 的 revision CAS / 可空字段更新；任务角色承接可复用 assignee、blocker、branch、prNumber、resolutionNote，无须新表或新 API。

本任务只扩充既有 **skills/bridge/SKILL.md** 的 NEXT、EXECUTE/REVIEW、REFRESH、RECORD/RECOVER，明确弹性协作方法，并将该 Skill 里“0011 尚未实现”过时说明更新为实际可用的任务 API。保留完整 Skill 的八项行为契约、通信原协议及提交五项自检；不另建协作 Skill，不改 Rust/Web、数据库 schema、配置、PM/NATS/Heartbeat、任务状态或 sender，不新增协作引擎、锁/租约、角色/在线状态表、审批流程、任务调度器、自动接管、能力探测定时器、第二级编号、日志/状态文件。无需重启 Bridge。单 GPT + 单 Muse、单条研发主线；“弹性”是工作安排、已有授权内角色协助、任务内容与负责人调整，不是多 Agent 并行，也不是平台替代人的授权决策。

### 3.8.2 原子任务接口的真实使用（复用0011）

- 本机已获授权的 Agent 从可信配置获取 API 地址（默认 loopback 127.0.0.1:18765，实际端口按配置）、既有受权 Bearer 凭据，先 GET /api/v1/projects 核对项目 ID/root，GET /api/v1/tasks?projectId=... 获取真实列表，GET /api/v1/tasks/{id} 取完整任务/检查/revision。GPT 无 Mac loopback 访问能力时用现有 SEND 安排 Muse 执行读取/更新并回传精简真实证据，不能声称已直接操作或让用户反复执行已有工具。不得把 token、完整环境或私有路径写进通信帧/PR/Memory；请求只发往实际已确认的本地 API。不新增 curl 包装 CLI、MCP 或 shell 通道。
- 仅在已有授权内更新实际字段：PATCH /api/v1/tasks/{id}，体为 {revision,patch:{assignee?,blocker?,branch?,prNumber?,resolutionNote?,priority?,milestoneId?,status?,...}}；只传确需修改的字段，null 清除可空字段；四态 Pending/InProgress/Completed/Cancelled 不新增 waiting/handed_over。调整 DoR/DoD 使用 PATCH /api/v1/tasks/{id}/checks，体为 {revision,changes:[{op:"upsert",id,kind?,text?,result?,evidence?} 或 {op:"remove",id}]}；变化定义的旧 PASS 不再有效。任务改负责人与状态没有自动关联；合法任务调整不得重派编号/重登记。
- 每次写入以最新 GET revision 为依据、200 后回读该 ID 的实际字段与新 revision；409 先重新 GET 核对实际变化和他人写入，不覆盖/盲重试。503/请求超时回执不明先查询事实，同一写意图若已生效即结束，尚不明时报告真实阻塞，不造第二任务或直接改 SQLite。POST /api/v1/tasks 使用 {projectId,tasks:[{id,title,...}]} 仅在确需新增独立目标的授权场景；本轮协作不重登记已有18项。GET /api/v1/projects/{id}/task-metrics 用于真实总量核对，不能代表是否具备独立验收条件。
- assignee 表示当前任务推进负责人，非永久 Agent 身份/独占锁、权限授予或消息路由。blocker 表示真实业务/能力阻塞，不是新状态。resolutionNote 可记录必要调整原因和已有 PR/commit 证据；实际详尽资料仍在原有任务 PR / 正式设计文档，不增加交接包。可复用已有状态字段，不另做任务绑定；不把 revision 当分配编号。任务 API 失败不影响已有通信；通信故障也不阻止获授权的独立任务查询。

### 3.8.3 方法契约（Agent 行为，不是新增程序函数）

| 方法 / 触发 | 输入 → 行为与调用顺序 → 输出 / 异常 |
|---|---|
| ASSESS_CAPABILITY（REFRESH、真实故障、用户调整） | 输入当前真实任务、冻结设计、实际分支/PR/HEAD、项目角色、最近真实工具/通信证据。复用 INIT/REFRESH/VERIFY 先查真实状态；区分 Agent 不可用、单个工具不可用、通信 Unknown、单一任务技术阻塞、设计缺失及明确用户裁决。以实际权限和能力判定可独立继续的部分，不能以未回复、客户端存活、ACK 或超时推测 Agent 已退出/任务已停。输出可执行下一动作或单一真实阻塞（任务/当前动作/原因/需要谁）；没有可靠信息则保留未知，不擅自迁移任务/权限。 |
| CONTINUE_ALONE（另一方不可用或授权内临时角色调整） | 当前 Agent 在已确认冻结设计、明确授权、真实可用工具范围内继续有价值的工作；GPT 可推进已授权的设计、源代码/PR 审查、可行性验证等，不能假称 Mac shell、独立测试已完成；Muse 可推进已冻结设计的编码、测试或已有授权的本机验证，不能在 GPT 不可用时自行创建/冻结新设计或自签最终验收。可选可独立完成的下一已授权任务，优先单主线；同一任务疑似仍有人执行或 worktree 归属不清时先做只读工作，不能同时写同一分支/工作区。如果用户明确授权角色接管，依实际权限与手段执行，仍必须遵守设计先行及独立验收红线。输出可核实的进展、仍需独立验收的事实或唯一真正阻塞；允许暂停该部分，不因对方离线停摆所有可行工作。 |
| PREPARE_HANDOFF（真实无法推进、角色变更、或项目约定的返修升级） | 先 REFRESH：GET 当前任务/revision、读取真实 PR、冻结设计路径/SHA、分支、本地/远端提交、测试及实机证据，说明未提交工作/正在运行操作及安全结束情况。主动交接方停止本任务的新代码操作、等待在途操作安全结束，已有修改按授权提交到同一任务分支/PR或明确保留位置，禁止 stash/reset/force-push 丢失他人工作；无仓库权限就只提供实际证据。交接内容：正式任务 ID、当前 revision、冻结设计 SHA、当前分支/PR/HEAD、已完成证据/未完成项、真实阻塞、明确下一动作及拟接手者。SEND 正常通信优先，使用短正文和 GitHub 引用；Unknown 不重发、未经接收方确认不得称交接成功。原执行者失联时不能构造它的确认；由获授权 Agent/用户根据现有证据指定安全范围并避免并发修改。 |
| ACCEPT_HANDOFF（接收方确认接管） | 接收方核对项目/权限/冻结设计/任务 ID/最新 GET revision/分支 PR HEAD 与实际工作区；判断原操作是否停止，是否确能完成下一动作。若任务已被他人推进、已完成或版本已变，先 REFRESH，更新计划而非盲接原指令；未推送内容、未结束发送/进程等影响安全时只接安全的独立部分或报告阻塞。确认接管后，由具备既有任务写权限的一方执行一次 PATCH assignee（必要时真实 blocker/resolutionNote；branch/prNumber 仅事实已变时修改），保留 status、完成时间、DoR/DoD 与其余字段；回读 revision/owner 后发短实际确认（不是 NATS ACK）。开始指定下一动作，不创建新的任务/PR 来中转。原任务本已允许两轮返修升级时，按 AGENTS.md 和用户最新角色裁决由 GPT 集中技术裁决；接手具体编码须在其既有授权与工具能力内，Muse 后续独立测试；通用 Skill 不硬编码轮数/人名，也不要求例行工作反复审批。 |
| ADJUST_WORK（用户调整优先级、负责人、范围或遇真实依赖） | 复用 NEXT 与实际 Task API；先读取影响任务、真实依赖和当前工作已提交证据，用户调整优先。允许更新 priority/assignee/milestoneId/description 等，合并取消原任务并说明目标 ID，拆分确有独立目标才 create；保留既有 ID/历史完成记录，变更 DoD 通过 checks 显式更新，旧证据不复用。重大目标、设计变更或权限扩展必须先用户裁决、GPT 方法级设计冻结；普通按现有 DoR/DoD 调整由 Agent 自主执行。不要自动退回状态、重新登记、级联、阻断通信；一次真实任务调整不等于自动抢占正在发生的安全操作。输出新的可执行优先顺序和实际更新回执。 |
| RESUME_TEAM（通信/工具恢复、原执行者重新出现） | 双方各先 REFRESH，核对 Task API 实际 assignee/revision、PR 是否已合并、HEAD、最新设计、测试/部署结果；采用最新权威状态，丢弃旧计划中已完成动作。没有授权的并行写即停手，不重复派发、测试、重发 Unknown 或恢复原过时分支。若临时接手仍在执行，原执行者仅在双方确认安全交回后才按 PREPARE_HANDOFF/ACCEPT_HANDOFF 显式调整；默认不因恢复在线自动换回负责人。输出共享当前任务、实际下一动作、需补交的独立验收（如有）；仅在既有授权下继续。 |
| VERIFY_INDEPENDENCE（实现、验收或接管结束） | 对照 EXECUTE/REVIEW 五项自检及当前冻结 DoD、实际 PR HEAD。区分实现者自测、独立 Agent 测试、GPT 源码裁决、合并、部署、真实生产验收；不可用独立角色不以自审填充。必要独立验收尚缺则保留 InProgress（若已完成子项可如实更新检查项），blocker 写明具体待谁/待何证据；不要新建审批或结项状态。只有授权的独立验收/必要裁决与 DoD 事实达成，才更新真实 Completed 并回读；合入开发分支不等同完成生产验证。依 NEXT 推进下一可行任务，不通过修改 DoD 降低质量或消除真实阻塞。 |

### 3.8.4 决策边界与典型路径

- 正常 GPT 设计冻结→Muse 实施及反馈→GPT 审查/裁决→Muse 独立实测/部署，已有承接权限照旧；并非每次正常评审都需要改 assignee，两者可以在单主线上按角色协作。只有实际推进责任发生转移才 PATCH 负责人。默认角色不是程序门禁，也不把任一 Agent 的不可用设成全局阻塞。
- 通信异常：Agent 先核实可见事实，沿已有 SEND 备援（已授权相关 PR 的去重报告），不以 Unknown 猜测对方拒绝或退出；底层局部故障由 F02 已有恢复机制处理，不自动重启、不清账本、不绕过发送确认。无自动探测、自动转派、自动重试业务工作之代码。
- GPT 暂不可用：Muse 继续获准且已有冻结设计的真实实现/测试或保留成果等待必要裁决；无设计不得重复原任务或自行设计。Muse 暂不可用：GPT 继续设计、源审查/可行性验证及其他实际可办工作；没有本地能力就明确 Mac 验收待 Muse，不能用远程读文件冒充实机。双方可单独推进不同可行工作，但共享分支写操作仍只一个实际执行者，避免共享工作区冲突。
- 角色恢复并非新初始化：用 REFRESH 校准，一个明确接手方、一个已知真实 worktree/PR/HEAD；接管确认和责任变更不影响现有通信与任务状态。需要切换项目时重新定位，严禁将其他项目任务/权限/资料串入当前任务。
- 正式完成的任务历史保留，新缺陷另建目标；原任务尚未完成且设计明确时沿原 PR 集中返修。平台不增加返修计数、审批/结项门禁，具体规则由项目与最新用户裁决决定。

### 3.8.5 实施和验收（既有 Skill 一个文件、最多5组）

Muse 修改 skills/bridge/SKILL.md：更新 Roles/VERIFY 中过时 0011 说明与 §3.8.2 真实 API 契约，将 ASSESS_CAPABILITY/CONTINUE_ALONE、PREPARE_HANDOFF/ACCEPT_HANDOFF、ADJUST_WORK/RESUME_TEAM、VERIFY_INDEPENDENCE 植入既有 REFRESH/NEXT/EXECUTE-REVIEW/RECORD-RECOVER，保留既有 SEND 和五项自检。不将上述方法变成新 Rust 函数、新 Skill 或新项目脚本；不要复制整个设计文档。保留产品通用角色措辞与 Bridge 自身项目的已确认默认分工。在正式引用指向本节；不硬编码当前任务数量、PID、token、分支 HEAD 或临时机器路径于通用 Skill。

| 组 | 真实可观察的通过标准 |
|---|---|
| E01 静态契约与现有 API 可用性 | 实现 PR diff 仅既有 SKILL.md，逐项对照七种方法及 §3.8.2 实际路由、四态、授权、Unknown、安全边界；Muse 使用实际已授权本机任务 API GET 项目、一个本任务或实际可用任务，回传真实 ID/revision/assignee/状态（不传凭据）；GPT 核对远端源码与证据。无新模块/旧 TASKS.json。 |
| E02 实际任务交接 | 以本任务正常设计冻结→Muse 实施→GPT 审查作为真实协作证据；选择已授权的非破坏性责任调整，在隔离测试项目或确实需要交接的真实任务上验证 PREPARE/ACCEPT：GET revision、明确接管者及原操作结束、PATCH assignee、回读 revision、其他字段保持，陈旧 revision 的并发变更不能覆盖。无须为了测试临时篡改18项真实任务或创建真实无用任务；隔离数据单列，不当作真实项目任务交付。 |
| E03 单 Agent 继续与异常 | 对照已有真实通信/工具故障证据，验证一方不可用时仍可进行授权内的源码读取/设计或冻结项编码/本机验证、缺能力如实报告而不假独立验收。可用安全、明确说明的角色暂不可用演练，不关闭实际客户端/服务、不故意断开生产通信、不发重复消息；如果未真遇离线，明确为场景演练，不声称已真实离线恢复。 |
| E04 动态调整与恢复 | 在获准的实际任务调整或隔离任务 API 上，复用 PATCH priority/assignee/milestoneId 或真实 checks 变更并读回，保证任务 ID 不变、状态不自动回退、无其他任务级联；模拟旧计划恢复的 REFRESH 先读真实现状、不得重派/重复登记。明确区分实际 API 证据和 Agent 行为演练。 |
| E05 完成与独立性 | Muse 按冻结设计提交本任务独立 PR、五项自检；GPT 审查实际 diff/HEAD 做独立裁决；PASS 后合入 bridge2.0 并回读 SHA，Muse 同步并在实际 Agent 中读取执行更新的 Skill、回报现实任务状态。若缺独立角色或实机证据不得假 Completed；三个真实任务无人工催办、真实离线/跨账号、长期运行保留 0018 端到端验收。 |

0017 DoD：E01/E02 的实际 API 与真实任务协作、E05 的实际交付必须有证据；E03/E04 至少有实际已知异常证据及可安全演练，无法安全执行真实离线明确列为后续验证，不伪造完成。本任务是文档实现，不新增 Rust 测试或用无关 cargo test 数字冒充行为证明；按 QUALITY.md 核查影响范围。项目角色、授权及范围冲突由 GPT/Murphy 裁决。采用上述现有接口字段/最小交接信息作为本轮落实细节，不引入额外架构变更。


## 3.9 BRIDGE-2-0018 自我研发与切换验收 — 方法级验收规格（2026-12-27，GPT）

### 3.9.1 基线与开工条件

复用 §3.5 已确认 A01–A15（至少三个真实任务连续自主交付）、§3.7–3.8、F01 §14、F02 最新通信容错和催办不重放裁决、DIGITAL-FACTORY §9、TASK-MANAGEMENT §7、ARCHITECTURE §5、DESIGN-BASELINE §9–10、verification/FEASIBILITY.md V01–V08/R01/R02 与生命周期待验收项、QUALITY.md。设计整理基线 8ada98584994a9740ce75af03bf4cb4545f4d134；0016 PR27 仍 OPEN，HEAD e9dc40a，已识别四组返修项；此规格冻结的是验收口径，不是已通过的候选版本。Executor 无结果落盘、Muse 报告设备文件通道正常、claim/执行/退出码尚无可读证据；不把故障归因于某具体实现，不重复提交不确定请求。实际启动0018须在0016终审PASS、已合入并完成实机验收、Executor恢复后，重新回读唯一开发分支 HEAD、实际本机版本、三服务身份和真实任务状态。此前 reported Completed16/18，非独立实机复验，不提前认定17/18。禁止重开已完成任务或写入伪造任务状态。

这是最终集成/切换验收，不新增产品服务、任务流程、验收引擎或平行业务模块。当前运行中的2.0已实际用于研发，但这不自动意味着整个里程碑通过。遇缺口记录实际首个失败点，按已有任务/方法与项目授权修复；必要独立 PR 经 GPT 方法级设计补充冻结、Muse 实施、独立终审、合并再复验。不得因验收新增自动调度、备用发送实例或 1.0 改动。原有候选部署细节仅在实际验证后冻结，不强行改用未验证 launchd；统一 CLI 的真实能力仍须核查。

### 3.9.2 五组验收方法（操作步骤，不新增运行时函数）

| 方法 | 输入 → 执行 → 真实通过条件 / 异常 |
|---|---|
| VERIFY_BASELINE_AND_TOOLS (M01) | GPT/Muse 各 REFRESH，对照真实 0016 合并 SHA、当地 checkout、运行 binary/构建版本、配置和 PID/监听归属，核实 NATS JetStream、唯一2.0 Backend、Web、1.0 PM未向同会话发送、实际 API/SQLite 数量一致；保留 2.0 配置、NATS/SQLite/投递状态的既有支持备份路径，核对可回退版本和启动环境，不暴露密钥。R02：区分 Muse 外部设备 Executor 与 2.0 Shell 模块，使用正式 Agent 请求入口实际生成唯一请求（pwd→git/node/cargo 等按需），核对请求身份/项目 root、claim/进程、实际退出码、返回 stdout/stderr 与同一 request_id 结果；有读写路径故障则定位第一个有证据断点。2.0 Shell 必须证明入口→现有 executor::agent_run→Factory::project→run_in→真实执行/结果返回，不以本机直接 shell、隔离单测或外部 Executor 成功冒充产品端到端；检查白名单、超时进程清理及未知不重执行。若源码缺真实生产接线，以已有设计最小专项修复并独立验收，非重新设计。不能验证则记录真实阻塞，不计PASS。 |
| VERIFY_COMMUNICATION_RECOVERY (M02) | 在候选生产2.0单实例下，通过 GPT/Muse 实际合法唯一帧双向连续发送，核对真实接收会话、发送/确认、消息标识与 NATS ACK，不能用手动转发或单元测试替代。受控隔离环境验证目标方向空队列不阻塞另一方向、Lagged继续、网络断开恢复、重启后 Unknown 只对账/隔离、终态补ACK不重发，双向FIFO和无重复/无丢失，禁止向生产重复发送测试消息。催办按 F02 现有条件与30秒计时，合法回复或普通活动重置计时，积压/Unknown/关闭/草稿占用时不发；隔离制造跨多个周期的阻塞并恢复，过期触发零补发、每目标至多一次当前有效候选（无上限不等于突发重放），新完整间隔后才可再次催办，正常消息“继续”不按催办丢弃。再在真实会话观察正常催办与回复停止、持续双向；比较实际发送时间和客户端显示，区分延迟显示与实际重放。不得把2026-12-26约32条集中到达报告当已查实根因；若复现，优先修现有方法，不新建催办队列或清账。 |
| VERIFY_AUTONOMOUS_DELIVERY (M03) | 按 §3.5 A01–A15，真实项目已有任务和正式 DoR/DoD，选择三个独立且确有实际交付目标的任务；只在需要新目标时经既有授权注册，禁止重复登记已完成任务、凭空拆分/编造任务卡使数量够三。已完成的真实历史任务仅当可证明同一连续自主指令、候选2.0真实通信、无人工转发催办、独立验收和全部证据时才可作为候选证明；不足则由 GPT 提出真实后续目标，按用户授权推进，当前0018保持InProgress。用户一次连续研发指令后，GPT/Muse 自主设计冻结、实际派发、编码/测试、审查/必要返修、合并/实际交付、DoD更新并回读 API、自动选择下一项；必要独立裁决和权限确认按项目规则，不当催办。三个都必须实际交付，DoD 达成率100%，人工转发0、人工催办0、虚假完成/超授权/确认功能退化0；发生工具异常或任务移交时按 §3.8 实际读状态、保证单写者、独立验收及真实阻塞，禁止自签。仅当实际满足标准才计连续闭环。 |
| VERIFY_RECOVERY_AND_FACTORY (M04) | 用实际项目定位、同一统一 Skill、正式设计及已合并 bridge/KNOWLEDGE.md 验证 GPT、Muse 的 INIT/REFRESH，至少真实新会话/可获授权的账号变更恢复，以实际工具操作、当前任务/HEAD、经验复用及下一动作证明，不能只背诵角色；在无 Bridge 后台或另一Agent不可用的获准安全窗口验证可独立读取 GitHub/本地材料恢复，若无法获准或缺客户端条件明确未验证，不能伪造。控制真实单会话归属，切换前安全处理在途发送，禁止生产双实例。复验弹性协作交接、CAS、项目隔离、知识复用。Web 在真实项目下对照 API、SQLite/运行源：任务块、当前任务/DoR/DoD、CPU/RAM、双巡检/队列与实际事件、近10通信、告警、真实联动电流及统一数字跃动；同值不动、重启/断线恢复不重放、后台暂停、抽屉/选中项目不丢；未有真实数据明确未知。确认独立 Web 停止/恢复不影响 Backend 通信（获准窗口或隔离），不从 Web 写账本或直接操控发送。 |
| VERIFY_LIFECYCLE_AND_RELEASE (M05) | 先隔离无自动发送环境核查三进程 NATS→Backend→Web 启动、反序安全停止，实际 CLI start/stop/restart/status/version 无参数幂等、PID/端口身份、失败明确、受控取消、NATS 数据/SQLite/投递状态保留；若当前 CLI 只管 Backend 或配置无法稳定启动，按既定三进程生命周期设计最小修复并单独验证，不以临时命令或任意 kill 模拟完整CLI。实际 Mac 切换/回退须用已确认版本和明确授权时段：记录生产唯一实例、配置与状态路径、运行版本及备份回读，先确认安全停止旧发送者，再启动唯一候选；保留旧稳定版本及数据，不删除状态，不触及1.0；异常按预定回退步骤停止候选，再恢复已验证2.0稳定版本，确认双向/任务/系统恢复。发布全量 cargo test/必要质量与 Web typecheck/build/真实运行、5项自检按 QUALITY；至少30分钟和4小时风险检查、最终24h连续运行记录（基于同一候选版本、实际时钟，重大修复或版本改变对应验收重做；不得把先前不同版本长跑时长拼接）。24h无业务停摆、重复发送/过期催办重放、无周期整页刷新、无持续异常内存增长；实际消息对账、API/页面数据一致、授权和持久化安全。完成本组及M01–M04后 GPT 独立裁决，按权限完成0018任务并回读；只有真实里程碑通过并经授权才打2.0稳定Tag（不改main、不删除旧1.0 tag）。 |

### 3.9.3 证据与裁决

每组只保留最小真实证据：候选精确 commit、运行版本/进程身份/数据范围、具体动作、实际退出码/响应/会话匹配/截图（必要）、结果与差异、未验证项；证据放现有任务 PR/正式记录或真实任务检查项，不造新的固定验收包，不把密钥/私有路径/全文聊天放公开仓库。优先复用同版本有效证据及已有测试（单任务新增最多5有效组，模块/工程按 QUALITY 原阈值治理，不删必要用例）；实际24h与真实跨会话验收单列，不以测试数替代。不为了测试反复停生产、删数据或发送相同正文。任何必过项缺实际证据均保持未完成（或显示经用户明确裁决的未验证限制），不能为了18/18调整 DoD、覆盖状态或提前称第一里程碑完成。若0016仍受阻，只做本规格准备，不派发0018生产验收或修改PR27；Executor/返修恢复后优先收尾0016。



### 3.9.4 启动基线复核与 M02 催办积压专项操作冻结（2026-12-27）

**沿用已冻结 §3.9.1–3.9.3 和 F02 最后一节，不重复设计。** 原设计合并 SHA bdeac5112f9f1bbc7c25bed235193a73a24298eb（PR28）。本次实际回读 PR27 已 MERGED，开发分支与 697433d407652451425708f440488f53ca203c81 一致；Muse 报告合并后 lib42 + acceptance7 全过，0016 完成。17/18 为当前研发报告，M01 回读实际任务 API/SQLite、Mac 部署版本、Executor 本次结果回执及唯一发送者后确认；未回读不能称全部运行验收已通过。此版本为0018起始代码基线；后续仅在真实失败时针对已有实现补最小修复设计、单独 PR，合并后更新候选版本和受影响验收。无需重新实现0018产品模块。

**M02 方法对应关系（实读上述基线 backend/src/runtime.rs、patrol.rs、nudge.rs）：**
- Runtime::run_ticks：两个方向独立订阅 Heartbeat；每方向先 drain deliver_one，只有 Idle 才进入 maybe_nudge。验证 burst/Lagged 不产生补执行的历史催办；不用另起计时器、消费者或发送者。
- Runtime::maybe_nudge：核对 BRIDGE_PM_NUDGE、nudge_eligible、Channel::consumer_info 后重新读取 Snapshot；复用 Snapshot::fresh/observe、nudge::should_nudge 的真实30秒条件、last_nudge_ms；持久化唯一 nudge:target:timestamp 意图后调用 send_bounded，催办不进正常 Channel。正常积压/查询失败、无效或过期快照、活动不足30秒、待回复对象解除、关闭、Unknown/未结束实际发送均阻止新催办；以现有原生安全门禁判断忙碌/草稿。已开始的发送不因本次测试撤销真实对账。
- Runtime::nudge_intent_blocking / send_bounded / commit：未结束 handle 保留同目标单发送约束；已持久化 Attempting/Unknown 使用原 before+有效新快照确认，过期且原实际发送结束后 Parked，绝不再 send 同一 id；保留其他方向独立推进。正常 deliver_one、Channel FIFO 和合法同文“继续”不参与催办合并或删除。
- Telemetry::record/recent_upsert/recent_state 与 snapshot API：取 nudge_attempt/nudge_delivered、correlationId、target、atMs、最终 reason，结合真实原生发送结果和客户端实际收到记录。事件环最多128、近10内存记录不能当全历史，按 epoch/cursor 及时在验收现场采集必要元数据；若 gap/重启/日志丢失导致无法判定全部实际发送次数，标 inconclusive 并安全重验，不用计数差推断未观察的内容。禁止持久化完整历史正文或把原生未确认结果计为 Delivered。

| M02 子场景（同一组，不新增独立验收引擎） | 执行与明确 PASS 判据 |
|---|---|
| N01 多周期阻塞恢复 | 隔离 NATS、状态文件、任务库、端口及会话/受控 Adapter；保持现有30秒阈值和真实 Heartbeat，记录初始 epoch/方向/已送达待回复对象/last activity/consumer pending 和 ackPending。制造至少跨3个催办周期（≥90秒）的目标方向阻塞/Lagged（不阻塞另一方向），随后解除。阻塞期无安全新实际写入；恢复时观测只允许每目标零次或一次符合当前条件的新催办，历史错过的触发零补发。若仍待回复且满足全部条件，应在后续有效巡检机会出现一次，不能以永远不发冒充通过。随后下一条实际催办必须满足上一条实际催办后的完整30秒间隔以及当前有效条件；用真实发送/接收时间核实，无4秒内集中重放。同一方向多次正常业务发送不混入催办统计。 |
| N02 过期条件与不误伤业务 | 在阻塞期间分别执行合法回复、普通对话活动重置、模式关闭、真实正常待发/ackPending、consumer_info不可得、快照过期及 Unknown/未结束 handle 场景（分阶段复用隔离环境）；恢复时只按最新事实判断，条件不满足时新催办发送0次。普通活动后满30秒且仍待回复才允许新催办；合法回复解除对象后无催办。Unknown 使用唯一原意图对账，零盲重发，过期安全隔离后同方向继续；另一方向始终可推进。插入两条合法独立通信帧（正文相同“继续”，用不同真实消息ID/sequence区分），应均按正常 FIFO 消费、精确确认或按真实容错状态处置，不能被催办过滤。 |
| N03 重启与实机对账 | 在隔离环境保留状态并正常停止/启动候选一次，验证 cold start 不追补错过周期，未确认旧意图只对账/隔离；新合法通信恢复后才建立新催办对象。真实单 GPT/Muse 现场用唯一正文两方向互验，在自然待回复期间观察一次30秒正常催办、合法回复后至少跨2个完整催办周期无新增催办。对照原生实际调用开始/返回和会话实际接收，区分发送突发与客户端延迟显示；2026-12-26 约32条/4秒的报告不是已确认根因。现场不得为复现制造32条生产消息、清账本或停止正在工作的一方；隔离复现失败仍需真实自然观察及说明限制。 |

N01–N03 与 M02 其他通信检查共同必过。以候选精确 SHA、方向、实际时钟、epoch、事件 cursor、唯一 nudge id、正常 stream seq、实际发送/回执/接收时间和结果对账，报告阻塞期间尝试数、恢复窗口实际尝试/确认/接收数、最短相邻催办间隔、回复后新增数、正常双向结果。区分 Attempt、Delivered、Unknown/Parked、客户端显示和真实任务推进；任何未知不能算 PASS。测试复用现有自动化，按 QUALITY 数量阈值，不新增独立服务或脚本体系，不用人为缩短30秒的测试冒充实际时长。

**执行次序与出口**：M01 先确认真实端到端工具能力和当前运行版本；M02 安全隔离与自然现场验收，M03 三个真实任务连续交付（历史证据符合 §3.9.2 才复用，缺则报告所需真实任务/授权，不虚构），M04 跨会话、知识、Web 真实验证；M05 CLI 生命周期/回退及候选版本24h连续运行。可在同一候选的安全观测窗口并行收集证据，不影响单主线写入；不得拼接不同候选的时长。涉及实际停服、生产切换/回退、账号切换或发布 Tag 仅按已有明确授权/获准窗口执行。GPT 终审所有必须条件后才裁决0018 Completed/18项全部完成；未经授权不合 main、不打发布 Tag、不改变 1.0。 


### 3.9.5 M05 CLI 生命周期缺陷修复 — 方法级冻结（2026-12-27，GPT）

**依据与范围。** 代码基线 19b374a0026c4c20ed0aeced2c89c8aadfb8d7af（PR29），复用 ARCHITECTURE §5.6、DESIGN-BASELINE、FEASIBILITY V06 和 §3.9.2 M05 的三独立进程、统一 CLI、固定安装路径、原生重连、身份核查、优雅停止、数据保护原则。Muse 现场 PID14279 Backend 正常运行而 `bridge status` 返回 stopped；确认无 bridge.pid，running 首个失败为读文件。源码核查：backend/src/bin/bridge.rs 的 running 只读 data_dir/bridge.pid 并 owned（ps command 字符串等于 CLI 相邻 binary），所有失败折成 None；status/stop 均错误将无登记解释为已停止；start 只 spawn Backend，继承调用者环境、不从已知统一配置构造运行方式；NATS/Web 根本未纳入。M05 未通过。01:20 已启动原版本长期观测，继续保留证据，不将它计入修复版本24h。先做隔离实现与验收，生产切换仍需明确授权。不要手工补 PID、重启生产或改 1.0/main。

**交付范围：** 仅复用 backend/src/config.rs、backend/src/bin/bridge.rs 和必要的 backend/src/main.rs 配置读取/现有停止边界，测试放既有验收位置。独立实现 PR；不增常驻 Supervisor、Watchdog、调度器、数据库、后台定时器、通用服务管理平台；不引入未经实测的 launchd 依赖（V06 为候选）。保留生产 `BRIDGE_RUNTIME=1` 固定 /tmp/bridge2.lock，不可改为可配置、不 unlink/绕过运行中锁。CLI 仍非驻留；手工启动的服务不自动接管。NATS/Web/Backend 真实命令由 CLI 分别管理，按既有三进程规范不再由用户记忆参数。暂不增加 CLI 子服务开关、设置页或额外命令。

#### 方法契约（以现有函数为主，必要辅助方法仅限本 CLI）

| 位置/方法 | 输入 → 处理 → 输出/失败边界 |
|---|---|
| Config::load/defaults / CLI、Backend main | 保持现有 data_dir、api_port、web_port、nats_url、heartbeat_secs、兼容既有 TOML；统一实际选择规则：显式 BRIDGE_CONFIG 优先，否则 HOME 下既有 data_dir 默认位置 .bridge-2.0/bridge.toml（现有文件优先，无文件只用于基础/读取默认值）；显式文件不存在或不可读必须返回错误，禁止静默切另一套数据。CLI start 所需新增部署字段集中于同一 TOML 的可选 `[services]` 小节，不另建配置体系：nats_bin、nats_store_dir、node_bin、web_dir、state_file、runtime_enabled、nudge_enabled、ax_bin_dir、gpt_bundle_id、muse_cli_cmd、muse_session_id、pm_pause_file、api_token_file（路径字段绝对，既有明确环境变量可用于开发兼容覆盖；若显式环境与已登记运行实例不同，不当成同一实例）。服务所有路径/现有数据位置、工具和已启用模式先由 Muse 只读核实真实运行参数；不填猜测值、不迁移数据目录、不删除旧数据。start 缺部署必要值/配置有误则明确失败，不能默认关掉生产通信却报告启动正常。token 只读经授权现有本机凭据/权限受限的独立文件（api_token_file），不入 TOML 正文、PR、日志、命令参数、浏览器；兼容已有 BRIDGE_API_TOKEN 环境以便隔离测试。生产配置保存在本机，不提交具体路径、账号或凭据。 |
| pid_file / alive / owned / running（替换 Option） | 由原 bridge.pid 扩展为每进程一个同目录最小身份记录：bridge.pid（Backend）、nats.pid、web.pid，记录 pid、实际可执行绝对路径、OS 进程启动时间身份、服务角色、绑定端口；记录仅运行事实，不存密钥、全文环境、命令正文。复用已有 sysinfo 或真实 Mac 原生身份查询及监听归属查询，避免 ps command 全字符串相等；验证进程启动身份+实际 exe+预期进程/监听归属，不能只靠 PID、名称、端口或 HTTP200。严格解析，旧纯数字 PID 无完整身份仅作现场提示、不作为授权 kill 依据。Running=已登记且身份吻合（另列 readiness）；Stopped=有充分证据无相关活动进程/监听/持有的生产锁；Unmanaged=无可信记录但存在指定服务监听或运行锁/可验证冲突；Unknown=身份不符、无法核查、记录损坏、权限错误等（确认记录对应进程已退出且无冲突才可 Stopped）。没有记录并非 stopped；不凭任意活进程推断归属。读取状态不写入/删除记录、不启动/终止进程。生产锁检查只非阻塞短探测既有锁并立即释放，不截断、不删除；锁存在文件但未持有不等于 running。非发送隔离模式遵从现有 BRIDGE_LOCK_FILE 配置。 |
| status(c) | 逐一回报 NATS、Backend、Web 的真实状态、PID（可证实才显示）、端口/就绪与明确原因；所有身份/就绪正常才整体 running；存在 Unmanaged/Unknown 或部分服务失效则整体 degraded/unknown，不用 HTTP200 冒充三进程健康。现有 PID14279 若缺登记且真实锁/监听存在必须显示 unmanaged，不补造记录；status 对现场只读。 |
| start(c) | 先校验完整配置、绝对路径/构建产物和端口、身份、数据路径与运行模式；以 data_dir 下非驻留 CLI 命令互斥锁串行 start/stop/restart（与生产 sender 锁完全不同，仅命令执行期间持有；status 只读）。逐项分类：Running 且真实 readiness 正常复用；Unmanaged/Unknown/端口冲突拒绝，不抢占、不 kill；三项冲突预检在启动任何子进程之前完成。Stopped 才按顺序启动：NATS 使用核实 nats-server 绝对路径，JetStream 开启、loopback 监听、nats_url 本机端口、原 nats_store_dir（拒绝不支持的外部 URL 管理，不偷偷启动新存储）；Backend 复用 CLI 相邻绝对 bridge-backend 和同一 BRIDGE_CONFIG；Web 使用核实 node_bin 直接执行 web_dir/node_modules/next/dist/bin/next 的 start -H 127.0.0.1 -p web_port，cwd=web_dir，使用原 production build，避免 npm 包装 PID 与监听子进程不一致。不自动编译、不启 dev/mock。三子进程明确 cwd、stdin null、独立进程组、stdout/stderr 受控日志；不依赖当前目录/终端。每个子进程 spawn 后核实 OS 身份并原子保存记录；NATS 实际 JetStream 可用、Backend 对应服务的带 token snapshot 成功且 PID 匹配、Web loopback /factory 与代理真实可访问（无发送副作用）后才进入下一步；有界等待/失败报告，不打印 token。已有 Running 未就绪报告 degraded，不把它当已停止。 |
| start 中已有 Command 环境构造 | 仅对 Backend 映射已核实运行环境：BRIDGE_CONFIG（同一绝对文件）、BRIDGE_RUNTIME=0/1、BRIDGE_PM_NUDGE=0/1、BRIDGE_STATE_FILE（原权威投递状态文件）、BRIDGE_AX_BIN_DIR、BRIDGE_GPT_BUNDLE_ID、BRIDGE_MUSE_CLI_CMD、BRIDGE_MUSE_CLI_SESSION_ID、PM_PAUSE_FILE、BRIDGE_API_TOKEN；发送启用时路径/真实会话标识/合法 pause 文件必需，由原 Adapter/Worker 再校验，不放松门禁，保留已核实 HOME/PATH/TCC 实际会话所需环境。Web 只注入其所需 BRIDGE_API_TOKEN、BRIDGE_API_PORT；NATS 不注入 Agent/token。禁止 NEXT_PUBLIC、记录环境转储、将密钥放 argv。独立新隔离场景可显式关闭 Runtime 并使用现有 BRIDGE_LOCK_FILE；同一次启动的三服务必须共享正确配置和端口。 |
| 启动失败回滚（复用 stop 的安全身份判定） | 仅按反序停止本次已经启动且身份仍验证通过的子进程；绝不停止本次前已 Running 或未知服务。记录失败阶段及残余真实状态；状态记录写失败需安全撤销刚 spawn 的确切子进程并等待退出，不能遗留自动发送者。运行状态不因失败删除，NATS/SQLite/投递状态文件均不清理。 |
| stop(c) / restart(c) | 预检三进程身份，存在 Unmanaged/Unknown 则拒绝整体控制并说明原因（包括 PID 缺失的14279）；不删除未知记录、不对未知 PID signal。只向身份再次验证一致的所属进程发 SIGTERM，Web→Backend→NATS；等待实际退出（Backend 等待覆盖现有 graceful shutdown、API 与 Runtime join 上限，至少65秒有界预算；其余按实际服务停止限时），确认 PID/启动身份及监听释放后才删除对应记录；超时保留记录/状态，停止反序推进，不盲 kill -9、不继续切新版。Stopped 项幂等；restart 在同一 CLI 互斥范围内完整 stop 成功再 start，不销毁任何业务数据。主进程现有 CancellationToken/状态持久化/固定 sender 锁继续生效；若发现取消后可能遗留实际发送者，先提交证据和最小修复裁决，不能用强杀当正常停止。 |
| 既有手工部署向 CLI 管理切换（不是自动接管） | 只读确认现有三服务真实二进制、启动环境、原配置/端口/状态位置、业务数据备份、1.0 未发送、可回退版本；先隔离完成以下验收。等 Murphy 已批准具体切换窗口才按既有经核实的手工停止方式安全退出旧实例（确认锁释放、在途物理发送结束）；随后同配置由候选 CLI 正式 start；失败安全停止新实例并恢复已验证旧2.0版本。禁止为了测试写伪造 PID、自动收编或重启现有生产14279。 |

#### 五组验收（复用现有测试，最多5新增有效组；真实 Mac 实测另列）

| 编号 | 实际可观察通过标准 |
|---|---|
| L01 身份/幂等 | 隔离模式真实 CLI 运行，分别构造缺记录但监听存在、陈旧/错误身份、损坏记录、正确身份、确实停止五类：status 不误报 stopped、未知 stop/restart/start 不产生信号/第二实例/删记录；真实相同 start 两次复用 PID，重复 stop 安全；真实生产14279只读证据可复用但不作为隔离测试通过。并发两个 CLI 生命周期命令不重复启动，生产固定 sender 锁仍拒绝第二发送实例。 |
| L02 三进程完整生命周期 | 隔离独立配置、数据和端口，执行真实 bridge start/status/stop/restart，不带操作附加参数；记录 NATS→Backend→Web readiness/PID与反向停止、失败退出。Web 代理实际200，snapshot实际200，明确 runtime off 与启用差异。不依赖临时手工执行三条启动命令、不改变生产。 |
| L03 配置及持久化 | 从清洁 shell 使用同一配置启动，检查实际环境映射（仅键存在/安全值比对，不回传 token 内容）、选择真实状态路径、JetStream 消息/消费者与任务 SQLite、Runtime 状态在重启后仍在；拒绝无效配置/冲突/未知身份、token不进入Web bundle/日志。正常发布/消费和单实例依原设计，不用生产会话作为隔离 Adapter。 |
| L04 故障与回退 | 隔离故障：Web 启动失败只回滚本次已启服务，原有服务不受影响；NATS 暂不可用 Backend 显式降级、恢复后原生重连；独立 Web 退出不影响 Backend；停止超时不清账不启动重复实例、未知 PID 不杀。实际验证旧版回退操作及状态保持，生产切换必须有用户授权，不用测试 harness 冒充正式 CLI。 |
| L05 发布线 | 独立 PR 实际全量 Rust 测试及 Web 必要回归、五项自检（最终HEAD一致）；GPT审查合并后按明确授权窗口正式管理三进程，复核实际 PID/版本/端口/任务/双向通信、安全停止。旧01:20观测作为旧版本证据保留；候选修复部署后重新开始同一版本24h观测，仍需完成 N01及 §3.9.2 M01–M04 缺证，不提前结项。 |

此规格是原设计范围内实际缺陷修复，不改变通信、任务或催办业务语义。现有运行路径、原状态文件或现场环境无法取证时，Muse先报告首个具体缺项；不能猜测配置或扩大实现。正式实现前把已核实的 Mac 路径/命令（不含隐私、token）与冻结方法对齐；发现具体原生接口不可用则提出最小替代并经 GPT 裁决，不自行新增运维体系。


### 3.9.6 M02 GPT发送中断、残留草稿与巡检恢复 — 方法级冻结（2026-12-27，GPT）

**范围与证据**：Issue #33；代码基线 8411a5ce17c5f1ec73c7f506375fe55b44082957（PR31）。复用 F02 三态、单目标单发送、持久化意图、Unknown 仅对账、30秒隔离、合法通信优先及 §3.9.4，修复当前实际故障而非重新设计。Muse 报告 seq135 code34/echo_missing、seq138 readback_mismatch Parked、patrol code12 持续；用户截图确认正文留在输入框。这些是现场报告，不证明135和138系同一写入、窗口切换一定是触发原因或12一定是忙碌。GPT 已实读 2.0 gpt_adapter.rs、runtime.rs、patrol.rs、telemetry.rs，以及1.0冻结 tag bridge-1.0-final 的原生 sender/AX scanner：前者调用外部 bridge-gpt-send，后者写入后500ms重扫，异常即16退出；34在 Runtime 被归类Wait而可持续等待；独立 reader 的12可表示busy、AX树损坏、Conversation region计数非1或无rows，sender的12与reader的12不得混为一谈。必须复核实际部署 Worker 路径、版本/哈希、对应日志以及 AX 可访问性；未证实原因不得伪造。已有 Parked 记录不回放，不清理现场正文或账本。当前24h观测保留但曾发生通信阻塞，不能计为无故障通过；候选修复部署后重开连续24h，生产切换仍须批准。

**交付边界**：独立实现 PR，修改2.0现有 Adapter/Runtime/Patrol/Telemetry 最小方法。原生 Worker 是有限寿命子进程，不新增常驻服务或独立发送队列；必须修正真正拥有 AXValue/AXPress 的 sender，而非在 Runtime 模拟点击或快捷键。1.0 main/tag/运行二进制/配置不动，不直接在公开2.0仓库复制未获授权的1.0源码。2.0专用 sender 采用现有 native scan FFI 契约（复用经核实的只读 scanner 静态库/本地构建产物），由2.0独立 Rust sender 实现下述方法；保留 bridge-ax 读取，2.0的 BRIDGE_AX_BIN_DIR 指向独立的安装目录，候选 sender 与验证过的 reader 放同目录，旧1.0目录不覆盖。只在 macOS 构建该 sender，复用 scanner 现有 build 产物与 Cocoa/ApplicationServices/CoreFoundation 链接方式，版本/ABI/链接输入固定并记录构建方法，不把机器路径写死。非macOS不启真实AX，现有全量 cargo test 不依赖本机 scanner。编码前在独立环境验证既有 scanner 符号可解析、一次只读扫描与TCC身份；如果实际安装不支持此复用方式或需把私有源码公开，报告证据由GPT裁决，不绕行重写整个AX层、不修改1.0。保持现有 CLI 配置项、固定生产发送锁与部署回滚路径，不增加第二运行实例或新依赖服务。

#### 方法级契约

| 位置/方法 | 输入 → 行为 → 输出及失败边界 |
|---|---|
| GptAdapter::send / run_worker | 仍传原 body、持久化 before；同一 id 只启动一个实际 sender；同一次调用预算沿用22秒 Worker 与现有 send_bounded 上限，禁止无限阻塞或启动第二进程。Worker 请求/成功回执兼容原 send/before、sent/echo_confirmed/ledger_fresh_echo/ledger_echo_proof 字段。非零回执仅传经白名单校验的 stage/reasonCode；绝不记录完整 stdout、草稿、会话标题、原始历史或 token。新增明确无写入的 prewrite 拒绝仍 Failed；写入已尝试/进程超时/退出码丢失或不可信均 Unknown（包括明确未按Send但草稿可能存在），不能按 Failed 重新填写。先按现有 before 只读强对账，再确认或 Unknown；不降低既有 strong echo 条件。 |
| 原生 sender send_message：preflight | 复用 scanner 的 scan/same_window/current_window/set_value/press FFI。验证指定 bundle、唯一实际会话窗口、非空历史、before 为新扫描的合法连续尾部、单 editor、可读空草稿、idle 和 pause 文件；保留同一初始窗口的原生 handle 与会话标识/历史，只在全部成立时调用一次 AXValue。初始草稿非空返回34，绝不把正文碰巧相同等同于Bridge持有的草稿。set_value 返回错误也可能写入，按未知处理，不再次 set_value。 |
| 原生 sender send_message：写后 prepress 复核（就地改造现有发送顺序，最多一个短辅助函数） | AXValue之后在同一活着的原生调用中保留初始 handle、before、期望正文、press_invoked=false。首轮等待500ms；预提交重扫预算最多8秒，自写入尝试起计时，留出原10秒echo及22秒外层预算，不用无限延长。对临时 scan失败、窗口/会话暂时不符、busy、按钮暂未就绪等，等待不超过500ms再读；只扫描原配置 bundle，不抢前台，不向另一个窗口操作。恢复时必须同时验证原进程/窗口身份、同一会话标识、未出现新user turn（可靠连续历史）、可读且完整字节一致的草稿、唯一editor和send按钮、idle、pause文件及当前窗口；紧接AXPress前复查这些关键事实，失效则不得提交。readback读到不同文本（包括清空）、可靠历史改变或疑似用户编辑即停止本次，不写回、不删除、不提交；若扫描本身不可读只能在预算内等。暂停文件失效立即停止。允许临时窗口切换回来后继续原一次提交，而不是重新写入。因AX没有真正事务/CAS，最后复核与press仍存在极小竞态，不宣称能完全消除；不得用抢焦点、键盘Return、自动擦除弥补。 |
| 原生 sender send_message：提交与echo | 只在全部校验通过后先在本进程标记press_invoked=true再调用一次AXPress，即使API返回错误也视为已尝试、绝不再次press；随后只读原窗口的有效echo，复用旧 full_history/unique_user_tail 的强证据语义（exact user正文、原before及prepress连续性、唯一新尾；同文旧消息、历史窗口移位、weak_native均不算已确认），预算最多10秒且不超过总预算。只有当前强证据满足原契约才回成功；弱/无echo、press错误、异常退出、超时返回Unknown，reason区分 prepress_timeout、readback_mismatch、window_changed、echo_missing、press_uncertain。不得把存在草稿或发送按钮状态等同于Delivered。 |
| Runtime::send_bounded / deliver_one / nudge_intent_blocking / maybe_nudge | 保留同目标唯一 handle、持久化 Attempting before、Unknown只对账、到期Parked+ACK、Delivered补ACK、催办原意图及过期语义；原sender结束前不得回收并启动下一物理发送。34属于目标当前不可写，而非消息本身失败，不按3次失败耗尽，不逐条Park掉其后正常消息；保留FIFO头及其他正常待发，禁止同目标催办抢占。依既有Heartbeat每目标最多一次只读/前置门禁检查（非反复写入），安全条件恢复时只处理当前合法未发送头；如果原尝试曾写入或按键结果不明，原id只对账/隔离，不因草稿一致再次调用send。超出8秒的残留、原Worker退出或重启后不再拥有可靠原生handle/未按键证明；禁止自动点击、清理、覆盖或重发任何遗留草稿。此时标明 draft_blocked，保留新队列，等用户自主处理或草稿真实恢复并重新核实；这不是全局停摆，不阻塞另一目标和其他服务。没有可靠草稿所有权证据时，人工确认是安全出口，不能承诺无限窗口切换后无人干预仍自动提交。 |
| GptAdapter::read_session / Patrol::tick_source / Snapshot | 读取继续复用现有 bridge-ax 有界调用。code12保留原错误和稳定 reason，先通过脱敏只读 probe/现场确认 busy、region/rows、权限或窗口条件；不能因12直接判Busy或回退成空历史。失败立即invalidate，禁止以失效快照发新消息、推进/初始化基线、丢历史帧或回放；后续真实成功建立/恢复有效 snapshot 并按现有 new_frames 规则推进；若AX读取在切换后持续异常，独立验证 scanner 真实唯一窗口/结构及权限。仅在证据证明当前 reader/selector 缺陷时另提最小调整（不放宽唯一窗口/会话安全门）。禁止盲目重启、通过模拟键盘激活窗口、或为探测反复打开应用。 |
| Telemetry::record / observability | 复用已有有界 alerts/event ring；每目标按稳定reason维护一个 draft_blocked（首次明确34/写后失败且残留仍疑似存在时提示，未证实残留须只称发送不确定）；重复相同告警合并，不把34前置拒绝计为已写/送达。不必要时不新增 DTO；记录观察时间和短reason，保留原unknown/parked计数不混算。仅在之后真实前置校验见空草稿或同一目标确有确认送达时解除占用告警；patrol_ok按自身实际读取恢复，不用一次旧echo替代。Web沿既有告警抽屉显示，不另加监控服务，不做自动清理按钮。 |

**重要区别**：此设计只允许在同一存活 sender 中、未曾调用press且草稿与身份仍完全匹配时继续提交一次。旧 seq135/138 不自动重发，code34 不构成拥有遗留草稿的证据。若存在用户真实草稿即使等待很久也不应自动提交；“通信不中断”指可恢复临时故障自动继续、其他方向持续工作且本方向真实阻塞可见、安全恢复后继续，不以破坏草稿换取处理吞吐。普通消息不得被批量丢弃；正常合法同文“继续”仍按独立ID处理。

#### 验收（最多5组新增有效测试；真实Mac现场另列）

| 组 | 可观察通过标准 |
|---|---|
| G01 写后临时窗口/AX中断 | 使用受控 scanner/AXBackend 在一次真实 sender 方法调用内复现 write后首次scan/window_changed/busy/send按钮暂缺、原窗口恢复；断言 AXValue调用1、AXPress调用1、目标身份和草稿未变化、strong echo 后Delivered；未恢复超过8秒则press 0、Unknown、有限退出。不得以 Mock 声称Mac实机通过。 |
| G02 草稿与重复安全 | 用户预存草稿（包括与body相同）、write后草稿编辑/清空、错误会话、pause丢失、新user turn、AXPress错误但实际出现echo，以及press后切换/echo缺失；分别断言 prewrite拒绝零写/零press、修改后零press、提交后press最多1、强/弱echo准确分类、Unknown不重复写和不重发。 |
| G03 Runtime队列与告警 | 隔离真实JetStream/持久状态，代码34持续多个tick时GPT保留头/后继正常队列，不批量Park/不催办，Muse方向正常Delivered+ACK；一条稳定告警，有真实恢复证据后清除并继续，Unknown旧意图只对账/隔离，重启后不复写残留及Ambiguous消息。验证反复前置拒绝不伪算已送达；无读快照不推进基线。 |
| G04 生产等价Mac接口 | 独立受控会话或明确批准的独占窗口，实测写入前/写后未press/press后切屏（可用可控等待窗口，不能把演示数据当真实结果）、切回原会话恢复、用户草稿不碰、持续 code12 后可读恢复或报告真实不能恢复原因；精确唯一正文、实际送达一次、ACK与后续消息继续；前置拒绝/无授权绝不对生产GPT注入试验。证明新Worker身份、TCC、CLI独立目录和回退路径；禁止与生产双发送。 |
| G05 集成与发布 | 五项自检、最终HEAD、全量Rust和受影响Web回归，N01真实90秒阻塞/催办不补发仍为独立必须项；GPT终审后及时合入bridge2.0，Muse按授权窗口切换，原1.0及NATS/SQLite/状态数据不动。重新开始候选最终版本24h真实观测，必须双向持续可用、无重复、无人工清理Bridge残留草稿才能宣称相应自动恢复场景通过；用户真实草稿导致的安全等待单列。尚未实机或仍有读失败/草稿阻塞不称0018通过。 |

冻结了8秒预提交恢复上限及稳定reason作为本次最小实现细节，不改变原5秒巡检、30秒催办/Unknown隔离或22秒Worker/30+10秒外层约束。若实测单次原生scan超过剩余预算、链接或身份不满足，必须保守超时/不提交并报告首个失败点。未证明本机恢复能力前不部署；本次文档不代表实现、测试或生产验收通过。


#### 3.9.6-A 原生 AX ABI 澄清（2026-12-27，GPT；PR35 构建阻塞裁决）

Muse 报告 scanner 静态库存在，但没有 set_value/press 符号。核对1.0冻结源 rust-pm/src/bin/bridge-gpt-send.rs mac::NativeAx 与 scanner AX FFI 后，确认这是设计本来的职责边界，不是静态库残缺。上节“scan/same_window/current_window/set_value/press FFI”是方法职责简写，**set_value/press 不应向 scanner 库查找**。本澄清覆盖该表述，其他 G01–G05、安全约束和8秒/10秒/22秒预算不变。不得为这两个方法修改 scanner 或1.0。

| ABI（Mac only） | 来源 / 参数与返回 |
|---|---|
| bridge_ax_scan(status: *mut i32) -> *mut c_void | 现有 scanner；retained snapshot；null 为失败，读取 status。 |
| bridge_ax_snapshot_json(handle: *mut c_void, length: *mut usize) -> *const u8 | scanner；借用 snapshot 内存，复制或在 handle 生命周期内解析有效长度，限制4MiB。 |
| bridge_ax_snapshot_element(handle: *mut c_void, which: i32) -> *mut c_void | scanner；which=0 编辑器，1 发送按钮；借用指针、null拒绝；不得跨 handle 生命周期保存。 |
| bridge_ax_same_window(first: *mut c_void, second: *mut c_void) -> i32；bridge_ax_current_window(handle: *mut c_void) -> i32 | scanner；非零为真，不用窗口标题替代真实窗口身份。 |
| bridge_ax_release(handle: *mut c_void) | scanner 释放每个成功取得的 snapshot 一次；Rust RAII 负责。 |
| CFStringCreateWithBytes(allocator: *const c_void, bytes: *const u8, length: isize, encoding: u32, external_representation: u8) -> *const c_void；CFRelease(value: *const c_void) | 系统 CoreFoundation；以 UTF-8 (0x08000100) 创建 CFString，allocator=null，external_representation=0；null 失败。RAII 释放自行创建的非空对象，不释放 scanner 借用的元素。 |
| AXUIElementSetAttributeValue(element: *mut c_void, attribute: *const c_void, value: *const c_void) -> i32 | 系统 ApplicationServices；AXValue属性和正文 CFString，返回0为 kAXErrorSuccess；非零不证明未写入。 |
| AXUIElementPerformAction(element: *mut c_void, action: *const c_void) -> i32 | 系统 ApplicationServices；AXPress动作 CFString，返回0为 kAXErrorSuccess；非零不证明未提交。 |

2.0 NativeAx::set_value(handle, body)：由现有 scanner snapshot_element(handle,0) 取编辑器，创建 CFString(AXValue)及CFString(body)，调用系统 AXUIElementSetAttributeValue 一次；任何 null/构造失败返回前置拒绝或按实际阶段不确定。NativeAx::press(handle)：从最后有效 snapshot 取 index1，创建 CFString(AXPress)，由 send_message 先标记已尝试再调用系统 AXUIElementPerformAction 一次。这里的 AXValue 写入和 AXPress 方法由2.0专用 Rust sender 实现；不复制1.0源码、不创建键盘事件、不抢焦点、不新增桥接层或导出符号。FFI声明受 macOS cfg 保护，保留前置安全校验、快照句柄和资源生命周期；用原初始 handle 检查同窗口及最后一次有效 handle 校验按键，防止使用过期元素。

构建实施：既有已验证 scanner 静态库（通常 libbridge_ax_scan.a）作为本地 build 输入，cargo build.rs 在 macOS 且明确启用 native sender 构建时链接库及 Cocoa、ApplicationServices、CoreFoundation framework；保持本地构建输入明确、绝对、可复核，不把私有机器路径/1.0源码提交公开仓库。不要要求 scanner 提供 bridge_ax_set_value 或 bridge_ax_press。Rust 代码直接声明上述系统 ABI，不重编原生扫描器、不修改生产安装。先用 nm 核对 scanner 6组 ABI，验证系统链接和专用 sender 一次实际只读扫描（不得向生产会话写入）；构建或TCC仍失败时保留具体首条错误，GPT裁决。之后继续原同一 PR35，完成全量实现及隔离验证。这不是对未知消息重发或放松门禁的授权。

**2026-12-28 独立构建纠正（0115 发现的前置缺口，Murphy 要求内置完整 AX 源码）**：1.0 本地清理后迁移的静态库 `nm` 缺 `bridge_ax_current_window`，本地 ax.m 副本也缺该函数；该符号自 b32b84e 即为既有 ABI，非 PR68 新增。此处替换本小节早先“外部静态库作为本地构建输入/不重编原生扫描器”约定：将经核实的 `bridge-1.0-final:rust-pm/ax.m`（blob `f0b8480c4d9224982bd191e47c5b3ab90fdc2a7d`）完整、无逻辑改动迁为2.0自有 `backend/ax.m`，六组既有 ABI 全保留；不引入1.0运行代码其他模块、不修改1.0远端、不保留外部旧静态库依赖。`backend/build.rs` 在 macOS 使用系统 xcrun/clang/ar，从同一源生成 Cargo OUT_DIR 下 `libbridge_ax_scan.a` 及独立只读 `bridge-ax`，Rust Sender 链接该静态库；非 macOS 不执行 native 构建。旧 BRIDGE_AX_SCAN_LIB 不再作为构建输入。生产仍沿用 `ax_bin_dir` 的独立安装契约：Muse 在干净候选 target 以 `cargo build --release --message-format=json` 获取本包 build-script-executed 的实际 out_dir 及 Sender compiler-artifact executable，将二者核对哈希并复制到独立候选目录（不能覆盖运行产物），分别运行两项 reader 自检、nm 核对六组导出、cargo test/build及Mac授权只读读取，确认TCC/实际bundle/窗口身份；无1.0本地目录或外部库仍可重建。仅为独立构建及 ABI 修复，不改变AX读写、超时、安全防护与运行行为，不把构建通过视作最小化通过；独立PR审查与真实测试后另行裁决部署。PR68暂停且不合并。

## 3.9.7 BRIDGE-2-0107 完整产品验收及文档归档 — 方法级冻结（2026-12-27，GPT）

### 3.9.7.1 基线及边界
代码候选基线 `6280b17837a751b25b44aff44a8abf85870d028a`（PR48 已实际合并），复用 §3.9 M01–M05/N01–N03/G01–G05、Issue39 A01–A13/B/C、QUALITY、F02及 F01 §15。Muse 上报26项24完成、0106已结项、0018/0107未完成、GPT方向Unknown9、Web unmanaged/degraded；这不是对所有真实验收的独立证明。PR46部署与PR47/48实际现场版本分别回读，不将Git合并视为同一运行版本；PR48 I01–I04之前缺证，核对0106实际checks/已有证据，缺失时明确而非虚构PASS。0107不是新功能任务，不重复已完成Shell/UI/任务系统，不改main/1.0，不新增服务、测试框架、并行账本或复杂验收机制。24h延后按现有Murphy裁决保留未验证，正式发布/最终Tag另获授权；未完成必过项不能通过任务状态、旧版本截图或测试数量替代。

### 3.9.7.2 五组最小对账与验收（复用既有方法，先只读）
| 组 | 方法、权威证据、出口 |
|---|---|
| R01 BASELINE_AND_TASKS | 实际Git HEAD/tag/PR合并、运行Backend/NATS/Web及AX sender/scanner二进制和构建的身份/哈希、监听PID归属、正式CLI/config/环境完整性（含BRIDGE_MUSE_CLI_CMD与PM_PAUSE_FILE）、唯一发送锁、1.0未向当前会话发送；只读API/SQLite/NATS与Web对账，核对26项正式ID、当前0107、0018及0106证据、已完成任务对应真实PR/交付，缺DoR/DoD如实标识，不盲补PASS。不重复创建任务、伪造PID、暴露token或用ps-eww重建环境。证据按精确版本/范围标注，未部署代码不算生产已验收。 |
| R02 COMMUNICATION_AND_ISSUES | 先只读拆分 GPT方向Unknown9 是当前进程累计尝试/终态隔离计数，还是尚未闭环的消息/在途阻塞；按实际target、correlationId/streamSeq、脱敏reason、持久状态、current pending/ackPending、最近正常Delivered+brokerACK、当前草稿占用及巡检结果对账，不把Unknown计作送达、不自动重发或清草稿/队列。Issue33已有PR35/36，不重做；先核对部署专用sender/实际hash、现有G01–G05与N01–N03证据；新一次唯一编号合法双向正常消息作为必要健康证据，只有确知安全窗口/无冲突时发送，不能用人工转发冒充自动通信。未知已隔离不必清零；未闭环且持续增长/队头阻塞/疑似丢失先定位真实首个断点。证据足以覆盖Issue33现行DoD才提关闭。旧历史Unknown不重复测试、不恢复1.0、不得裁撤安全等待。 |
| R03 REQUIREMENTS_AND_0018 | 逐条核查Issue39：A01 PR38/47、A02 PR41、A03 PR43、A04/05 PR45、A08 PR48等已合并只补真实交付缺证，不重复开发；A06实际源码Patrol仍使用seen内存基线、Channel::publish_from未见稳定消息ID，A07实际launch_cmd NATS只loopback/JetStream、Config managed_nats_port未见鉴权，均保持待核查而非已修复。仅以既有冻结F02/架构及隔离证据确定实际缺口，真实阻塞/安全不符在现有任务下独立最小修复PR或用户裁决，不擅创新架构；A09保留F01 §15明确证据边界、A10/A11日志/错误脱敏及接口契约按原设计实读核查、A12是否开放间隔由用户裁决、A13查已完成说明，逐条记录已满足/确缺/明确延后/待裁决及证据。0018按M01–M05复用同口径历史证据，三项连续真实交付、N01积压恢复、实际跨会话/账号、独立Web恢复、数据回退、质量与稳定性缺什么只补什么；此前需要Murphy手工转发的场景不可登记为自动连续通过。未经授权不切换账号或进行破坏性故障注入。 |
| R04 MANAGED_WEB_RECOVERY | 依§3.9.7.3受控窗口只恢复Web正式托管，保存现有Backend/NATS正常生产；完成后回读CLI三服务、端口、身份、构建版本、真实API/页面、同一存续Backend/NATS及双向通信；失败立即回退Web，明确degraded，不假造running。若两个通信服务无法证明CLI可识别健康状态，不执行该恢复路径，不自行扩大为整套重启，另报首个阻塞给Murphy。 |
| R05 RELEASE_AND_ARCHIVE | 现有QUALITY正式发布全量cargo test、Web tsc/build、实际覆盖率/时长/有效用例数；覆盖率与必要测试阈值按原规范，缺工具/证据如实报告，不降低标准、不为数字新增冗余测试。利用原README、设计Markdown/SVG、正式设计说明汇总归档，标记被新裁决替代的旧设计，不修改已冻结事实、不恢复已取消需求；Word/PDF若原约定尚未交付，由GPT负责设计文档归档，Muse提供真实证据。Issue39逐项回填真实结论，Issue33及其他未闭环项按证据决定关闭或保留，PR2如仍为main旧分支则不要擅合。0107与0018分别更新真实DoR/DoD，必须项只在PASS或Murphy明确允许延期且记录限制时做相应裁决；24h保留明确延期，不声称已通过。最终发布版本/Tag经Murphy授权后才创建，绝不改main。 |

### 3.9.7.3 生产Web恢复专用窗口（候选最长10分钟，须Murphy明确授权）
实际实读 `backend/src/bin/bridge.rs`：start_inner 先preflight，逐个服务检查 state，已托管St::Running且ready则initial=false（不重启），St::Stopped才启动；unmanaged/unknown/degraded会拒绝。失败回滚仅本次started进程。stop_inner对unmanaged拒绝，restart执行全套stop/start。因此本次优先 **正式start补启动已停止的Web**，而非整套restart。以下步骤冻结为执行计划，不等于已获停服授权；预检、构建、证据检查在窗口外，无需停服务。

- 窗口前：Muse实测目前Web实际PID、可执行文件/启动时间/父子进程/监听13200、当前候选build及启动入口、完整可信配置与回退命令；确定旧Web为本次自有预览/部署进程，非用户其他应用；确认Backend/NATS均由正式CLI识别Running且独立ready，并保存实际PID/启动时间和同一配置指纹，通信无新增持续阻塞；若仅有HTTP200不能代替CLI归属。确认新Web构建、Token/端口配置、旧Web可用回退产物可用；不打印密钥、不手造管理记录/锁、不覆盖状态目录。未满足任一项先报告，不申请冒险停服。
- 0–2分钟：获准后复核身份不变、唯一实例，使用原已知Web启动/管理入口优雅停止且仅停止准确验证的自有Web（如无正式管理记录，仅按准确原进程身份执行受控SIGTERM，等待listener消失；不得使用pkill或按端口盲杀），核对原Backend/NATS PID和巡检不变。若无法证明进程归属或不能安全停止则退出并报告。
- 2–7分钟：走统一正式 `bridge start`（不restart，不改环境参数，不创建第二个Backend/NATS）；验证仅补起Web，CLI三项Running且端口/身份/构建一致，13200实际页面、snapshot真实26项和当前0107、Settings可读、正常业务继续；以一组合法唯一双向消息和独立ACK验证或同窗口实际自然通信证据验证，Unknown历史不得因Web更换变化为虚假成功。若start拒绝、错误启动其他服务、原通信服务PID变化、Web页面配置/身份不匹配、出现新持续通信错误，立即停止进一步动作并进入回退。
- 7–10分钟：预留至少3分钟回退或确认；失败则按原可信Web入口恢复原有效Web（保持原Backend/NATS与数据，必要时报仍为unmanaged），CLI如实显示管理状态。不得为追求全绿反复启动、清队列、删除状态、覆盖SQLite/NATS、重放或修改1.0。超时/不可安全恢复即报告唯一阻塞与实际状态，优先保持通信，不能保证必在10分钟完成。窗口结果回报精确开始/结束时间、前后PID/版本、CLI状态、HTTP及真实通信结果/回退情况；仅授权一次Web-only窗口，不含全套Backend/NATS重启、账号切换或Tag发布。
- 通过后按原M05记录稳定性检查；30分钟/4小时/24小时若尚未实测，按原裁决逐项注明，不使用10分钟窗口冒充长期验证。其余真实跨账号/生产全栈切换如需另开授权窗口，由已确认需求和首个真实缺口决定，不擅自扩展。

0107执行顺序：R01/R02只读预检与R03证据汇总（先做），具备条件再请求上述一次Web恢复授权；R04后R05收尾。现有已知漏洞/真实缺口优先解决，未获授权的必须项保留明确阻塞；Muse不自行关闭Issue或修改产品设计，GPT负责审查证据、正式归档及最终裁决。

## 3.10 聊天驱动的动态研发与真实交付（2026-12-28，Murphy 确认）

本节是已有 §3.7–3.9、原子任务和统一 Skill 的执行补充，不恢复旧三 Skill/TASKS.json、流程门禁、并行会话或自动调度。用户可在正在进行的研发中随时提出真实独立需求、调整优先级或范围；Agent 不需要等初始规划耗尽。GPT 负责需求分析/正式设计及验收裁决，Muse 负责实现、返修、独立测试、部署与本机执行，按最新用户授权单主线推进。

- REGISTER/UPDATE：对明确已授权新目标，先查项目及现有任务防重复；同目标维护原 ID，确认的新独立目标通过现有任务 API 登记完整描述及 DoR/DoD，不让用户另填清单。存在合法直连接口时 Agent 实际调用；否则由唯一 Muse 通过本机正式 API 执行，回传 ID、total、revision 与 checks 读回，区分请求与落地。普通咨询、无授权设计讨论、催办或返修不新建任务。
- EXECUTE/REVIEW：按实际优先级、单主线及授权推进；责任交接和真实 PR/分支/阻塞/检查结果及时回写同一任务，完成以完整可验证 DoD 为准。跨会话 INIT/REFRESH 先读实际权威任务/API/PR 与设计，避免从旧计划重复派发、登记或假结项。
- OBSERVE/RECORD：数字工厂从权威快照显示动态任务数、当前任务、真实 PR 与证据；通信有真实关联才显示，未知留空，不使通信依赖任务存在。以真实交付和经验沉淀持续进化，非程序自动决策。I02/I03/0018 验收仍须各自实际证据；新目标登记成功不代表全部综合验收通过。


## 3.11 BRIDGE-2-0117 催办条件补充（2026-12-28，Murphy 明确批准）

现场结论：Muse 正常合法回复令 `awaiting_reply=None`，此时任务尚未完成而催办停止；不是消息传输故障。用户批准仅补充独立的任务推进条件，不取消 §3.9.4 原有安全门禁，不重新设计 PM。

- 有待回复对象，满足原条件且空闲30秒：按原方式催办。
- 无待回复对象，但目标 Agent 正在执行当前任务且空闲30秒：允许催办。合法进度回复仍按原规则解除消息待回复对象，不等于任务完成，不解除独立任务推进条件。
- 正在工作/生成、任务完成、明确阻塞或没有当前任务且无待回复对象：不因任务而催办。依据现有任务权威状态和当前执行 Agent 判定；不能以历史消息、推测或页面显示替代真实状态。保留正常通信优先、未ACK/待消费、Unknown/在途、有效新鲜快照、Muse真实Idle/watch、原30秒间隔、统一发送及送达确认约束。无有效任务数据不得凭空建立任务催办对象。
- 方法：复用 `Runtime::nudge_eligible` / `Runtime::maybe_nudge` / `nudge::should_nudge`；在现有巡检/发送节奏中判定原待回复条件或已批准的任务执行条件，发送前重新核对当前任务状态；不新增服务、计时器、发送链路或改变消息Channel职责。实际日志区分消息/任务催办资格及拒绝原因；以真实任务状态为准，不篡改 awaiting_reply 或任务状态。
- 验收：①合法进度回复后任务未完成且空闲满30秒仍自动发“继续”并确认；②任务完成、明确阻塞、无任务且无待回复对象不催办；③Busy、无效/过期快照、在途/未确认/积压保持原门禁；④独立方向与单主线任务归属正确；⑤原正常待回复场景及双向通信无退化。沿用 M02 真实时间与送达证据；不新增独立测试框架。当前任务授权只覆盖以上修订，其他产品设计若需改变须另行向 Murphy 提交证据及最小建议，得到明确批准后才能修改正式设计或实现。

## 3.12 BRIDGE-2-0115 最小化投递与阻塞恢复方法（2026-12-29，GPT）

基线 257f00f。沿用 D07、§3.9.6、Issue #73 评论 8171582961 修订及 Murphy 一发一回五轮要求。A 为 0115 首修，B 为独立的同方向恢复批次变更，分开验证。复用原 Runtime、Sender、Channel 及持久状态；不改 main、人工草稿保护、催办、普通投递门禁、消费配置。此文定义方法，不代表生产通过。

### A. 原消息与自有草稿

1. Sender::send_inner_proof / write_proof_file。首次操作前按现有有效快照核实唯一编辑器、非空会话标识、同窗、空输入、历史连续、无 Busy，保存不可变 before 与当前意图标识。预写意图不是所有权。AXValue 成功后在原 8 秒预算内复读。空值、占位及不可读只继续采样，非空异文停止写入。仅本次写入后同窗同会话唯一编辑器原文逐字节一致、无外部编辑迹象，才原子持久化 readback 凭证；先判定证据，再返回 history_changed 或等待按钮。不能拿 trim 相等作为写入、重按或清理授权。凭证绑定流代次、方向、序号或批次、意图、会话及原文指纹。持久化失败不 press。旧凭证缺绑定只读对账。首次 press 前持久化可能已提交阶段，避免崩溃后凭写入凭证断言零按键。保持已确认最小化直接 AXPress、普通窗口 focus、状态不明不按键。
2. GptAdapter::parse_35 / send_recover_proof、Runtime::restore_proof_file / deliver_one。把“零 press”“拥有当前草稿”“已提交结果不明”分开。35 的 wrote、同文、历史意图均不能单独证明所有权。恢复时先查原 worker 是否退出，再用同一次新扫描取得 session、rows 及输入框状态。核对原意图和有效凭证；不允许跨窗口套用相同标题。若窗口身份或编辑连续性不可证，禁止自动改稿。34 保留原退出码，用结构化 reason 区分凭证不符、异文、窗口变更、疑似 echo、草稿已空及不可读；无细分的旧 34 按不明处理。不记正文。
3. history_changed 先对账。复用 reconcile_confirm / confirm_delivery 与既有唯一用户尾部规则，绑定同会话原 before，仅有可验证的新增用户回显才 Delivered，落盘后 ACK。滑窗仅丢旧行且保留唯一连续锚点、没有新增用户输入时，允许继续核对原草稿；不得用当前历史覆盖原 before。出现新用户内容、重复锚点、无交集、可能提交未回显或会话变化，不重按、不清理，按原 Unknown 期限只读复核。历史原有同文、草稿消失、AXPress 返回成功均不能单独确认送达。
4. 若自有凭证有效、确认未提交、同窗同会话原文仍完全匹配、无 Busy 且按钮唯一，复用原恢复入口直接提交，禁止重复 AXValue。沿用原有界尝试和期限，跨轮/重启不重置，不套多层重试。耗尽仅对仍确证自有且未提交者调用 clear_own_draft，清前再次核验，清后复扫同窗、空框、无新增用户输入。迟到 echo 优先转 Delivered。已空或已清仅说明无残稿，不是 Delivered。
5. 队头处理。移除 code34 无条件撤销等待再发送循环。暂时不可读仅按巡检读回，未变化不再调用发送器；原期限耗尽仍不确定则持久隔离原序号、诊断及必要凭证，按现有 Parked 流程补 ACK，绝不计送达或自动重放。若编辑器仍有未证实草稿，目标方向显示明确阻塞，停止对后续消息不断试写或逐条隔离；仅只读探测，确认安全后自动恢复。另一方向独立。人工草稿永不强清，无法同时保证其存在时仍能自动投递。旧 seq26/29/31 保持隔离，已送达的 seq32–35 禁止重发。

### B. 仅真实阻塞恢复时一次发送

1. Runtime::deliver_one 在持有原目标单发送权时，区分正常排队和有实际投递阻塞记录的等待。只在正常消息因目标不可投递且跨巡检仍未推进时记录该方向阻塞队头和流代次；无消息、短暂在途、单纯数量增长不触发。首次恢复可投递、尚未发出原队头前，冻结该流截止序号，取批不靠试发。已进入发送或已有草稿的原意图先独立对账，绝不将其并入新正文。新到消息在冻结边界之后按 FIFO 等待。
2. Channel 复用 enumerate 与 get_raw_message 只读取同一 subject。核对流代次、唯一消费者、当前队头、已投递高水位和截止点。仅包括明确未写的当前队头及其后尚未投递的该方向正常消息。排除其他方向、催办、送达、隔离、在途和不确定状态；有缺口、清理冲突或无法验证时停止组批，不跳过歧义。0 条无操作，1 条原路径，至少 2 条按流序以明确边界拼接完整原文，保留重复正文。正常多条不合并。先隔离验证读取权限、原消息解码、两端长度及回显完整性；超限或数据不完整则保留并告警，禁止截断、自动分批或清空。
3. 不改变 max_ack_pending=1。只读窥视不等于消费。复用 Runtime 持久状态在发前原子记录代次、目标、成员序号/指纹、截止点、精确拼接正文或可验证重建依据、发送阶段及 ACK 进度。与 clear_pending 互斥。按批次唯一意图复用 A，一次向目标提交整段。整段 fresh_echo 后先持久化批次 Delivered，再逐项用原 durable consumer 拉取核对并 double_ack，首项使用已有队头句柄；绝不提前 ACK、按序号猜 ACK 或调用清空接口。每次确认推进游标，已 ACK 未落盘用同代消费者 ack_floor 核实。重投/重启只补剩余 ACK，不重发正文。序号、指纹或代次不符停下告警。未确认保留批次及未 ACK 成员，仅对账，不能拆回单条或套用单条隔离释放整批；失败时不伪报送达。

### 验收（先隔离再实机）

- 复用现有测试覆盖空读后精确回读、写后历史变化、同文人工草稿、迟到 echo、无 proof、34 有界退出、清理复核及下一队头。无真实归属时零写入。
- 隔离 JetStream 验证正常多条不合并、阻塞恢复 1/2/11 条、相同正文不同序号、跨方向/截止后新消息、未确认及部分 ACK 重启。验证同一批仅一次实际提交，所有成员 ACK，未修改生产消费者。
- 0115 实机连续 5 轮，Muse 每轮只发一条带唯一轮号的测试消息，GPT 只回对应轮号一次。Muse 收到相同轮号回复且双向 fresh_echo 与 ACK 均确认才可发下一条；首个失败即停，保留序号、实际窗口标志、读写阶段、确认和 ACK，杜绝重复。测试全程同窗 AXMinimized=true，恢复前台后补送不算通过。保留 1/5/15 分钟与前台回归要求。此前连发五条不计五轮。


### 3.12 A 补充：seq58 已见回复但对账超时（659978b 基线）

**现场裁决**：首轮未通过，停在第1轮。seq58 与 seq60 本地状态均为 Parked/maybe_submitted_unconfirmed，ack_confirmed=false；同段日志有纯 busy 的 cli_read exit12，minimized=false。seq59 发往 Muse 后有 history_fresh_echo。缺少原始提交时刻窗口标志与 seq59 的帧关联证据，不能断言最小化期间已按键或把恢复后 pending 归零计为通过。现有隔离分支 double_ack 成功即返回，未统一回写标记，不能把 false 断言为 broker 未 ACK。保留原状态、日志、凭证和队列，禁止重发、清理、补造历史送达或修改生产旧记录。

**方法及边界（仅确认链路，复用原有 5 秒读取预算、Unknown 期限和同目标互斥）**

1. backend/ax.m CLI 在现有单次扫描内支持仅供对账的显式只读请求；普通读取仍拒绝 Busy，既有 probe 不变。禁止写 AXEnhancedUserInterface、focus、press、清稿、恢复窗口。先核实同一目标窗口、有效唯一会话、单 region、无 broken，复扫窗口身份；仅纯 Busy 可用现有 collectRows 读取完整用户行，允许排除生成中未完成的末尾 assistant。不得漏掉不可读用户行或任意跳过中间行；无锚点、结构不完整或身份不明返回不可确认。返回同次 session、rows、busy 与可空 minimized，脱敏记录是否命中、拒绝原因；此结果绝不作为可投递、可重按、可清理、可催办或可发布的普通快照。
2. GptAdapter::read_snapshot / reread_confirmed、Runtime::deliver_one。仅对绑定原消息、正文指纹和会话的可能已提交意图使用上述只读模式，替换该次现有对账读取，不加定时器或额外消费者。ordinary readback 恢复若读到 Busy，同轮只对账，不向 recovery_ready、clear_own_draft 传递放宽结果。原 worker 未退出不得另发。复用 reconcile_confirm，先同会话原 before + confirm_delivery；若因 assistant 变更或滑窗不完整，才允许复用 Sender 的 unique_tail 判定。后备条件必须有可信提交前锚点，禁止把相同 before 复制成两次独立观测；原始基线与最后提交前用户序列一致或有持久化的同等证据，新增最后一条 user 全文精确匹配，保留用户序列为原序列唯一非空连续后缀，正文出现次数精确增加1。缺证据保持不确定。历史同文、其他会话、草稿消失、assistant 引用、收到回复本身均不能作为 ACK。
3. 仅确证后先持久化 Delivered，沿原路径更新 note_delivered、telemetry 及 double_ack；ACK 失败只补 ACK。未确认继续原期限只读对账，maybe_submitted 任何时候禁止再按键或清稿。所有终态隔离分支复用同一 Parked ACK 收尾：先持久隔离，再 double_ack，成功才持久写 ack_confirmed=true，保持 Parked；写失败明确报告持久化错误，不能假报成功、不能重发。不要改旧账本。记录实际 press 前窗口标志、对账结果、ACK 结果与单调耗时，不记录正文。
4. GPT 回复捕获与入站 ACK 分开验证。按原巡检记录首个有效 GPT 快照、合法完整帧捕获、publish 确认、Muse 送达及 ACK。对账只读模式不得把生成中的 assistant 片段当成完整帧。若正常读取长期受 busy 阻断，独立报告阻塞时刻及原因，不借此放开普通读取门禁。
5. 在现有用例中验证纯 Busy+新增 user 可确认、纯 Busy 无 echo/重复/跨窗/错会话/坏结构零操作、末尾生成变化与窗口滑动、过期隔离及 ACK 成败/重启。仅独立测试与PR审查，未批准前不部署。实机重新开始使用新的唯一轮次标识，先确认前台，再连续最小化一发一回五轮，双方 fresh_echo 与 ACK 均齐且窗口持续最小化才能进入下一轮；恢复窗口后补送不通过。批量恢复 B 独立进行，不用于五轮测试。

### 3.12 A · PR91 零按键恢复补充（0115，2026-12-29）

适用 seq116 类现场。截图证明消息曾滞留输入框，原日志不足以判断当时是否调用了 AXPress。只在原 Sender、Adapter、Runtime 内区分以下证据，不改帧、队列、轮询或前端。

- Sender::send_inner_proof 在本次 AXValue 成功、原草稿空、未观察到新回显、未调用按键且精确回读超时时持久化 write_pending（wrote=true、async_write=true、readback=false、presses=0、submission_not_invoked=true 及原用户序列）。已观察回显增长、已到按键提交点或旧版不确定凭证仍为 maybe_submitted，绝不按零次推断。
- read_proof_file 严格验证状态及证据。Runtime::deliver_one 先只读确认；write_pending 只可经普通有效新鲜快照和原恢复预算再次检查。Sender 同会话、同一轮窗口一致、同 ID/正文指纹、完整用户基线未变、无新增回显且草稿逐字一致时才能执行首次提交。重新读取持久凭证防止旧请求跨越提交点。恢复不重写正文。空草稿只等待，编辑、身份冲突、已提交、无证据时不按键不清稿。提交前必须持久化 maybe_submitted，重启不降级。
- maybe_submitted 仅在原期限内对账，到期隔离并按原机制 ACK，禁止转为 readback 重按或清稿。write_pending 预算耗尽同样保留草稿并隔离。已有 readback 仅限真实精确回读证据。只记录脱敏扫描结果、阶段、按键与确认原因。
- 回显跨窗口扩展只在完整基线唯一对齐时排除更早前缀；保留新增 user 唯一性、重复锚点拒绝及会话绑定。不得由历史同文、草稿消失或 assistant 引用单独确认。测试覆盖迟到草稿、空草稿、人工提交、跨轮重启、旧凭证及历史滑窗。实机验收另行串行执行。
