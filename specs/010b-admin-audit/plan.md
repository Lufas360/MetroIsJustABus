# Implementation Plan: Administrator audit page

**Branch**: `010b-admin-audit` (proposed) | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Status**: Ready for review after the 2026-12-05 owner scope approval. Formal named `review-spec` is the next gate. Contract/constitution Plan review and workflow `review-plan` follow. See [Plan decision brief](plan-review.md).

## Summary

Implement the admin-only audit view using 013's read projection and #93's event additions. Preserve exact filters and opaque cursor pagination. Use the existing same-origin proxy and one shared role guard.

## Technical Context

- React, TypeScript, Vite, React Router and Vitest in the existing web application. Use the repository toolchain and same-origin nginx `/api/v1` proxy or Vite dev proxy. Rust/Axum core and PostgreSQL are existing producers.
- Bounded page size, lazy change-detail display, transient audit state. Abort/ignore stale requests. Read controls do not persist data in URLs or local storage.
- No new storage or deployable component. Usability targets follow the feature success criteria. Any effect on backend timing remains measured by the existing producer tests.

## Constitution Check

Draft check before research and after design. Independent web build/deploy (I), requirement/scenario links (II), versioned 002 and feature API consumption with producer and consumer checks (III), explicit permission/failure tests (IV), and actual evidence plus pending human review (V). No proposed constitution deviation. [Constitution](../../.specify/memory/constitution.md).

## Project Structure

- [research.md](research.md) records evidence and outstanding decisions.
- [data-model.md](data-model.md) and [contracts/backend.md](contracts/backend.md) describe consumer state and producer shapes. [quickstart.md](quickstart.md) defines verification.
- [tasks.md](tasks.md) and [handoff.md](handoff.md) identify ordered delivery work.
- Future code owns only `web/src/admin/audit/` and the feature-specific planning documents. The [integration note](handoff.md) covers shared routing, auth, navigation and API plumbing. Planned entry is `/admin/audit`.

## Delivery Design

- Use read-only typed projections, handling absent values and merged event kinds. Do not query account/device APIs for audit labels.
- Keep audit filters in memory. Treat privileged denial as a state purge. Preserve Europe/Lisbon offset from the response, and keep server paging order.

### Dependencies and review

Review exact filter presentation and projection privacy. No backend gap blocks the requested admin audit view; full network before/after details would require another producer contract and are excluded. The focused #59 forward-port on `develop` is the shared routing prerequisite. Its single owner preserves fleet, devices, role guards and session behavior, then registers this page. After the spec and Plan reviews and post-task consistency analysis, module work can proceed with injected transport alongside the forward-port. See [integration ownership](handoff.md). No new event contracts or backend changes are planned.
