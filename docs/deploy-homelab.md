# Deploying `garimpo` to the Homelab Cluster

Step-by-step runbook for deploying `garimpo` and `garimpo-web` to the 3-node bare-metal kubeadm
homelab cluster (`homelab-0` arm64, `homelab-1` arm64, `homelab-2` amd64).

## Manifest Overview

All manifests live under `deploy/homelab/` with zero inline comments (enforced by `dev lint`'s
`no-yaml-comments` rule). Their design decisions are documented here:

- **`storage.yaml`** (`PersistentVolume`, `PersistentVolumeClaim` `garimpo-data`): 20 GiB
  `hostPath` (`/mnt/data/garimpo`, `type: Directory`, `storageClassName: manual`, `Retain`)
  pre-bound via `claimRef` to `default/garimpo-data` and pinned to `homelab-2` via PV
  `nodeAffinity` so `garimpo` and all future runner `Job` pods always schedule on `homelab-2`.
- **`rbac.yaml`** (`ServiceAccount`, `Role`, `RoleBinding` `garimpo`): scoped in-cluster API
  access in `default`: `batch` `jobs` (`create,get,list,watch,delete`), core `pods` (`get,list`),
  and core `pods/log` (`get`). No direct RBAC access to `secrets` or cluster-wide resources (see
  the RBAC trust-boundary note below).
- **`backend.yaml`** (`Service`, `Deployment` `garimpo`): runs `ghcr.io/lorenzolfm/garimpo:main`
  on `homelab-2` (`strategy: Recreate` for the RWO PVC and boot-time migrations). Exposes
  `:50051` (gRPC), `:50052` (admin gRPC), and `:8080` (`/healthz`, `/readyz`), with a 90s
  `startupProbe` covering `MIGRATE_WAIT_SECONDS=60` plus migration and key-check time before
  `livenessProbe` and `readinessProbe` begin.
- **`web.yaml`** (`Service`, `Deployment` `garimpo-web`): runs
  `ghcr.io/lorenzolfm/garimpo-web:main` on `homelab-2` (CI publishes amd64 images). Connects to
  `garimpo:50051` and `garimpo:50052`, sets `ORIGIN` for SvelteKit CSRF checks behind TLS
  termination, disables `enableServiceLinks`, mounts a 64 MiB memory `emptyDir` at `/tmp`, and
  serves `/healthz` on `:3000`.
- **`netpol.yaml`** (`NetworkPolicy` `garimpo-allow`, `garimpo-web-allow`, `garimpo-job-deny`):
  Calico-enforced per-workload policies. `garimpo` accepts `:50051`/`:50052` only from
  `garimpo-web` and egresses only to DNS, `postgres:5432`, and the control-plane apiserver
  (`10.0.1.4/32:6443`, POST-DNAT). `garimpo-web` accepts `:3000` only from its own Tailscale
  Ingress proxy pod (`tailscale-garimpo`) and egresses only to DNS and `garimpo`.
  `garimpo-job-deny` selects `app.kubernetes.io/managed-by: garimpo` with explicit empty `ingress`
  and `egress` rules (zero network access).
- **`ingress.yaml`** (`Ingress` `tailscale-garimpo`): private Tailscale Ingress
  (`ingressClassName: tailscale`, no Funnel) exposing `garimpo-web:3000` at
  `https://garimpo.tail174781.ts.net`.
- **`secrets.example.yaml`** (`Secret` templates `garimpo-secrets` and
  `garimpo-sentinel-secrets`): reference listing the six required Secret keys (`DATABASE_URL`,
  four 32-byte base64 cipher keys, one 64-byte base64 blind-index key), plus Sentinel's two token
  files. Never apply this file directly; seal real values with `kubeseal`.
- **`sentinel.yaml`** (`ConfigMap`, `CronJob`, `NetworkPolicy` `garimpo-sentinel`): runs
  `garimpo sentinel sweep --act` every 15 minutes (`concurrencyPolicy: Forbid`, no retries, a
  10-minute deadline) with the same image and hardening as `garimpo`, no ServiceAccount token, and
  no ingress. It egresses only to DNS, `grafana:3000` and public addresses on `:443`
  (`api.github.com`). The `ConfigMap` embeds `examples/sentinel-homelab.toml` verbatim, and a
  test keeps the two equal. See [design note 007](design/007-sentinel.md).

### Security Posture & Configuration Notes

- **Container hardening:** Both workloads run with `runAsNonRoot: true`, `runAsUser: 65532`,
  `runAsGroup: 65532`, `allowPrivilegeEscalation: false`, `readOnlyRootFilesystem: true`,
  `capabilities: { drop: [ALL] }`, and `seccompProfile: { type: RuntimeDefault }`.
