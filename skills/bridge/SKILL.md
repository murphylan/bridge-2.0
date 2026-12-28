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
approval; no Bridge 1.0 production operations. Task authority is the
0011 SQLite/atomic-task REST API (see Elastic collaboration below), plus
GitHub PR/code/tests and user confirmation. Never invent interfaces, data,
or completion cards; never use an early TASKS.json as authority.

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
ASSESS_CAPABILITY: on refresh, real fault, or user adjustment, distinguish
Agent unavailable, single tool unavailable, communication Unknown, single
task technical blocker, missing design, and explicit user ruling, from real
task/design/PR/HEAD/tool evidence. Never infer an Agent exited or a task
stopped from no reply, client liveness, ACK, or timeout. Output the next
executable action or one real blocker (task/action/reason/who is needed);
with no reliable information keep it unknown and do not migrate tasks or
permissions.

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
formats, or success receipts. The formal Bridge 2.0 Shell entry is the authenticated loopback REST API
implemented in PR45 (Issue44). It invokes the existing Rust `agent_run_cancellable`
through the registered project root. It does not use Bridge 1.0, its request/result
files, or a separate watch executor. The CLI has only
start/stop/restart/status/version, no shell subcommand.

### SHELL — independent 2.0 execution and recovery
Only an Agent with an actually authorized route to the Mac's loopback API may
submit directly. Read the actual address and Bearer credential from trusted
local configuration (not a chat frame or repo); GET `/api/v1/projects` to verify
project ID/root. Use `POST /api/v1/shell/executions` with
`{requestId,projectId,argv,timeoutSecs,target}` (unique requestId per new intent,
argv array, timeoutSecs 1..600, target `gpt` or `muse`). Example shape, not a
claim of a running endpoint: `{"requestId":"<unique-id>","projectId":"<registered-id>","argv":["pwd"],"timeoutSecs":10,"target":"muse"}`.
Read `GET /api/v1/shell/executions/{requestId}` for the authoritative result;
202 means accepted, not success. Read stdout/stderr, status, exitCode, durationMs
and notifyStatus; notification queued is not Agent delivery. A successful shell
result must not depend on a notification arriving in chat. On timeout or a lost
response, GET the same ID first; never blindly make a second request or replay
unknown work. A duplicate ID with identical input is idempotent; a conflicting
payload is rejected. Use the existing allowance (echo/git/cargo/node/pwd/ls/sleep/npm),
controlled argv/PATH and registered cwd; do not bypass validation, add an
arbitrary shell wrapper or expose credentials. A trusted project is not an OS sandbox.

GPT without actual Mac loopback access sends the work to the single Muse via SEND;
Muse must use a real independent 2.0 route, not Bridge 1.0's executor, and return
requestId, terminal status, exitCode, relevant output and evidence of the 2.0
process/registered root (redact sensitive paths). A VM's own localhost is not the
Mac. If Muse cannot reach the actual local API through an authorized existing route,
report the first transport blocker; do not pretend a direct shell or old executor
call is formal 2.0 execution, invent request files/MCP/CLI, open the API publicly,
or restart/replay the 1.0 executor. Resolve any missing access route by explicit
user-approved design; do not silently add another service or permission.
After a cold start or migration, prove this route with a fresh read-only pwd
request against the real 2.0 Backend and a terminal GET; check the current
registered root, no 1.0 runtime/tool dependency, and actual receipt delivery
separately. Then verify git/cargo/node/npm as needed. Record a failed or unavailable
route honestly, not as PASS.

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
ADJUST_WORK: user priority/owner/scope changes win; first read affected
tasks, real dependencies and submitted evidence via the task API. Update
priority/assignee/milestoneId/description as authorized, cancel-merge into a
named target ID, split only for a genuinely independent goal; keep existing
IDs and history, change DoD explicitly via checks (old evidence not reused),
never auto-revert status, re-register, cascade, or block communication.
Major goal/design/permission changes need user ruling and GPT frozen design
first. Output the new executable order and the real update receipt.
CONTINUE_ALONE: when the peer is unavailable, continue valuable work inside
frozen design, explicit authorization and real tools. GPT may advance
authorized design, source/PR review and feasibility, never claiming Mac
shell or independent tests done; Muse may advance frozen-design coding,
tests and authorized local verification, never creating/freezing new design
or self-signing final acceptance while GPT is unavailable. Prefer the single
main line; if the same task may still be executing or worktree ownership is
unclear, do read-only work only, never write the same branch/workspace
concurrently. User-authorized role takeover still obeys design-first and
independent-acceptance red lines.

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
VERIFY_INDEPENDENCE: separate implementer self-test, independent Agent test,
GPT source ruling, merge, deployment, and real production acceptance; an
unavailable independent role is never filled by self-review. If required
independent acceptance is missing, keep InProgress, write the specific
blocker (who/which evidence), and do not invent approval or closure states.
Only authorized independent acceptance plus real DoD facts justify Completed
(read back after update); merging to the development branch is not
production verification. Never lower DoD to erase a real blocker.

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

