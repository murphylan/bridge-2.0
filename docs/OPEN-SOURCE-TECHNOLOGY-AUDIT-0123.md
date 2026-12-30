# BRIDGE-2-0123 自研与开源技术审计

生产源码约15223行（backend+web）。已用成熟依赖：Tokio、async-nats、SQLx(SQLite)、Axum、Serde、toml_edit、sysinfo、Radix UI(前端)。

## A类 已有依赖可复用
- runtime.rs(3839) 手写重试/退避/超时：可用 tokio time+已有模式统一，预计删减100-200行，低风险。
- executor.rs(671) 进程管理：tokio process 已引入，统一 kill/超时，预计删减50行。
- api.rs(1183) 手写校验：axum extractor/utoipa 已引入，预计删减50-100行。

## B类 值得独立验证
- 日志：现手写 eprintln/文件日志；tracing+tracing-subscriber(MIT,活跃)可结构化，预计删减50行，增加2依赖。
- CLI bridge.rs(588)：clap(MIT/Apache,活跃)可替代手写解析，预计删减100行。
- 前端数据缓存 page.tsx(616)：TanStack Query(MIT)替代手写轮询缓存，预计删减80行，需验证心跳语义。
- 配置校验 config.rs(482)：figment/serde 已部分覆盖，收益小。

## C类 核心自研保留
- patrol.rs/gpt_adapter.rs/ax.m：GPT AX 身份绑定、fresh_echo、双写、恢复，业务核心。
- channel.rs 去重/ACK/Parked：Bridge 语义，NATS 已承载传输。
- collaboration/heartbeat/nudge：产品语义。
- factory/telemetry 指标投影：业务模型。

## D类 已验证不替换
- AX: xa11y/axuielement 见0122，双写原生实现更优。
- AXObserver 见0120，不引入。

## 优先级
1 tracing 日志 2 clap CLI 3 runtime 重试统一(A类) 4 TanStack Query。均需独立任务验证，不预设性能收益。
