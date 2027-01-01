# BRIDGE-2-0129 设计冻结 (基线 67c2c33)
Bridge 负责通信，Agent 负责业务判断。PM 仅按客观状态发送固定「继续」。
盘点：nudge::should_nudge 仅 enabled/valid/fresh/idle/!pending/!unknown/30s；nudge_gate_allows 仅 30s 间隔+空闲；maybe_nudge 协作启停。无任务完成/内容意义/继续研发/重复业务判断，不新增。保留空闲30s、固定文案、协作启停、草稿与发送安全、0115/0124/0128。