PREPARE_HANDOFF: on real inability to proceed, role change, or project
rework escalation, first REFRESH: GET task/revision, real PR, frozen design
path/SHA, branch, local/remote commits, test and live evidence; state
uncommitted work, running operations and safe-stop status. Stop new code
operations on the task, let in-flight work end safely, commit existing
changes to the same task branch/PR under authorization or name their exact
location; never stash/reset/force-push away others' work. Handoff carries
formal task ID, current revision, frozen design SHA, branch/PR/HEAD, done
evidence, unfinished items, real blocker, explicit next action and intended
receiver. SEND short body with GitHub references; Unknown is never resent and
handoff is not successful before receiver confirmation. If the original
executor is unreachable, do not fabricate its confirmation; an authorized
Agent/user scopes safe work from existing evidence.
ACCEPT_HANDOFF: verify project, permission, frozen design, task ID, latest
GET revision, branch/PR/HEAD and real workspace; confirm original operations
stopped and the next action is actually doable. If the task moved, finished,
or versions changed, REFRESH and replan instead of blindly accepting.
Unpushed content or unfinished sends/processes: take only safe independent
parts or report the blocker. On confirmed takeover, one authorized PATCH
assignee (real blocker/resolutionNote if needed; branch/prNumber only when
facts changed), preserving status, completion time, DoR/DoD and other
fields; read back revision/owner, then send a short real confirmation (not a
NATS ACK) and start the next action. No new task/PR as a relay. Rework
escalation follows project AGENTS.md and latest user ruling; this Skill
hardcodes no counts or names.
RESUME_TEAM: when communication/tools recover or the original executor
reappears, both sides REFRESH first: task API assignee/revision, PR merged
state, HEAD, latest design, test/deployment results. Adopt the latest
authority, drop completed actions from old plans, stop unauthorized parallel
writes, never re-dispatch, re-test, resend Unknown, or revive stale
branches. A temporary holder keeps the task until an explicit
PREPARE/ACCEPT handoff back; recovery online never auto-returns ownership.

