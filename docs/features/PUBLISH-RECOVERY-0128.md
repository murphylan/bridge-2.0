# BRIDGE-2-0128 设计冻结 (2027-01-01, 基线 488e33c)
取消 p.unknown 永久 return；find_publish 正向确认、retry_protected、publish_intent 复用。去重期外且 stream/source 身份一致同 ID/正文/目标恢复发布一次，持久化重试标记防重启无限。仍未确认/身份冲突：原子保存异常 pending 凭证及原因后推进游标、保留告警、不认定成功。保存失败不丢；NATS 不可用保留 pending。无新队列/服务，不改 0127。
