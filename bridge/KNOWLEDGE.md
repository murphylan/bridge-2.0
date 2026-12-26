# Bridge Knowledge

Verified, reusable project experience and explicitly pending observations.
Formal rules live in AGENTS.md and design docs; task state lives in the
task API. This file is experience only.

## Unknown messages must not block the queue head
- Status: verified
- Scenario: a delivery-confirmation Unknown at a FIFO queue head blocked
  later messages in the same target queue (2026-12-26 trial).
- Verified cause: the unacknowledged head with no bounded reconciliation
  or isolation path prevented progress with max_ack_pending=1.
- Correct method: persist intent before send, reconcile read-only for a
  bounded window, then persist the parked record before acknowledging to
  release the head; never blindly resend Unknown, never count parked as
  delivered. Keep the other direction independent.
- Boundary: Bridge 2.0 message channel; confirmation standard unchanged.
- Evidence: PR17 merged 518f4d5, docs/features/F02-PATROL.md D01-D05.

## Device channel offline does not stop authorized GitHub work
- Status: verified (the outage report and remote PR activity are distinct facts)
- Scenario: on 2026-12-26 during 0017, Muse reported that the Mac device
  channel was offline while Bridge communication was normal; local sync
  and editing were unavailable.
- Cause: exact device-side cause and recovery time not established.
- Correct method: read frozen design and current files via authorized
  GitHub, continue safe remote work within role and permissions, and use
  the actual local channel for required local checks when available.
  Never claim local acceptance that did not run.
- Boundary: local verification requires actual local access; a successful
  remote PR alone does not prove the device channel recovered.
- Evidence: 0017 outage report; PR23 merged 9a0cafd7.

## Suspected nudge backlog replay
- Status: pending verification
- Scenario: reported approximately 32 nudge messages within about 4
  seconds on 2026-12-26 at 16:00:32–35 (reported local time).
- Cause: unknown; backlog replay without coalescing is a hypothesis.
- Next verification: 0018 mandatory acceptance — keep at most the latest
  currently valid nudge candidate, never replay expired triggers; preserve
  scene evidence and check actual sends against client display.
- Boundary: normal communication and in-flight Unknown are not discarded;
  do not change patrol/nudge configuration without authorization.
- Evidence: 2026-12-26 report and docs/features/F02-PATROL.md 0018
  supplemental acceptance ruling, c06a7af.
