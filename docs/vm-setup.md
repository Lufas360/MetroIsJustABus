# DEI VM setup (staging and production)

How the two DEI virtual machines are set up, how code reaches them, and how to operate
them. Set up on 2026-12-04; the agent log row for that date has the validation evidence.
Passwords and secrets are deliberately not in this file.

## Machines

| Role | Address | SSH alias | State |
| --- | --- | --- | --- |
| Staging | DEI private network | `metro-staging` | Development environment; its GitHub runner deploys every push to `main` (see *CI/CD*) |
| Production | DEI private network | `metro-prod` | Production environment (see *CI/CD* for how releases reach it) |

Both: Ubuntu 22.04.5 x86-64, 2 vCPU, 3.8 GiB RAM, 12 GB disk (about 2.6 GB free on staging
after the first deploy). The machines sit on DEI's private network: they can reach the
internet, but nothing on the internet can reach them.

## Access

1. **DEI VPN.** On macOS, add *System Settings → VPN → L2TP over IPSec*: server
   `gw-vpn.dei.uc.pt`, account name = your DEI username **without** `@student.dei.uc.pt`,
   your DEI password, shared secret `dei` (published by DEI). If the log says
   `incorrect user shared secret`, open Keychain Access → System → the *IPSec Shared
   Secret* item → Access Control → allow all applications. `DEI.ovpn` uses `dev tap`,
   which current macOS does not support.
2. **SSH.** Ask a teammate to add your public key to the operator account's
   `~/.ssh/authorized_keys` on both VMs, then add to `~/.ssh/config` (host addresses, the SSH
   login user, and operator credentials are shared privately in the team channel, never in
   this public repository):

   ```sshconfig
   Host metro-staging
     HostName <staging address>
     User <vm-user>
     IdentityFile ~/.ssh/metro_vms
     IdentitiesOnly yes
   Host metro-prod
     HostName <production address>
     User <vm-user>
     IdentityFile ~/.ssh/metro_vms
     IdentitiesOnly yes
   ```
3. **`scripts/vm-connect.sh`** (macOS) connects the VPN, checks SSH to both VMs, and keeps a
   background tunnel serving the staging web app on <http://localhost:18082>.
   `scripts/vm-connect.sh web` also opens it; `staging`/`prod` open a shell. `orca.yaml` runs
   it when Orca creates a workspace. It uses `networksetup`, because `scutil --nc start`
   fails to read the L2TP shared secret.

## Layout on each VM

| Item | Staging | Production |
| --- | --- | --- |
| Docker Engine + Compose plugin | official Docker apt repo (29.10 / Compose 5.8) | same |
| `metro-runner` user | runs the GitHub runner; groups `docker` | created; groups `docker` |
| Operator user | groups `docker`, `metro-runner` | same |
| State directory | `/srv/metroisjustabus/staging` (`metro-runner`, setgid group) | `/srv/metroisjustabus/production` (empty) |
| Host env file | `/srv/metroisjustabus/staging/metro.env` (mode 640) | not created |
| GitHub runner | `/home/metro-runner/actions-runner`, systemd unit `actions.runner.Lufas360-MetroIsJustABus.metro-staging` | none |

State directory contents (written by `scripts/deploy.sh`): `current-sha` (deployed commit),
`compose-<sha>.yaml` (Compose file of each deployed commit, used for rollback) and
`bundles/<sha>/` (the first deploy, done by hand).

**`metro.env`** holds the staging values for Compose: `BIND_HOST=127.0.0.1`,
`LOG_FORMAT=json`, random 32-byte values for `POSTGRES_PASSWORD`, `AUTH_SESSION_SECRET`,
`AUTH_SERVICE_TOKEN`, `AUDIT_FINGERPRINT_SECRET` and `PURCHASE_FINGERPRINT_SECRET`, and
`SEED_DEV_IDENTITIES=true`. Staging therefore runs core-api in **development mode with the
README demo accounts**. Never copy this file into git, GitHub secrets or chat. Changing
`POSTGRES_PASSWORD` after the first start does not change the password of the existing
database volume.

