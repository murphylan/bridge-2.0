# AGENTS.md

- Murphy：产品负责人，最终裁决及必要授权
- GPT：架构、需求设计、可行性验证、方法级设计、正式设计文档提交、代码审查、裁决
- Muse：编码、测试、验收、部署；同一缺陷两轮未解决 GPT 接手编码
- 单会话：一个 GPT + 一个 Muse 主会话，不考虑 Muse-2
- PR 先终审再合并；合并后回读目标分支 SHA；未经用户批准不得修改 main
- 不修改 1.0 生产环境与账本

## 正式研发规范
- [总体架构](docs/ARCHITECTURE.md)：全新工程，继承经验而非历史包袱。
- [工程质量与测试](docs/development/QUALITY.md)：四维控制及按需测试。
- [可行性验证](docs/verification/FEASIBILITY.md)：先验证、方法级设计，再正式编码。
- [Agent 协作设计](docs/features/AGENT-COLLABORATION.md)：角色与协作规范。
- 当前仅在 bridge2.0 开发分支推进；实际 Skill 待详细设计。
