# NATS JetStream 独立 POC

状态 NOT_RUN；候选方案，非生产采用决定。独立目录、端口、存储，模拟三个 Agent，不连接真实聊天。官方 nats-server 与 Rust async-nats，版本及许可证待核。单 Stream、按目标过滤 durable pull consumer 为待验证方案。

验收：三端发布、定向消费、busy 隔离、同目标顺序、确认发布后重启不丢、重复发布及投递、消费者恢复、发送后 ACK 前崩溃与 unknown 不盲重发、真实事件投影、CPU/内存/磁盘/延迟/吞吐、与自研复杂度比较。记录实际命令、版本、样本数、失败及资源测量。Broker ACK 不代表外部发送成功。去重窗口及保留策略必须实测。通过后再决定采用，不部署生产。
