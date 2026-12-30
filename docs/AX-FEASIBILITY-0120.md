# BRIDGE-2-0120 AX API 技术可行性验证

日期：2026-12-31。环境：macOS，ChatGPT 桌面客户端 com.openai.codex，Muse com.meta.endo，Bridge 2.0 生产 92f1e13（未改动）。

## 结论

Bridge 2.0 暂不引入 AXObserver。5 秒巡检、Message Channel、0115 最小化方案、Sender/Heartbeat/门禁不变。

## T01 可见非前台写入

front=com.meta.endo、GPT minimized=0，5/5 write_rc=0，AXValueChanged 首达 33/35/33/33/35ms，每次重复 2 次，draft_len=15，Send=1 enabled=1；clear 首达 38/35/34/35/36ms，恢复 draft_len=1。AXLayoutChanged/AXFocusedUIElementChanged 未触发。不抢焦点成立。

## T02 连续监听

十次写入/清除通知零丢失、重复率 2 次/事件、首达 33–38ms；长监听 CPU 0.0%、RSS 8864KB。

## T03 最小化恢复时序

minimize_rc=0；1122ms minimized=1 draft_len=1 sends=0；write_rc=0；3 秒后 draft_len 仍 1、sends=0、无通知；4235ms restore_rc=0；4821/4822ms 两次 AXValueChanged（恢复后 586ms）；draft_len=15、sends=1；clear 后 36ms 通知、draft_len=1。AXSetAttributeValue 成功不代表应用层完成写入；最小化存在 AX 投影延迟，Observer 不能作写入确认凭证。

## T04 回复监听

自然通信监听 240 秒仅 7 次通知（14116–15306ms，AXValueChanged×4、AXFocusedUIElementChanged×3、AXLayoutChanged×0），集中发送/焦点阶段；回复正文生成期间无持续通知，无法感知生成进度/结束，不能替代主动巡检。

## T05 性能

单次 AX 深遍历探针 3.26s（含 3s 等待，CPU user+sys 0.02s，RSS 约 9.4MB）；生产 backend CPU 0.1% RSS 25MB。未取得严格同条件对比，不认定 Observer 降低整体成本。

## 能力边界与重新评估条件

Observer 可用于可见窗口草稿变化快速通知（约 35ms，重复 2 次需合并）；不能解决最小化写入延迟，不能可靠监听回复正文。未来 ChatGPT 客户端大版本升级后，用保留探针 `docs/evidence/0120/ax_probe.m` 复测 T01/T03/T04；若回复正文通知可靠且最小化投影及时，再重新评估。探针不纳入生产运行链路。

> 后续探索见 docs/AX-CRATE-FEASIBILITY-0122.md（双写机制与 AXPress 延迟）。
