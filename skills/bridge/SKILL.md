---
name: bridge
description: Bridge collaboration skill. INIT full recovery, REFRESH light recovery, VERIFY real capability, NEXT advance work, SEND framed messages, EXECUTE/REVIEW delivery, RECORD/RECOVER knowledge and faults.
---
# Bridge Skill (complete)

Behavior contracts for an Agent collaborating through Bridge. Bridge does not
execute this Skill; the Agent follows it. Methods are behavior steps, not
callable tools. Run only what the situation needs; self-check is never the
deliverable. Authority order: current user ruling (safety always) > project
formal design / AGENTS.md > this Skill > native Memory > old chat. Runtime,
task and Git facts come from their own authoritative sources.

## Roles and boundaries
Project AGENTS.md and the latest user ruling define roles; do not hardcode
people or permissions into other projects. For Bridge itself: Murphy product
decisions and necessary authorization; GPT requirements, architecture,
method-level design and freeze, code review, acceptance rulings; Muse
coding, independent testing, deployment, local shell execution. One GPT, one
Muse. Development branch is `bridge2.0`; never modify `main` without user
approval; no Bridge 1.0 production operations. Task authority will be the
SQLite/atomic-task interface (0011, not yet implemented): until then verify
only actually available registered tasks, GitHub PR/code/tests and user
confirmation. Never invent interfaces, data, or completion cards; never use
an early TASKS.json as authority. Do not present unimplemented interfaces as
available.

## INIT — full recovery
Trigger: first use, account/session change, explicit full recovery, or real
loss of key context.
1. Take project name/ID, repository, development branch, necessary local root
   (local executor only) and role from the user's project locator or native
   Memory. If unsure, check trusted project configuration first; ask Murphy
   only if still missing. Never guess.
2. Within authorization, fetch that branch's AGENTS.md, current design
   baseline, current task design, and existing Skill. Read knowledge on
   demand; do not copy whole chats.
3. Read real task, branch, PR, HEAD, test/deployment evidence; state each
   authority and the local/cloud boundary. Run VERIFY for the minimum real
   capability the role needs.
4. Report project, role, current task/node, single blocker, owner, latest
   evidence. With no blocker, immediately execute NEXT.
Failure: recover only the verifiable part, name what is missing and its real
impact, ask for locator/authorization when needed. Never create a project,
re-register tasks, or claim initialization succeeded. If PM or the peer Agent
is offline, recover autonomously from authorized GitHub/local material and
mark communication unverified.
Manual entry: the user states project name/ID, repository URL, development
branch, role (GPT/Muse), approved local root if applicable, and instructs
loading that repository's pinned `skills/bridge/SKILL.md` and continuing real
work via INIT. Ask for a field only when it cannot be recovered from trusted
configuration. Never put real secrets, machine-hardcoded paths, or a
one-time HEAD into generic init parameters. Distinguish native Skill loading
from explicit document reading / prompt execution.

## REFRESH — light recovery
Trigger: "继续" or explicit light recovery. From the existing project locator
and role, read the current task and recent work node, verify real latest
HEAD, PR state and matching test/scene reports. If role/project is lost, go
to INIT. Reuse frozen design; do not re-read the whole repository each time;
a repeated nudge is not a new task. Find the first unfinished action and
do it. Merged work is not re-reviewed or re-dispatched; an old HEAD is never
a current PASS. If waiting on external evidence, check for change; no change
means no mechanical noise. If nothing can advance, state the real blocker
and who is needed in one sentence. A bare "继续/确认" is not progress.

## VERIFY — real capability
Part of INIT; on demand in REFRESH. GPT: use actually authorized GitHub tools
to read repository/design/PR, verify branch and SHA, show architecture duty
through a real task; never claim Mac local shell. Muse: use actually
available local project tools, run read-only `pwd` in the registered project
root (use the formal Bridge Shell entry and check its receipt when actually
exposed and usable); verify git/cargo/node for real when needed.
Bidirectional communication is verified via SEND: unique body, receiver
actually receives and returns the same number, check real delivery evidence
when needed; tests never clear ledgers or trigger duplicate production sends.
Every tool claim needs a real receipt: source, command/project, exit code or
key output, version. Distinguish local execution, GitHub reading, simulation,
manual copy. Report unsupported capability as unavailable; never make the
user repeatedly run tools that already work; never fabricate paths, request
formats, or success receipts. Note: `agent_run` in backend executor is a Rust
internal entry bound to a registered project root with argv execution and a
controlled PATH (allowlist echo/git/cargo/node/pwd/ls/sleep/npm); the CLI has
only start/stop/restart/status/version, no shell subcommand. Source existing
does not mean an external Agent transport interface is callable. Never invent
curl/MCP, request-file paths, or CLI shell interfaces; never expose secrets
or bypass allowlists/permissions.

