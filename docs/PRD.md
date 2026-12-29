# Bridge 2.0 PRD

产品需求持续独立定义；本节记录已确认的全局工程及技术裁决。

## 全局工程原则（2026-12-25）
- 继承经验，不继承历史包袱。2.0 工程、架构、数据模型、接口、文档、测试与部署独立建设；1.0 仅供参考，可选择经过验证的技术思路、代码片段及视觉资产，不整体迁移旧工程或文档。
- 产品能力自主研发，通用能力采用成熟开源组件；逻辑模块独立，物理架构简单；底层简单、数据丰富、运行透明。
- 设计先行，验证后冻结方法级设计，再启动正式编码；不修改 main，不影响 1.0。

## 后端技术选型
| 层次 | 选型 |
|---|---|
| 语言及运行时 | Rust、Tokio |
| Web/API | Axum、REST API、JSON、Utoipa/OpenAPI；不引入 GraphQL 或混合 API |
| 前端接口类型 | openapi-typescript |
| 消息通道 | NATS JetStream + async-nats，待独立 POC 验证 |
| 持久化 | SQLite WAL、SQLx、SQLx Migrate |
| 生命周期 | tokio-util |
| 中间件 | Tower / Tower HTTP，按需 |
| 序列化及配置 | Serde、serde_json、TOML |
| HTTP 客户端 | Reqwest，按需 |
| 日志 | tracing、tracing-subscriber、tracing-appender |
| 系统与 CLI | Sysinfo、Clap |
| 错误、时间、ID | Thiserror、Anyhow、time、UUID；耗时使用 Instant |
| macOS | AX API 与 Rust 原生绑定，专项验证 |
| 工程质量 | Cargo Test、Clippy、Rustfmt；锁定依赖和工具链 |

初期采用模块化单体 Rust 后端、本机 NATS Server、Next.js Web；SQLite 不需独立进程。NATS 管理消息传输，Bridge 管理实际 Agent 送达确认与安全发送；消费 ACK 不等于 Agent 送达。验证重投递、FIFO、恢复及重复发送风险。依赖按需引入，不预装全部候选组件。

API 统一快照、按需详情及操作接口，OpenAPI 统一契约。Web 使用持久化 Layout、独立 React 组件、Zustand 字段订阅及统一轮询，禁止周期性整页刷新。取消 REST/GraphQL 对比 POC。当前为技术裁决，尚未完成编译、兼容性及运行验证。
