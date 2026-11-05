# Development runner and deployment setup

## What exists

Hosted CI builds/tests the bootstrap services and packages the exact tested images.
An optional deployment job consumes this bundle on a dedicated development runner.
No hosts, runner, remote repository, or production deployment have been provisioned
by this scaffold. The service tests currently cover scaffold contracts (health, `501` stubs, the thin
telemetry path), not domain integration or passenger workflows.

## Configure development

1. Provision a dedicated Linux x86-64 development VM. Install Docker Engine and the
   Compose v2 plugin from the [official Docker instructions](https://docs.docker.com/engine/install/ubuntu/),
   plus Python 3, Bash, `sha256sum`, and CA certificates. Use a separate production VM.
2. Register a current GitHub Actions runner from Repository Settings -> Actions ->
   Runners. Add the custom label `metro-dev` and run it as a persistent service.
   Use a dedicated account with Docker access. See
   [GitHub runner setup](https://docs.github.com/en/actions/how-tos/manage-runners/self-hosted-runners/add-runners).
3. Create `/srv/metroisjustabus/development`, owned by the runner account. Keep it
   outside the checkout and runner temporary directory. Keep previous Docker images
   and saved Compose files available for rollback.
4. Create a GitHub `development` environment. Set repository/environment variable
   `DEPLOY_STATE_DIR=/srv/metroisjustabus/development`. Set repository variable
   `ENABLE_DEV_DEPLOY=true` only after the runner and state directory exist.
5. Merge the bootstrap stack into `main`. Check that Rust/container jobs pass,
   then check the development deployment and its health checks. Save the Actions
   run URL and deployed SHA in the evidence log.

The self-hosted runner only receives a deployment job following successful hosted
checks on a push to `main`. PR code runs on hosted runners. Development deployments
are serialized and are not canceled midway. Keep the runner updated for checkout
and artifact action compatibility. Restrict `main` changes to reviewed work.

The development services bind published ports to loopback. For browser access from
another machine, use an SSH tunnel or configure a reverse proxy and TLS in tracked
infrastructure configuration. Do not use GitHub Pages for backend hosting.

## Recovery and limitations

The deploy script validates a SHA and image checksum, loads the tested bundle,
starts the development Compose project, and probes services. If checks fail it
tries to restore the prior SHA with the prior Compose file. A failed first deploy
stops the failed stack. This is an initial recreate deployment strategy with possible
downtime, not a rolling/blue-green deployment.

Record actual deployment, failed deployment, and rollback exercises. A stored
previous image must still exist; do not prune it before proving the next version.
Deployment bundles are only built on pushes to `main` and kept 7 days. Archive release/evaluation bundles for longer-term
evidence. Health probes currently establish process availability only.

## Production work before final delivery

- Choose and document the final deployment strategy in an ADR; small-scale
  blue-green behind a reverse proxy is a candidate if capacity permits.
- Provision production separately using tracked automation such as Ansible and
  Compose. Add TLS, private networking, persistent database volumes, backup/restore,
  secret injection, and structured logs/metrics.
- Promote the tested development artifact, identified by successful Actions run
  and full SHA, rather than rebuilding from a moving branch. A future GHCR digest
  can replace the Docker archive without changing this principle.
- Add a production workflow/environment with a deliberate release gate and deployed
  domain acceptance tests. Check GitHub plan support for private-repository environment
  protection before relying on required reviewers.
- Validate rollback and compatible database migrations with real persistent data;
  reverting a container does not revert its database migrations.
