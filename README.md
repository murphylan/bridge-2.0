# Bridge 2.0

全新初始化，2026-12-24。

Bridge 1.0 已收尾冻结（tag bridge-1.0-clean-20261224）。2.0 从零开始，单 GPT 会话 + 单 Muse 主会话。

## 原则
- 简单优先，不堆历史包袱
- 文档先行，设计确认后编码
- 一任务一分支一 PR，终审后合并
- 真实证据验收，不伪造状态


## 初始化与新项目接入

用正式 `bridge status` 确认实际环境。授权本机 Agent 一次注册项目（POST /api/v1/projects）、一次批量登记任务（POST /api/v1/tasks），打开 Web Settings 选择项目，复制 GPT/Muse 初始化提示词并分别手动发送。无 PM 时可用手动定位与官方 Skill（murphylan/bridge-2.0 的 skills/bridge/SKILL.md）读取方式初始化，不要求先启动 Bridge。凭据只从既有安全配置获取，不公布 token，不自动初始化。
