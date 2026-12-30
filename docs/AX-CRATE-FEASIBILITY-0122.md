# BRIDGE-2-0122 Rust Accessibility Crate 对比验证

## 结论
- xa11y 0.17.2、axuielement 0.11.0 均基于 macOS AXUIElement，未突破最小化投影延迟；不引入生产依赖，保留原生 ax.m。
- axuielement 链接需 Swift 兼容库路径 `/Library/Developer/CommandLineTools/usr/lib/swift/macosx`，增加构建复杂度。
- xa11y 可定位 App/输入框/Send（locator），axuielement 可读写草稿；可见状态均正常。

## 双写机制（关键发现）
- 最小化单次 AXValue 写入：返回成功，10 秒纯等待草稿不生效、Send 不出现。
- 连续两次写入相同内容：第二次写入后约 12-15ms AXValueChanged，草稿生效、Send enabled。axuielement 5/5、原生 ax.m 复现成功。
- A→B 滞后：写 AAAA 后写 BBBBBB，草稿显示 AAAA，始终滞后一次操作。双写相同内容安全；不同内容第二次仍延迟。

## AXPress 延迟执行
- 最小化双写后单次 AXPress 返回 0，10 秒内草稿不变未提交；窗口恢复后消息实际送达并获回复，判定延迟至恢复后生效，不计最小化直接提交。
- T13-A 只读操作（重遍历 AX Tree、重取元素、读 AXValue）未触发延迟提交。
- T13-B（Press 后同内容再写触发）未执行：存在残留草稿/重复提交风险，未授权，不描述为验证失败。

## 裁决
保留 0115 窗口自动恢复方案；双写策略可作为草稿准备优化候选。客户端大版本升级后复测。
实验工程：/tmp/exp122（xa11y/axuielement）、/tmp/dw122.m、/tmp/press122.m（原生探针）。
