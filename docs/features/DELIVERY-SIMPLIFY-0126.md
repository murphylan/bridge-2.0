# BRIDGE-2-0126 设计冻结 (2027-01-01, 基线 3dd784d)

- send_recover_proof 可信 native receipt 直接 Delivered，跳过重复 reread。
- classify 允许独立真实回读证据确认送达。
- reread_confirmed 无可信凭证时最多一次确认性读取，复用 reconcile_confirm_proof，保持 session/id/fingerprint 保护。
- 保留现有有界重发、0124 恢复、ACK/Unknown/Parked 语义。
- 不新增重发分支或状态机，不改 ax.m/Sender 窗口机制及 0127-0131 范围。
- 验收：强凭证额外读 0 次、弱凭证最多 1 次、错误身份不确认、既有功能零回退。
- 原 DoD：d01 专项验收有界重发不无限循环；d02 零回退全量回归与 0115 实测。
