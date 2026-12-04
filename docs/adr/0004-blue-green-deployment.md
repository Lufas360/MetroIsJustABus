# ADR 0004: Blue-green deployment on each environment host

Status: **proposed**, 2026-12-04. Implemented and exercised on the DEI staging and production
VMs; accepted when Luís and Miguel (pipeline and infrastructure owners) approve it.

## Context

The brief (p.10) requires "selection and implementation of an appropriate deployment
strategy" and "mechanisms for validating deployments and recovering from unsuccessful
deployments". Lecture T08 compares big bang (recreate), blue-green, rolling, canary and A/B,
and calls big bang unsuitable for modern applications because of downtime and slow rollback.

Until now `scripts/deploy.sh` recreated the whole Compose project: every release stopped
the running version before the new one was checked, and rollback restarted the old images.

Constraints:

- One small VM per environment (2 vCPU, 3.8 GiB RAM, ~2.6 GB free disk). A second set of
  VMs is not available.
- One PostgreSQL database and one NATS JetStream stream per environment hold the state.
- Services find each other by Compose service name (`core-api`, `postgres`, ...), including
  the passenger web proxy.
- No external traffic yet: users reach the stack through stable ports on the host.

## Decision

Use **blue-green on each host**, with a shared data layer and an edge router:

- **Data layer (`metro-data` project, never swapped):** PostgreSQL, NATS, the bus simulator
  (which stands in for real buses that keep one address) and an nginx **edge** router that
  owns the stable ports 8080–8083 and 8085. Defined by `deploy/bluegreen/data.yaml` over
  `compose.yaml`; it reuses the volumes of the earlier single-project deployment.
- **Two application colors (`metro-blue`, `metro-green`):** core-api, notifications,
  telemetry-gateway, payment-mock and passenger-web, from `deploy/bluegreen/color.yaml`.
  Each color has its own Docker network, so service names resolve inside the color. The
  script attaches PostgreSQL and NATS to both networks under their usual names, so service
  configuration is unchanged.
- **Release (`deploy/bluegreen/deploy.sh`):**
  1. start the release in the idle color while the active color keeps serving;
  2. wait for health checks and run `scripts/smoke.py` against the idle color's own ports;
  3. rewrite the edge config and `nginx -s reload` (open connections finish on the old
     workers);
  4. run the smoke checks again through the stable ports;
  5. stop, but keep, the previous color and record the active color and commit.
  A failure before step 3 removes the new color and users never see it; a failure in step 4
  switches the edge back.
- **Rollback:** `deploy.sh rollback` restarts the kept color, smoke-tests it on its own ports
  before switching the edge, verifies the stable ports after switching (switching the edge back
  and stopping the kept color if the post-rollback check fails), and only then stops the
  previous active color and updates the recorded state, in seconds, with no rebuild (T08
  "immutable infrastructure": rollback is redeploying the previous artifact).
- The CI/CD pipeline runs the same script on both environments, so staging exercises every
  production release path first.

## Consequences

- **Zero-downtime releases.** Measured on 2026-12-04 while requesting the web page and an API
  route 10 times a second: blue→green on staging 446/446 and 1,350/1,350 successful requests
  (the second run was a rejected release), production 236/236, local rollback 432/432.
- **Shared database: migrations must be backward compatible.** Both colors use one schema, so
  a release may only add (new tables, nullable columns); removing or renaming happens in a
  later release, after no running version needs it (expand/contract). Rolling back the
  containers never rolls back a migration, so services run SQLx migrations with
  `ignore_missing` so an older binary tolerates newer applied expand-only migrations (while
  still failing on dirty migrations or checksum mismatches on known migrations).
- **Short overlap of background work.** During the pre-switch check both colors run.
  core-api's outbox relay uses `FOR UPDATE SKIP LOCKED`, startup work takes advisory locks,
  and the JetStream consumers are durable and shared by name, so the two versions split work
  rather than duplicate it. Live state is propagated through PostgreSQL notifications.
- **Data layer changes are deliberate.** It is copied once to `<state>/data`; changing
  PostgreSQL, NATS, the edge or the simulator requires updating that copy by hand
  (documented in `docs/vm-setup.md`), because recreating it restarts the database.
- **Client address.** Behind the edge the web proxy sees the edge as the client, so the
  sign-in rate limiter groups all clients together. Acceptable while only the team reaches the
  hosts over the VPN; a public entry point must forward and trust the real address.
- **Resources.** Two colors run together only during a release (~1 minute); the stopped
  color keeps its containers and images for rollback. Old release images must be pruned.
- **Simulator sequence.** On `main` the bus simulator restarts its message sequence at 1
  whenever its container restarts, and core-api ignores positions older than the last one
  stored. Blue-green no longer restarts the simulator on each release; the one-time cutover
  did, and the stale `vehicle_live` rows of the three simulated buses were cleared by hand on
  both hosts. Persisting the simulator sequence (open PR #55) removes the problem.

## Alternatives considered

- **Keep recreate with automated rollback:** simplest, but downtime on every release and the
  new version is only checked after users already depend on it.
- **Rolling, one service at a time:** needs every pair of service versions to interoperate and
  gives no single switch point to roll back.
- **Canary / A/B:** need a traffic-splitting layer and per-request metrics we do not have; the
  team-only traffic is too small to judge a canary.
- **Blue-green across two VMs per environment:** cleaner isolation, but doubles the
  infrastructure we do not have.