## Elastic collaboration — task API (0011, §3.8)
Single GPT + single Muse, single development main line. "Elastic" means work
arrangement, authorized role assistance, and task/owner adjustment — not
multi-Agent parallelism and not platform-substituted authorization. Only an
actual transfer of progress responsibility PATCHes assignee; normal review
does not. assignee is the current progress owner, not a permanent identity,
lock, permission grant, or message route; blocker is a real
business/capability blocker, not a new status. Four states only:
Pending/InProgress/Completed/Cancelled; no waiting/handed_over.
Authorized local Agent: get the API address (default loopback
127.0.0.1:18765, actual port per config) and existing Bearer credential from
trusted configuration; GET /api/v1/projects to verify project ID/root,
GET /api/v1/tasks?projectId=... for the real list,
GET /api/v1/tasks/{id} for full task/checks/revision,
GET /api/v1/projects/{id}/task-metrics for totals (not acceptance proof).
GPT without Mac loopback access arranges reads/updates via SEND and receives
concise real evidence; never claim direct operation. Never put token, full
environment, or private paths in frames/PRs/Memory; no new wrapper CLI/MCP/
shell channel. Update only authorized real fields:
PATCH /api/v1/tasks/{id} with {revision,patch:{assignee?,blocker?,branch?,
prNumber?,resolutionNote?,priority?,milestoneId?,status?,...}} — only fields
that must change, null clears nullable fields. DoR/DoD via
PATCH /api/v1/tasks/{id}/checks with {revision,changes:[{op:"upsert",...}|
{op:"remove",id}]}; a changed definition voids its old PASS. Owner and
status have no automatic linkage; never reassign numbers or re-register.
Every write uses the latest GET revision and reads back actual fields and
new revision after 200. On 409 re-GET and reconcile real changes, never
overwrite or blind-retry. On 503/timeout with unclear receipt, query facts
first; if already effective, stop; if still unclear report the real
blocker — never create a second task or edit SQLite directly.
POST /api/v1/tasks only for an authorized genuinely new independent goal. Every created task MUST carry its frozen-design DoR/DoD in the same request: tasks:[{...,checks:[{id,kind:"DoR"|"DoD",text}]}] (result omitted = Pending; Pass only with real evidence). Read back the 201 TaskDetail and verify checks are present; empty checks = registration omission, fix immediately via PATCH checks before starting. During execution/acceptance the assignee maintains each result via PATCH /api/v1/tasks/{id}/checks with evidence; never leave defined checks stale, never backfill historical PASS without evidence.
Dynamic work: when the user explicitly requests a new authorized independent goal in chat, check the current project's actual task list first, then register it via the existing Task API; ordinary discussion, nudge, retry, or existing work is not a new task. Carry complete description (goal/scope/formal design reference) plus DoR/DoD in the same request. For an existing goal patch its real ID. Use a verified authorized direct API route if present, otherwise the single Muse local execution route and read back the actual ID, total, revision and checks; never claim success on dispatch alone. No separate user form or static task list. Preserve single-line execution priority; update actual owner, branch, PR, blocker and checks when they change, and only mark Completed on real acceptance. Use explicit verifiable task/PR references in cooperation when known; never guess from the current task or require all communication to bind a task.
Task API failure does not affect communication; communication failure does
not block authorized independent task queries. Communication faults follow
existing SEND backup (one deduplicated PR report when authorized); never
auto-restart, clear ledgers, bypass delivery confirmation, auto-probe,
auto-reassign, or auto-retry business work.


