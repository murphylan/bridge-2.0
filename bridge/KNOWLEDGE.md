# Bridge Knowledge

Verified, reusable project experience. Formal rules live in AGENTS.md and
design docs; task state lives in the task API. This file is experience only.

## Unknown messages must not block the queue head
- Status: verified
- Scenario: a delivered-confirmation Unknown at the head of a FIFO channel
  blocked all later messages (2026-12-26 trial).
- Verified cause: single in-flight acknowledgement with no bounded
  reconciliation or isolation path; the failure reason was discarded.
- Correct method: persist intent before send, reconcile read-only for a
  bounded window, then park the record and acknowledge to release the head;
  never blindly resend Unknown, never count parked as delivered.
- Boundary: Bridge 2.0 message channel; confirmation standard unchanged.
- Evidence: PR17 merged 518f4d5, docs/features/F02-PATROL.md D01-D05.

## Device channel offline does not stop authorized GitHub work
- Status: verified
- Scenario: Mac paired-device channel offline 2026-12-26 15:30-16:00 while
  Bridge communication stayed up; local file/shell entry unavailable.
- Verified cause: device connection state separate from Bridge runtime;
  exact device-side cause unknown.
- Correct method: read frozen design and current files via authorized
  GitHub, prepare the change, and implement through the local channel once
  recovered; never claim local acceptance that did not run. Connector writes
  need per-call approval — prefer the local gh channel when available.
- Boundary: pure documentation changes; runtime/local verification still
  needs the local channel.
- Evidence: 0017 PR23 merged 9a0cafd7 after channel recovery.

## Nudge backlog replay
- Status: pending verification
- Scenario: about 32 nudge messages arrived within about 4 seconds at
  2026-12-26 16:00:32-35 CST after the device-channel outage.
- Verified cause: unknown; backlog replay without coalescing is a hypothesis.
- Next verification: 0018 mandatory acceptance — backlog keeps only the
  latest nudge, expired nudges are not replayed; preserve scene evidence.
- Boundary: do not change patrol/nudge configuration without authorization.
- Evidence: session timestamps 2026-12-26; GPT ruling 2026-12-26.
