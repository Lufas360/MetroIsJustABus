# Research: Passenger Passes, Occupancy and Lisbon Time

## Delivery baseline

**Decision** — Start the implementation on the current `develop` and reuse relevant changes after inspecting their dependencies. The locally available `origin/develop` at `4ec4908` was used for contract and code inspection. Verify the base again before implementation.

**Rationale** — The local checkout and local branches contain work from multiple increments. 009d consumes features 011 and 012. Its specification does not require the 009c inbox or the QR presentation.

**Alternatives considered** — Publishing an existing stacked branch wholesale could bring along QR or unrelated changes. Carry forward only reviewed changes needed for 009d.

## Pass lifecycle

**Decision** — Reuse 006 checkout and recovery, use 011 wallet fields and refresh tickets after renewal cancellation. Treat an unavailable response as uncertain until the service confirms the outcome.

**Rationale** — The original purchase key protects against duplicate charges. The server serializes cancellation and renewal and owns validity and renewal state. The 011 interface document on the local reference still carries a draft heading. Confirm the applicable producer review and behavior on the implementation base.

**Alternatives considered** — Optimistic renewal disable can misstate an uncertain result. A new purchase path would duplicate established recovery behavior.

## Occupancy

**Decision** — Use 012's additive live field, keyed by dated trip. Treat absent, null or unrecognized values as unavailable.

**Rationale** — Snapshots and trip events already carry the coarse level. This preserves existing browsing when the field is absent and avoids requiring a second request for each marker.

**Alternatives considered** — The standalone occupancy endpoint remains useful for an explicit lookup and contract verification. Computing occupancy in the browser would require staff data and move business rules away from the producer.

## Lisbon time

**Decision** — Use explicit browser time-zone formatting for absolute instants and default Lisbon calendar dates. Preserve the published service-date string as its own value. Qualify repeated local clock times with their UTC offset and order by instant.

**Rationale** — Existing passenger views already use Lisbon formatting in places. A service date can differ from the civil date after midnight. Two UTC instants can share the same local clock label after the autumn transition.

**Alternatives considered** — The device time zone differs for travellers. Sorting formatted strings loses the repeated-hour ordering. Deriving every service date from a display timestamp loses the producer's service-day association.

The merged 011 PR #128 describes its Plan gate T002 as open. Its merge establishes availability on the inspected base, while contract approval still needs confirmation from the recorded review trail. Capture that evidence during the candidate baseline check. Preserve legacy checkout intents as single-ride intents when adding an immutable fare selection. Existing schedules already cover some midnight cases; the departure board currently groups by local date and hour, so that grouping needs the offset to distinguish repeated hours.

## 2026-12-09 contract approval verification