- **ServiceAccount tokens and RBAC trust boundary:** `garimpo-web` sets
  `automountServiceAccountToken: false`. The `garimpo` `ServiceAccount` also defaults
  `automountServiceAccountToken: false`, and only `Deployment/garimpo` opts in
  (`automountServiceAccountToken: true`) to drive `batch/v1` Jobs. Because Kubernetes RBAC cannot
  constrain `Job` pod templates or scope `pods/log` by label selector, `batch/jobs: create` plus
  `pods/log: get` in `default` is namespace-wide: a compromised `garimpo` pod could create a `Job`
  mounting other `default`-namespace Secrets or PVCs, omit `app.kubernetes.io/managed-by: garimpo`
  to bypass `garimpo-job-deny`, or read sibling pod logs. Mitigate this at the cluster layer by
  enforcing Pod Security Standards (`restricted`) on `default` and, when hardening further,
  isolating runner `Job`s in a dedicated namespace or gating `batch/v1` `Job` pod templates with a
  `ValidatingAdmissionPolicy`.
- **Image environment defaults:** `ghcr.io/lorenzolfm/garimpo:main` bakes `SERVICE_VERSION` from
  the commit revision; `backend.yaml` intentionally leaves `SERVICE_VERSION` unset so the image
  value passes through unchanged. `backend.yaml` explicitly sets `GRPC_SOCKET`, `REST_SOCKET`,
  `ADMIN_GRPC_SOCKET`, `WEBAUTHN_RELYING_PARTY_ID`, `WEBAUTHN_ORIGIN`, `TRUSTED_PROXIES`,
  `DRAIN_SECONDS`, `MIGRATE_WAIT_SECONDS`, `ADMIN_HASHER_SLOTS`, `ADMIN_ERROR_FLOOR_MILLIS`, and
  `RUST_LOG`. If `garimpo-web` later forwards `x-forwarded-for`, set `TRUSTED_PROXIES` to the pod
  CIDR (`10.244.0.0/16`).
- **Kubernetes API egress (POST-DNAT):** On this cluster, the apiserver Service ClusterIP
  (`10.96.0.1:443`) DNATs to the control-plane node LAN IP (`homelab-2`, `10.0.1.4:6443`) before
  Calico evaluates egress. Update the `10.0.1.4/32` `ipBlock` in `deploy/homelab/netpol.yaml` if
  the control plane moves to another node.
- **Postgres version and connection budget:** `garimpo` requires PostgreSQL 17+ (sessions set
  `transaction_timeout = '10s'`) and verifies on boot that Postgres allows at least 61
  non-superuser connections (`CONNECTIONS_REQUIRED = 61`). The shared Postgres default
  (`max_connections = 100`, 3 reserved for superuser) provides 97 usable connections. Verify
  headroom if adding more tenants to the shared instance.

## Prerequisites

- `kubectl` configured for the homelab cluster (`default` namespace).
- `kubeseal` and `openssl` installed locally.
- SSH access to `homelab-2` with `sudo`.
- Images published to GHCR from `main`:
  - `ghcr.io/lorenzolfm/garimpo:main`
  - `ghcr.io/lorenzolfm/garimpo-web:main`

## Step 1: Create Host Storage on `homelab-2`

`hostPath` volumes ignore `fsGroup`, and `type: Directory` intentionally refuses to let the
kubelet auto-create a root-owned directory. Create `/mnt/data/garimpo` owned by `65532:65532`:

```sh
ssh homelab-2 'sudo install -d -o 65532 -g 65532 -m 700 /mnt/data/garimpo'
```

## Step 2: Provision Postgres Role, Database, and Cluster Network Policies

Generate a URL-safe hex password (keep it in your shell for Step 3):

```sh
GARIMPO_DB_PASS="$(openssl rand -hex 32)"
```