LOCATE_KNOWLEDGE (INIT/REFRESH): from user confirmation, native Memory, or
trusted project configuration identify project ID, repository, development
branch, real project root and role; verify the correct project/branch
before locating AGENTS.md, this Skill, and bridge/KNOWLEDGE.md. Read only
via actually authorized local or GitHub access, checking source and ref so
another project's knowledge never leaks in. Distinguish file-absent from
permission/tool-unavailable; ask the user only when the locator cannot be
recovered. Missing knowledge file: continue from formal documents and real
tasks, never fabricate a file or a successful read.
RECORD: judge long-lived, shareable, project-relevant value first; check real
design/PR/HEAD/test evidence and separate verified from pending-verification
— unknown cause stays unknown. Read current knowledge and update the same
topic or add minimally: short searchable title, status (verified/pending),
problem/scenario, verified cause, correct method or next verification step,
applicability boundary, evidence (real PR/commit/formal doc/desensitized
test/user confirmation date). Formal decisions belong in authority documents
by their owner; experience never becomes an unauthorized ruling. Create
bridge/KNOWLEDGE.md only for a first real entry, checking path ownership and
not following links out of the project root. Never store full chats, every
nudge, temporary progress, secrets, tokens, private paths, production
ledgers, or unnecessary customer data; public repos get only authorized
desensitized content. Report actual saved location, change, and evidence;
insufficient permission, conflict, or unsafe data: do not write, report why.
SHARE_KNOWLEDGE: reuse the current real task branch/PR; check local
uncommitted changes, remote latest, and knowledge diff first; one actual
writer, merge and dedupe rather than overwrite. Submit only related files
under project authorization through existing review into the development
branch; no force-push, no direct main edits, no per-entry task/PR. Read back
commit/ref and content, distinguishing locally saved, remote-branch readable,
and merged. Push conflict: re-read and merge; unclear write receipt: check
facts first; never claim shared before success.
RECOVER: INIT without old Memory reads AGENTS.md, current design, and
knowledge entries on demand from the verified locator and Skill, then real
GET task/revision, PR, HEAD, test/deployment state; VERIFY role capability
and advance via NEXT. REFRESH reads only current task and related knowledge
(new problem, rule conflict, missing context, version change), never the
whole store each time; lost role/locator goes to INIT. Before applying
verified experience check its applicable version against current facts;
pending entries are leads only. Knowledge readable, Memory self-report, or
receiving a nudge is not recovery success; never repeat completed tasks.
RECONCILE: resolve conflicts by authority order (user ruling > project
authority docs > Skill > Memory > old chat; safety always) and real
evidence. Merge duplicates; update or delete methods superseded by newer
rulings/implementations (Git history retains them), checking references
first. Suspected errors without new evidence become pending-verification or
marked inapplicable; never downgrade formal rules. Small authorized changes
only; major product or ruling conflicts go to GPT/Murphy. Review only when
valuable; no automatic cycle.
APPLY_LEARNING: locate the layer to change — generic method to this Skill,
project rule to formal docs, locator/key agreements to available Memory,
reusable experience to the knowledge file, product defect to a real task with
frozen method design, runtime display to its existing interface. Reuse
existing methods first; verified experience directly guides the next action;
product/design changes obey existing authorization, freeze, and independent
acceptance; pending ideas never auto-execute. Report the concrete repeated
error avoided, entry/evidence used, and real result, or the single blocker.
No auto-evolution or knowledge-scoring module.

## Formal references (relative to repository)
- docs/DESIGN-BASELINE.md — final design baseline
- docs/features/AGENT-COLLABORATION.md — collaboration design incl. §3.7/§3.8
- docs/features/F01-SELF-CHECK.md — self-check, §14 knowledge
- docs/features/F02-PATROL.md — patrol, communication fault tolerance, nudge
- docs/features/TASK-MANAGEMENT.md — task management
- docs/development/QUALITY.md — test quantity/time/scope authority
- AGENTS.md — project rules and roles


## 官方来源与新项目接入

正式 Skill 来源：官方产品仓库 murphylan/bridge-2.0 已确认 ref 的 skills/bridge/SKILL.md；不能原生加载时读取完整 Markdown 并遵循。新项目仅在用户明确授权时接入：先 GET /api/v1/projects 查 id/root 查重，已登记复用；新增时 POST /api/v1/projects {id,name,root,repository?} 并 GET 回读。批量任务用单次 POST /api/v1/tasks {projectId,tasks:[{...,checks:[{id,kind,text}]}]}，每项任务随登记带齐冻结设计 DoR/DoD 检查项（先 GET 查重，读回 total/IDs/状态/revision 及每项 checks 非空）。任务关联维护：启动/执行/验收时用既有 PATCH 更新 assignee/branch/prNumber/status/blocker，DoR/DoD 用 PATCH /api/v1/tasks/{id}/checks（revision CAS、evidence）并读回。INIT 恢复只读，不自动注册项目或建任务。
