# Consumer Data Model

| Entity | Fields used by passenger web | Rules |
| --- | --- | --- |
| Wallet ticket | Ticket ID, fare type and issuance time from 006 | Belongs to the authenticated passenger. The selected ID comes from the current wallet. |
| Presentation | Session and ticket selection, request lifecycle, transient QR representation | Tied to one selection and session. Clear on close, navigation, logout and account change. Never persist or log the credential. |
| Validation outcome | Ticket association and accepted or rejected result from 007 | Evidence for acceptance. The passenger view neither stores nor determines the outcome. |

Presentation starts closed. Selecting a ticket enters loading. A response for
the current selection transitions to ready, temporarily unavailable, ineligible,
or session/access failure according to the agreed contract. Retry from temporary
failure starts a fresh read of that selection. Opening a different ticket clears
the previous result before loading the new one. Closing or changing sessions
discards the presentation. Opening the view never mutates purchase or usage state.