Create the dedicated `garimpo` role and database on the shared `postgres` instance via its local
unix-socket superuser session (matches `pg_hba.conf`'s `host sameuser all all scram-sha-256`):

```sh
kubectl exec -i deploy/postgres -n default -c postgres -- \
  psql -U postgres -v ON_ERROR_STOP=1 <<SQL
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'garimpo') THEN
    CREATE ROLE garimpo LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
      NOREPLICATION NOBYPASSRLS PASSWORD '${GARIMPO_DB_PASS:?set GARIMPO_DB_PASS above}';
  ELSE
    ALTER ROLE garimpo WITH PASSWORD '${GARIMPO_DB_PASS:?set GARIMPO_DB_PASS above}';
  END IF;
END
\$\$;
SELECT 'CREATE DATABASE garimpo OWNER garimpo'
  WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'garimpo') \gexec
REVOKE ALL ON DATABASE garimpo FROM PUBLIC;
SQL
```

### Required `lorenzolfm/homelab` GitOps Wiring

In `lorenzolfm/homelab`, apply two cluster-wide policy updates so `garimpo` can reach shared
Postgres and so runner job pods cannot resolve cluster DNS:

1. **`apps/postgres/netpol.yaml`:** add `podSelector: { matchLabels: { app: garimpo } }` (in
   `namespace: default`) to `postgres-allow`'s ingress rule for TCP port `5432`.
2. **`infra/namespaces/netpol-default.yaml`:** exclude runner pods from `allow-dns-egress` by
   adding a `matchExpressions` entry (`key: app.kubernetes.io/managed-by`, `operator: NotIn`,
   `values: [garimpo]`) so `garimpo-job-deny` enforces zero egress including DNS.
3. *(Optional for full GitOps tenant management)* Seal `garimpo-postgres` (key `password`) and
   add it to the `tenants` projected volume in `apps/postgres/app.yaml`.

## Step 3: Generate Cryptographic Keys and Seal `garimpo-secrets`

`garimpo` refuses the public keys tracked in `.env`, requires all four `CIPHER_KEY_*` values to
be distinct 32-byte padded standard base64 strings, and requires `BLIND_INDEX_KEY` to be a
single-line 64-byte padded standard base64 string.

Generate fresh keys in memory and pipe via stdin (`--from-env-file=/dev/stdin`) straight to
`kubeseal --scope strict` so plaintext keys never touch disk or appear in process command-line
arguments:

```sh
DATABASE_URL="postgres://garimpo:${GARIMPO_DB_PASS:?run Step 2 first}@postgres:5432/garimpo"

kubectl create secret generic garimpo-secrets \
  --namespace default \
  --from-env-file=/dev/stdin \
  --dry-run=client -o yaml <<EOF \
  | kubeseal --scope strict --format yaml > garimpo-secrets.sealedsecret.yaml
DATABASE_URL=${DATABASE_URL}
CIPHER_KEY_SENSITIVE=$(openssl rand -base64 32)
CIPHER_KEY_REGULAR=$(openssl rand -base64 32)
CIPHER_KEY_TOTP=$(openssl rand -base64 32)
CIPHER_KEY_ADMIN_LOG=$(openssl rand -base64 32)
BLIND_INDEX_KEY=$(openssl rand -base64 64 | tr -d '\n')
EOF

unset GARIMPO_DB_PASS DATABASE_URL
```

Apply the `SealedSecret` and verify the controller unsealed it into `Secret/garimpo-secrets`:

```sh
kubectl apply -f garimpo-secrets.sealedsecret.yaml
kubectl get secret garimpo-secrets -n default
```

Store `garimpo-secrets.sealedsecret.yaml` in `lorenzolfm/homelab/apps/garimpo/` when onboarding
to ArgoCD; do not commit it to this repository.

## Step 4: Apply Kubernetes Manifests

Apply the manifests in dependency order (do not apply `secrets.example.yaml`):

```sh
kubectl apply -f deploy/homelab/storage.yaml
kubectl apply -f deploy/homelab/rbac.yaml
kubectl apply -f deploy/homelab/netpol.yaml
kubectl apply -f deploy/homelab/backend.yaml
kubectl apply -f deploy/homelab/web.yaml
kubectl apply -f deploy/homelab/ingress.yaml
```

Wait for both Deployments to become Ready:

```sh
kubectl rollout status deploy/garimpo -n default --timeout=120s
kubectl rollout status deploy/garimpo-web -n default --timeout=120s
```

Inspect `garimpo` startup logs to confirm migrations ran, the cipher and blind-index keys were
verified against Postgres, all three listeners bound, and leader election succeeded:

```sh
kubectl logs deploy/garimpo -n default --tail=50
```

Expected log entries include `migrated`, `the keys are the database's`, `gRPC listening`,
`REST listening`, `admin gRPC listening`, and `leading`.

## Step 5: Bootstrap the First Admin

`ghcr.io/lorenzolfm/garimpo:main` is a minimal Nix image containing only the `garimpo` binary
(no shell and no `/bin` PATH entry). Invoke PID 1's binary via `/proc/1/exe`, passing the admin
email on stdin:

```sh
printf '%s\n' 'admin@example.com' \
  | kubectl exec -i deploy/garimpo -n default -- /proc/1/exe admin create
```

Save the generated `password:` printed to stdout. Because this is the first admin in an empty
database, `garimpo` automatically grants `/garimpo.admin.v1.AdminService/GrantPermission`.

## Step 6: Verify Probes and Tailscale UI Connectivity

Check the backend `/healthz` (`204 No Content`) and `/readyz` (`200 OK`) probes:

```sh
kubectl port-forward svc/garimpo 18080:8080 -n default &
PF_BACKEND=$!
sleep 2
curl -i http://127.0.0.1:18080/healthz
curl -i http://127.0.0.1:18080/readyz
kill "$PF_BACKEND"
```

Check `garimpo-web` `/healthz` (`204 No Content`):

```sh
kubectl port-forward svc/garimpo-web 13000:3000 -n default &
PF_WEB=$!
sleep 2
curl -i http://127.0.0.1:13000/healthz
kill "$PF_WEB"
```

Confirm the Tailscale Ingress provisioned its tailnet address and proxy pod:

```sh
kubectl get ingress tailscale-garimpo -n default
SELECTOR="tailscale.com/parent-resource=tailscale-garimpo"
SELECTOR="${SELECTOR},tailscale.com/parent-resource-ns=default"
SELECTOR="${SELECTOR},tailscale.com/parent-resource-type=ingress"
kubectl get pods -n tailscale -l "$SELECTOR"
```

From any device on the tailnet, verify HTTPS health and open the UI:

```sh
curl -i https://garimpo.tail174781.ts.net/healthz
```

Open `https://garimpo.tail174781.ts.net` in your browser and confirm the control-plane overview
loads with the green `gRPC: pong` status badge (proving end-to-end Tailscale Ingress,
`garimpo-web`, `garimpo:50051`, and `NetworkPolicy` connectivity). Save the admin email and
password from Step 5 for `AdminService` (`:50052`) and the upcoming web sign-in UI.

## Step 7: Sentinel

Sentinel reads Grafana and files GitHub issues (see [design note 007](design/007-sentinel.md)).
It needs two tokens, kept as files in `garimpo-sentinel-secrets`:

1. **`grafana-token`:** in Grafana, create a service account with the `Viewer` role and add a
   token. Viewer can query the datasource proxy and read Grafana-managed alerts; it cannot change
   anything.
2. **`github-token`:** a fine-grained personal access token limited to the repositories that
   `sentinel.toml` routes to (`lorenzolfm/homelab`, `lorenzolfm/garimpo`, `lorenzolfm/elo`,
   `lorenzolfm/serialmint`, `lorenzolfm/despesas`) with only **Issues: read and write**. Sentinel
   trusts only issues authored by this token's login, so other people cannot steer it by
   pasting its marker. Create the `sentinel` label in each repository once.

Seal both into `garimpo-sentinel-secrets` with `kubeseal`, as in Step 3.

In `lorenzolfm/homelab`, let the Sentinel pod reach Grafana: add
`podSelector: { matchLabels: { app: garimpo-sentinel } }` (in `namespace: default`) to
`apps/grafana/netpol.yaml`'s `grafana-allow` ingress rule for TCP port `3000`.

Then apply, and run one sweep now instead of waiting for the schedule:

```sh
kubectl apply -f deploy/homelab/sentinel.yaml
kubectl create job --from=cronjob/garimpo-sentinel sentinel-now -n default
kubectl logs job/sentinel-now -n default --follow
```

The log prints the plan: one line per finding with `open`, `comment`, `reopen`, `keep` or
`hold` and the reason for a hold, followed by the link of each issue written. To preview without
writing, run the same binary with `sentinel sweep --bodies` (no `--act`) and the four
`SENTINEL_CONFIG`, `GRAFANA_URL`, `GRAFANA_TOKEN_FILE` and `GITHUB_TOKEN_FILE` variables set.
A job fails when a probe could not be read or a write failed, so the CronJob's failed-job history
shows a sweep that went blind.

To quiet a finding, close its issue as **not planned**; Sentinel never touches it again. Closing
it as **completed** means "fixed", and a recurrence reopens it as a regression. For a standing
mute, add a `[[mute]]` to `examples/sentinel-homelab.toml` and `deploy/homelab/sentinel.yaml`.

## Operational Commands

Deactivate an admin account and revoke all active sessions:

```sh
printf '%s\n' 'admin@example.com' \
  | kubectl exec -i deploy/garimpo -n default -- /proc/1/exe admin deactivate
```

Remove all passkeys for an admin account (break-glass recovery):

```sh
printf '%s\n' 'admin@example.com' \
  | kubectl exec -i deploy/garimpo -n default -- /proc/1/exe admin remove-passkeys
```

Confirm least-privilege RBAC for `ServiceAccount/garimpo`:

```sh
kubectl auth can-i create jobs --as=system:serviceaccount:default:garimpo -n default
kubectl auth can-i get pods/log --as=system:serviceaccount:default:garimpo -n default
kubectl auth can-i list secrets --as=system:serviceaccount:default:garimpo -n default
```

The first two return `yes`; the third must return `no`.
