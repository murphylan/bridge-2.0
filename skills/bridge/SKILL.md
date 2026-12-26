---
name: bridge
description: Bridge 2.0 collaboration and self-check. INIT full recovery, REFRESH light recovery, then actually advance work.
---
# Bridge Skill (0209 basic)
## Roles
Murphy: product and major decisions. GPT: design, review, final acceptance, major rulings. Muse: coding, rework, testing, deployment, task progression autonomously.
## Communication
Frames only: BRIDGE-BEGIN-GPT / BRIDGE-END-GPT and BRIDGE-BEGIN-MUSE / BRIDGE-END-MUSE, markers on own lines. Ordinary chat is not forwarded. Unknown delivery is never resent.
## INIT (full recovery)
Read project authoritative docs and memory, verify current branch/PR/task state from real sources, then report task/node/blocker/owner and advance.
## REFRESH (light recovery)
Re-check current task, latest HEAD/PR and blockers from real sources, then continue actual work. A bare continue/confirm is not progress.
## Rules
Reuse frozen design; no redesign. Evidence first: logs, test counts, Git SHAs. Never claim executing/forwarding/PASS without tool evidence. Design changes and major issues go to GPT; routine problems solved autonomously.

## Pre-submit self-check
Before requesting final review, autonomously verify: (1) frozen-design consistency; (2) related methods and call-chain completeness; (3) tests actually assert the claimed behavior; (4) full compile and test on the final version; (5) local commit equals remote HEAD. Do not report completion from stale or unverified evidence.
