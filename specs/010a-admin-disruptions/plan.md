# Implementation Plan: Staff disruption console

**Branch**: `010a-admin-disruptions` (proposed) | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Status**: Implementation authorized by the owner on 2026-12-05. Independent implementation PR review remains pending. [Plan decision brief](plan-review.md).

## Summary

Implement the 005 staff lifecycle with a paged list, detail/history and one form model for create and edit. Keep write reconciliation separate from paged reads. Staff sees automatic processing state and understandable operation-specific errors.

## Technical Context

- React, TypeScript, Vite, React Router and Vitest in the existing web application. Use the repository toolchain and same-origin nginx `/api/v1` proxy or Vite dev proxy. Rust/Axum core and PostgreSQL are existing producers.
- One list with cursor traversal, linked detail and one edit form. Fetch line and stop suggestions on demand, use direct planned IDs or explicit trip lookup, cancel stale reads and gate duplicate actions. Use typed conflict payloads and an account-bound in-memory create attempt.
- No new storage or deployable component. Usability targets follow the feature success criteria. Any effect on backend timing remains measured by the existing producer tests.

## Constitution Check

Draft check before research and after design. Independent web build/deploy (I), requirement/scenario links (II), versioned 002 and feature API consumption with producer and consumer checks (III), explicit permission/failure tests (IV), and actual evidence plus pending human review (V). No proposed constitution deviation. [Constitution](../../.specify/memory/constitution.md).

## Project Structure

- [research.md](research.md) records evidence and outstanding decisions.
- [data-model.md](data-model.md) and [contracts/backend.md](contracts/backend.md) describe consumer state and producer shapes. [quickstart.md](quickstart.md) defines verification.
- [tasks.md](tasks.md) and [handoff.md](handoff.md) identify ordered delivery work.
- The slice owns `web/src/admin/disruptions/` and this feature package. The [assembly instructions](handoff.md#shared-shell-assembly) describe the shared routing, auth, navigation and API boundary. The entry is `/admin/disruptions`.

## Delivery Design

- Read staff DTOs and history instead of inferring lifecycle from public disruptions. Use same-key user retry only for frozen create; reconcile all other writes through detail.
- Use the current staff form, list and rows to explain whether the automatic worker is behind, preserve immutable origin, and present dismiss as final. No optimistic status change.

### Dependencies and review

The focused #59 forward-port on `develop` is the shared routing prerequisite. Its single owner preserves fleet, devices, role guards and session behavior, then registers this page. Review filter presentation, close/reopen, the transport seam and same-account replay behavior on the implementation PR. [Assembly](handoff.md#shared-shell-assembly).
