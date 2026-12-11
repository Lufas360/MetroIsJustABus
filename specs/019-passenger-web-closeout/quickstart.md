# Validation quickstart

## Setup and baseline

Use Node and the pinned Rust toolchain from the candidate and Docker Compose. Record candidate SHA and PR state. In a disposable project run `docker compose up --build -d --wait` and `python3 scripts/smoke.py`. Use two synthetic passenger accounts and a registered demo validator. Keep credentials outside logs.

## Checks

1. Run web `npm ci`, `npm run lint`, `npm run typecheck`, `npm test` and `npm run build` from `web/`. Install Chromium with `npx playwright install chromium` and run `npm run test:e2e` from `web/`. The default URL is `http://127.0.0.1:8082`. Set `PASSENGER_E2E_URL` for another local port and `PASSENGER_E2E_CHANNEL=chrome` to use an installed Chrome. Set `PASSENGER_E2E_DISPOSABLE_PROJECT` to the dedicated `metro-019-*` Compose project to exercise a real notifications outage. The browser test restores notifications before it checks recovery. Run the Rust formatting, Clippy, workspace tests, build and Python process suite from the [README](../../README.md).
2. Browse map and schedules with and without live data. Follow the [018 quickstart](../018-passenger-journey-and-validation/quickstart.md) for affected/unaffected service, midnight, timeout, empty refresh, cancellation and diversion. Reproduce keyboard and narrow viewport usage.
3. Buy a ride and a pass. Repeat a purchase after a simulated lost response. Verify one issued ticket, a scannable QR, renewal controls and the owner history. Switch accounts and tickets mid-request, verify prior rows disappear and repeat with a second account.
4. Subscribe, receive an inbox alert, mark read and reload. Follow the [017 quickstart](https://github.com/Lufas360/MetroIsJustABus/blob/fb62be588b60305a0eb7899adeea2493d31fcf6f/specs/017-portal-navigation-wallet/quickstart.md) for filter/navigation behavior, notifications outage, intact wallet and recovery. Confirm one recovered notification.
5. For process failures, record fixture readiness, invocation, route status and logs on the exact candidate. Keep tests failed or unverified until rerun passes.

## Remaining acceptance gates

Run these against one recorded candidate SHA after integrating the required 017/018 changes. Keep the acceptance evidence fields from [data model](data-model.md) for every result.

1. **Live disruption case (T006)**: use populated Compose fixtures. Verify the map's live position state, delay and occupancy labels, a cancellation and its closure, and a diversion on both an affected and skipped variant/time window. A missing live producer fixture is an external blocker; record its owner and leave the case unverified.
2. **Accessibility and recovery (T013/T014)**: at desktop and narrow viewport, traverse shared navigation, map, journeys, wallet and inbox with keyboard. Record focus order/visibility, accessible names, contrast, overflow, loading/empty/error/offline/retry behavior, and ensure checkout retry does not duplicate a purchase. Fix only confirmed passenger-web defects and rerun the affected browser cases.
3. **Hosted browser CI (T015)**: run the committed Chromium job after Compose smoke. Tie the workflow URL and result to the tested SHA. Inspect failure artifacts for credentials, signed QR values and private passenger content.
4. **PostgreSQL process failures (T016)**: with CI-built binaries and a fresh PostgreSQL stack, run the two previously failing tests serially: `test_live_routes_answer_without_nats` and `test_the_process_serves_the_configured_timetable` in `tests/test_services.py`. Record image/SHA, command, readiness, migration and seed counts, config, statuses and logs. Compare a populated catalog with an empty one, determine the responsible owner, and rerun after resolution. Do not mix debug and release database fixtures.
5. **Full gates and demo (T017/T018)**: on the integrated SHA, run every README web, Rust format/Clippy/unit/doc/workspace, process, Compose and browser gate. Rehearse journey, purchase, validator history and inbox recovery, including a real camera scan of the displayed QR with the validator owner. Hardware or CI that is unavailable remains unverified with an owner and next step.
6. **Independent acceptance (T019)**: reconcile 017/018 evidence, request an independent review against SC-019-01–04, address findings, and record reviewer and reviewed SHA. Mark tasks complete only after evidence exists; PR merge and approval status must reflect GitHub, not local state.

## Guião de demonstração

1. Abre o mapa e os horários. Pesquisa a viagem usada na fixture de cancelamento e confirma que o aviso aparece na viagem certa e desaparece quando o operador o fecha.
2. Entra como passageiro e compra uma viagem simples. Na carteira, abre o bilhete e mostra o QR. Lê o QR num segundo dispositivo com um validador registado e consulta o histórico para ver o resultado, o autocarro e a hora de Lisboa. Usa um bilhete novo para cada ensaio da primeira validação.
3. Cria uma subscrição numa linha e publica um aviso de teste nessa linha. Abre a caixa de entrada, marca o aviso como lido e atualiza a página. O aviso mantém-se em **Todas**.
4. Regista o SHA, os links do CI, o resultado da leitura física e o nome do revisor em `docs/evidence/ai-log.csv`. Mantém as credenciais e o token QR fora da gravação e da evidência.