The inspected local develop reference was 4ec4908. The 011 passenger HTTP contract is `specs/011-passes-renewal/contracts/pass-api.md` under /api/v1. Its last path commit on that reference is `6eaaf55f4bbe8f1e0e4c56c0b6aeb599ca35a26e`; its blob `3cb1a529cfa750d29787398a79a1569e37a2857a` matches the final head `f90e0330d089835b989c01c51a66f979dae3e27c` of [PR #128](https://github.com/Lufas360/MetroIsJustABus/pull/128). The contract still says Draft for review. The 011 specification and model on develop define PAS-018. The PR description still marks its Plan gate open. GitHub issue searches for passes-renewal and 011 renewal returned no corroborating issue.

| Affected owner | Evidence and scope | Disposition for the passes gate |
| --- | --- | --- |
| Miguel Santos (011, 006, 002, 007) | The repository 011 plan and PR #128 record his approval of the 011 design decisions on 2026-12-05. | Owner decision verified. Approval from other owners remains separate. |
| André (009d consumer) | PR #128 requests review of the ticket and ticket-type fields. No dated approval of the passenger HTTP contract was found in the PR discussion or issue search. | Pending verification for the applicable HTTP revision. |
| Simão (core-api and contracts) | His [2026-12-05 comment](https://github.com/Lufas360/MetroIsJustABus/pull/128#issuecomment-7445960694) concerns migration numbering. | Pending verification for the core/API contract changes. |
| Luís (007/010) | His [2026-12-06 review](https://github.com/Lufas360/MetroIsJustABus/pull/128#pullrequestreview-6211513606) is APPROVED and covers validation, Compose and the two fixes, with approval conditional on remaining CI jobs. | Scoped review verified. It does not record passenger consumer approval or establish the CI result. |
| Ivo (008 and payment contract) | His [2026-12-06 review](https://github.com/Lufas360/MetroIsJustABus/pull/128#pullrequestreview-6210682832) accepted the event interface in its stated scope and explicitly excluded purchase and web. GitHub marks it DISMISSED. | Historical event review verified. Broader 011 payment and event gate disposition is unverified. It does not independently block US2 or US3. |

The full passes approval is unverified. Before T004–T006, the affected owners must confirm or point to existing dated agreement on the applicable revision and record its scope. The merge of PR #128 is evidence of availability only. Record any later confirmation in the evidence log with owner, date, revision and source. If the candidate base changes the contract, verify the applicable revision again. Documentation and independent work can proceed under T002.

For occupancy, the 012 plan records Luís's H4 approval on 2026-12-05 in [PR #112](https://github.com/Lufas360/MetroIsJustABus/pull/112#pullrequestreview-6205426042) and states the applicable single-review rule. The /api/v1 occupancy HTTP contract on the inspected base has path commit `be66a11750723ee2a7d8367ebc12b9574af48b1f`. André's [2026-12-06 review on PR #130](https://github.com/Lufas360/MetroIsJustABus/pull/130#pullrequestreview-6211677783) explicitly supports the public projection for passenger web and is marked DISMISSED. Treat that as historical scope confirmation. The recorded 012 Plan approval is the gate evidence. Confirm compatibility on the candidate base and retain separate producer and normal live-map validation as required by T008–T012.

US3 consumes the existing 001 and 004 time contracts. It can proceed after T001 and the applicable T002 compatibility check. Neither US2 nor US3 needs to wait for the passes gate. Coordinate T015 with any in-progress changes to the same files and recheck wallet validity when the new pass fields are integrated.

### 2026-12-09 passenger consumer disposition

**Approved for the 009d passenger consumer scope.** Codex completed this source review at André's explicit request and recorded the disposition on his behalf in the 009d documents. It applies to the /api/v1 passes contract blob `3cb1a529cfa750d29787398a79a1569e37a2857a` (PR #128 final head `f90e0330d089835b989c01c51a66f979dae3e27c`). This disposition supersedes the pending André entry in the historical verification table above.

Reviewed catalog products and prices, compatibility of additive fields, reuse of the 006 purchase and idempotent recovery flow, wallet visibility and validity, authenticated cancellation and PAS-018. Cross-checked the 009d consumer contract against the 011 specification and the producer cases in `services/core-api/tests/pass_cancel.rs` and `services/core-api/tests/pass_renewal_unknown.rs`. The latter covers a paid extension after cancellation while renewal stays off. The short cancellation table in pass-api.md should be read alongside PAS-018 for that case, as documented in the 009d consumer contract.

This was a source review. No tests were run. The overall T002 passes approval remains pending confirmation of the applicable producer-side agreement, including Simão's scope. Independent acceptance and review gates still apply.

### 2026-12-09 producer disposition

**Approved for the 009d passes HTTP producer scope.** Source: Simão's message supplied by André on 2026-12-09. Simão reviewed the #128 interface in core-api and contracts and confirmed that the shared API types match pass-api.md, including the default for kind, optional valid_until and renewal, and the uniform 404 for non-owned tickets on renewal cancellation. The applicable pass-api.md blob is 3cb1a529cfa750d29787398a79a1569e37a2857a on the 009d base cb945cb, matching #128 final head f90e033.

This approval supersedes the pending producer disposition above. Together with André's consumer approval it closes T002 for the 009d HTTP integration. The independent acceptance and review gates still apply.

## US1 refinement decision

**Decision** — Reuse the 006 recovery path in TicketPage, store the chosen fare with the original purchase intent and reconcile lost renewal-cancellation responses through the wallet.

**Rationale** — The existing client looks up the order and submits the same purchase intent if the order is absent. The approved 011 contract adds catalog and wallet fields and an idempotent cancellation route. The previous passes work provides reusable UI and fixtures, but its cancellation error path needs a wallet read before offering retry.

**Alternatives considered** — A new checkout client would duplicate the existing recovery path. Optimistic cancellation could report an unconfirmed state as final. The earlier reference to pending producer approval above is historical and was superseded by Simão’s dated disposition.