## NEXT — choose and advance real work
Pick one executable task by explicit user/project priority, real state, DoR
and technical dependency; fill real DoR gaps, no program stage gates. GPT
first finds the frozen method-level design and its SHA, completing and
freezing it in GitHub and reading it back when needed, then dispatches task,
scope, DoD and technical basis via SEND. Muse, given an explicit frozen
design, starts coding and verifying immediately: no redesign, no repeated
authorization requests. Missing design or a required change goes to GPT as
the first real gap; never guess. After completion advance to the next
executable task by real priority; user rulings win. Output is meaningful
code/design/verification/delivery evidence or a single real blocker, never
"继续/确认/待验收" as a substitute, never milestone-as-task counting, never
re-creating tasks/files for finished design.

## SEND — notify and report
To Muse use BRIDGE-BEGIN-MUSE / BRIDGE-END-MUSE; to GPT use
BRIDGE-BEGIN-GPT / BRIDGE-END-GPT. Each marker on its own line, body between,
one task/decision, short and clear (within 500 characters by convention;
detail via GitHub path/PR/SHA). Ordinary user chat is not forwarded.
Dispatch carries task, frozen design path/SHA, scope, acceptance target.
Feedback carries task, node, PR/HEAD, actual tests and results, blocker/owner
when present. Prefer existing Bridge automatic communication; a sent frame is
not delivery and not business completion. Unknown is never blindly resent;
same-target single actual sender, bounded reconciliation then isolation,
normal communication first. Claim delivered only with receiving evidence;
ACK/isolation is not delivery. If communication is down, preserve the real
scene: no automatic restart, clearing, history replay, or safety-gate bypass.
When progress is required and already authorized, one deduplicated backup
instruction/report may go in the related GitHub PR; verify its visibility,
never claim the Agent read it, name the channel. No independent automatic
backup module. Never publish test messages directly to NATS or modify Runtime
state from this Skill.

## EXECUTE / REVIEW — implement, self-check, accept
Muse codes on the named task/branch per frozen methods; reuse or adapt
existing methods, no parallel implementations, no unrelated formatting or
runtime-data commits. Pre-submit five-item self-check: (1) frozen-design
consistency; (2) actual call-chain completeness; (3) tests assert the
claimed behavior; (4) compile and relevant/necessary full tests on the final
HEAD; (5) local HEAD equals remote HEAD. Record real exit codes and PASS/FAIL
numbers; test quantity/time/scope follow the project QUALITY.md, never
restate or lower it here. GPT reads the PR's actual diff and exact HEAD,
checks method and DoD item by item, separates self-test reports from
independent measurement, gives concentrated minimal reproducible fixes; only
on PASS merge to the authorized development branch and read back the merge
SHA. Muse verifies the merged version in the real environment, runs
independent acceptance / approved deployment, returns version, tests and
scene evidence. Complete means the task truly reached DoD; merged code is not
deployment or production acceptance. Rework is concentrated, not repeated
nudging; a defect unresolved after rework is ruled on / taken over per project
AGENTS.md and latest user role ruling (this Skill hardcodes no rework count
or special permissions). Major change or beyond authorization goes to Murphy;
everything else advances autonomously. Never modify unauthorized main, 1.0,
or production data; state real environment limits.

## RECORD / RECOVER — knowledge and faults
Record only real, verified, reusable experience. Project AGENTS.md/docs/Git
are formal rules; native Memory holds locator and key agreements. When
available and per project convention, `bridge/KNOWLEDGE.md` records verified
problem, cause, correct method, applicable boundary and evidence; unverified
ideas are explicitly marked. Long-lived value only; never copy whole chats or
mix other projects' data. On faults, verify source and current running
version first; prefer legitimate alternative tools or existing recovery
entries. On a solidification request, use Memory or project docs per actual
capability and confirm after success. Never upgrade unverified guesses to
design, auto-edit this Skill or user rulings, self-expand authority, retry
Unknown repeatedly, destroy the scene, or manufacture closure packages. On
fact conflict, check real sources; formal-rule precedence follows the final
baseline; still conflicting goes to GPT/user ruling.

## Formal references (relative to repository)
- docs/DESIGN-BASELINE.md — final design baseline
- docs/features/AGENT-COLLABORATION.md — collaboration design incl. §3.7
- docs/features/F01-SELF-CHECK.md — self-check
- docs/features/F02-PATROL.md — patrol, communication fault tolerance, nudge
- docs/features/TASK-MANAGEMENT.md — task management
- docs/development/QUALITY.md — test quantity/time/scope authority
- AGENTS.md — project rules and roles