All published ports bind to `127.0.0.1` (core 8080, notifications 8081, web 8082, gateway
8083, simulator 8084, payment-mock 8085, Postgres 5432, NATS 4222). Use the SSH tunnel to
reach them. Compose project name: `metro-development`. Containers use
`restart: unless-stopped` and Docker is enabled at boot, so the stack comes back after a
reboot.

## CI/CD

`.github/workflows/ci.yml` (repository public since 2026-12-04, so hosted Actions are free):

1. Every PR, push to `main` and manual run: Rust checks and web checks on GitHub-hosted
   runners, then container checks (build, smoke, end-to-end, outage/recovery).
2. Push to `main` only: the tested images, Compose file and scripts are uploaded as the
   `deployment-<sha>` artifact.
3. Push to `main` with repository variable `ENABLE_DEV_DEPLOY=true`: job *Deploy
   development* runs on the self-hosted runner (labels `self-hosted, Linux, X64, metro-dev`)
   in the `development` environment. It loads `$DEPLOY_STATE_DIR/metro.env`, then
   `scripts/deploy.sh` loads the images, starts the stack, runs `scripts/smoke.py`, and on
   failure restores the previous commit's images and Compose file.

Repository variables: `ENABLE_DEV_DEPLOY=true`, `DEPLOY_STATE_DIR=/srv/metroisjustabus/staging`.
Actions setting: fork pull requests from all outside contributors need approval before
running. The self-hosted runner only receives the deploy job for pushes to `main`; PR code
never runs on the VM. Keep it that way while the repository is public.

## Operating

```sh
ssh metro-staging 'docker ps --format "{{.Names}} {{.Status}}"'      # health
ssh metro-staging 'cat /srv/metroisjustabus/staging/current-sha'       # deployed commit
ssh metro-staging 'docker compose -p metro-development logs --tail 100 core-api'
ssh metro-staging 'systemctl status actions.runner.Lufas360-MetroIsJustABus.metro-staging'
```

**Manual deploy** (when Actions is unavailable): build the images for x86-64 (from an
Apple Silicon Mac, set `DOCKER_DEFAULT_PLATFORM=linux/amd64`) with `IMAGE_TAG=<full sha>`,
assemble the bundle exactly as the *Package* step in `ci.yml`, copy it to the VM, then as
`metro-runner` (or the operator user):

```sh
set -a; . /srv/metroisjustabus/staging/metro.env; set +a
IMAGE_TAG=<full sha> DEPLOY_STATE_DIR=/srv/metroisjustabus/staging bash scripts/deploy.sh
```

**Re-register the runner** (new token from `gh api -X POST
repos/Lufas360/MetroIsJustABus/actions/runners/registration-token`): as `metro-runner` in
`~/actions-runner`, `./config.sh --unattended --replace --url
https://github.com/Lufas360/MetroIsJustABus --token <token> --name metro-staging --labels
metro-dev`, then `sudo ./svc.sh install metro-runner && sudo ./svc.sh start`.

**Disk.** Each deploy loads about 750 MB of tagged images and nothing prunes them.
After confirming a deploy, delete images of commits older than the previous one
(`docker image ls`, `docker image rm <repo>:<old sha>`); keep the previous commit for
rollback.

## Not done yet

- **Production deploy.** `compose.yaml` does not pass `APP_ENV` or `INITIAL_ADMIN_*` to
  core-api, so production mode (no demo accounts) cannot be started yet.
- **Internet access / domain.** Needs DEI approval; a Cloudflare Tunnel from the VM to the
  passenger web container is the proposed route.
- **Database backups**, TLS, monitoring and automatic image pruning.
- **Dedicated per-member SSH accounts** with key-only access.
