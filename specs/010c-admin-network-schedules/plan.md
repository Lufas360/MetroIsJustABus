# Implementation Plan: Staff network and schedule editing

**Branch**: `010c-admin-network-schedules` (proposed) | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Status**: Implementation authorized by the owner on 2026-12-05. Independent Plan, contract and code review are pending on the implementation PRs. See [handoff](handoff.md).

## Summary

Deliver complete staff search and typed editors for all five network and schedule record kinds in the first release. Use the proposed staff search GETs for discovery and existing 005 detail and mutation routes for management.

## Technical Context

- React, TypeScript, Vite, React Router and Vitest in the existing web application. Use the repository toolchain and same-origin nginx `/api/v1` proxy or Vite dev proxy. Rust/Axum core and PostgreSQL are existing producers.
- Five editor forms over a common resource detail model. Load dependent records by ID. Serialize actions per active record and preserve drafts through write conflicts. Search reads the existing core dataset. No new deployable component.
- No new storage or deployable component. Usability targets follow the feature success criteria. Any effect on backend timing remains measured by the existing producer tests.

## Constitution Check

Draft check before research and after design. Independent web build/deploy (I), requirement/scenario links (II), versioned 002 and feature API consumption with producer and consumer checks (III), explicit permission/failure tests (IV), and actual evidence plus pending human review (V). No proposed constitution deviation. [Constitution](../../.specify/memory/constitution.md).

## Project Structure

- [research.md](research.md) records evidence and outstanding decisions.
- [data-model.md](data-model.md) and [contracts/backend.md](contracts/backend.md) describe consumer state and merged producer shapes. [staff-search-proposal.md](contracts/staff-search-proposal.md) documents proposed routes, access, paging and error semantics. [backend-dependency.md](backend-dependency.md) scopes the separately reviewable producer work. [quickstart.md](quickstart.md) defines verification.
- [tasks.md](tasks.md) and [handoff.md](handoff.md) identify ordered delivery work.
- The UI slice owns `web/src/admin/network/` and the feature-specific planning documents. The [handoff](handoff.md) records the shared routing, auth, navigation and transport seam. Planned entry is `/admin/network`.

## Delivery Design

- Browse and search the full staff inventory by kind, status and text, with timetable filters as applicable. Page with server cursors, cancel or disregard old queries, and refresh after mutations. Open each result using 005 staff detail for the current version and values. Use 001 for existing public views and source attributions.
- Allow editing raw elapsed time and explicit unknown arrival. Surface prospective-network validation problems. Use dependency links and explicit, resumable retirement/replacement steps rather than cascading calls.

### Dependencies and review

Required dependencies are the [staff search producer slice](backend-dependency.md) and focused forward-port of relevant draft #59 shared shell, fleet and device changes on `develop`. The producer and shell can be reviewed independently. The 010c UI uses the search contract and shared transport seam with injected fixtures. The shell owner wires 010c and confirms browser acceptance on the integration base. [Handoff](handoff.md).
