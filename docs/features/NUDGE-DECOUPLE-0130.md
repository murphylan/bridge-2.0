# BRIDGE-2-0130 设计冻结 (基线 0633cb2)
正常通信优先，催办异常不阻塞。盘点：runtime deliver 先处理 normal messages 后 maybe_nudge (1246/1339)，should_nudge/nudge_gate_allows 仅催办，maybe_nudge 异常自身边界。保留30s/10次/继续/协作/草稿/会话安全，0115/0124/0127/0128零回退。不制造无必要代码变更。
