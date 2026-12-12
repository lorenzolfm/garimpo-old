# Runner and Isolation Design

Records the execution topology, capacity budgets, isolation boundaries, and deployment model for
`garimpo` jobs (addresses issue #4, implemented alongside the `runner` crate in issue #12).

## 1. Machines and Slot Capacity

The homelab is a 3-node bare-metal `kubeadm` cluster:

| Node        | Hardware / Role           | Runs jobs? | Reason                                |
| ----------- | ------------------------- | ---------- | ------------------------------------- |
| `homelab-0` | arm64 RPi 4               | No         | Low CPU/RAM; wrong arch for targets.  |
| `homelab-1` | arm64 RPi 4 (NFS / media) | No         | Low CPU/RAM; media/storage workloads. |
| `homelab-2` | amd64 i7 (24 cores, CP)   | Yes        | High CPU/RAM; runs amd64 workloads.   |

`homelab-2` also hosts the Kubernetes control plane, `postgres`, `bitcoind`, `lnd`, `elo-fuzz`,
and `despesas-backend`. `garimpo` must never starve those workloads or trigger kernel OOM kills.

### Default Capacity Budget (`homelab-2`)

| Resource          | Default Budget  | Per-Job Slot | Notes                                  |
| ----------------- | --------------- | ------------ | -------------------------------------- |
| Concurrent jobs   | 2               | 1            | Hard cap on simultaneous active Jobs.  |
| CPU               | 6 cores (6000m) | 2-3 cores    | Leaves >= 18 cores for CP and Bitcoin. |
| Memory            | 8 GiB (8192Mi)  | 3-4 GiB      | Hard `request == limit` avoids OOMs.   |
| Persistent `/data`| 20 GiB          | Shared PVC   | `hostPath` `/mnt/data/garimpo`, Retain |
| Ephemeral `/tmp`  | 256 MiB / job   | `emptyDir`   | Memory-backed with bounded `sizeLimit` |

All budget parameters (concurrent job slots, total CPU millicores, total memory MiB, per-job
deadline ceiling) are configurable so operators can tune capacity without code changes.

## 2. Control Plane Placement vs. Job Execution

`garimpo` (the control plane) and the jobs it schedules both run on `homelab-2`, pinned via:

```yaml
nodeSelector:
  kubernetes.io/hostname: homelab-2
```

Although co-located on the same physical machine, they never share a process tree, filesystem
namespace, ServiceAccount, or network policy:

- The `garimpo` Deployment holds a scoped Kubernetes `ServiceAccount` (`garimpo`) with a `Role`
  restricted strictly to `batch/v1` `jobs` (`create`, `get`, `list`, `watch`, `delete`) and core
  `pods` / `pods/log` (`get`, `list`) in its namespace.
- Each run executes in its own short-lived Kubernetes `batch/v1` `Job` Pod with no ServiceAccount
  token mounted and zero network access.
- Both the `garimpo` control plane and its runner Jobs mount the same `ReadWriteOnce` PVC
  (`garimpo-data` -> `/mnt/data/garimpo`, `type: Directory`, owned by `65532:65532`), which works
  cleanly because both Pods are pinned to `homelab-2`.

The `runner::Runner` trait (`submit`, `poll`, `cancel`, `read_logs`) isolates the control plane from
the execution backend. If additional amd64 nodes join the cluster later, scheduling across nodes is
a runner configuration change rather than a domain or scheduler rewrite.

## 3. Run Isolation Model

### Chosen Mechanism: Hardened Kubernetes `batch/v1` Jobs

Alternatives considered:

- **Plain subprocesses inside the `garimpo` container:** Rejected for production. A fuzz or
  mutation target runs untrusted or crash-prone code; sharing the control-plane PID/mount/network
  namespace risks exposing database credentials, cipher keys, or the K8s API token.
- **Host `systemd` units:** Rejected. The homelab runs bare-metal `kubeadm` Kubernetes rather than
  NixOS host units, and driving host `systemd` from a Pod would require privileged host access.
- **NixOS microVMs:** Rejected for now. Adds nested virtualization and host-level lifecycle
  machinery that does not exist in this cluster, with little benefit once containers are
  non-root, read-only, capability-less, seccomp-confined, and network-isolated.
- **Kubernetes `batch/v1` Jobs (Chosen):** Directly matches the proven `apps/elo-fuzz/app.yaml`
  pattern in `lorenzolfm/homelab`. Containerd, cgroups v2, seccomp, and Calico NetworkPolicies are
  already operated and monitored in the cluster.

### Mandatory Job Pod Security Invariants

Every generated `batch/v1` `Job` enforces the following invariants (verified by unit tests in
`runner::k8s_manifest`):

1. **Non-root identity:** `runAsNonRoot: true`, `runAsUser: 65532`, `runAsGroup: 65532` at both
   Pod and Container levels.
2. **Read-only root filesystem:** `readOnlyRootFilesystem: true`. Writable paths are restricted to
   the `/data` PVC mount and a memory-backed `emptyDir` mounted at `/tmp` with a bounded
   `sizeLimit`.
3. **No privilege escalation or capabilities:** `allowPrivilegeEscalation: false`,
   `capabilities.drop: ["ALL"]`, `seccompProfile.type: RuntimeDefault`.
4. **No Kubernetes API credentials or service links:** `automountServiceAccountToken: false` and
   `enableServiceLinks: false` (prevents injecting cluster service host/port env vars into job
   Pods).
5. **Bounded execution and zero retries:** `backoffLimit: 0`, `restartPolicy: Never`,
   `activeDeadlineSeconds` set from the run's configured deadline, and `ttlSecondsAfterFinished`
   for automatic Job/Pod garbage collection.
6. **Hard resource boundaries:** Both `resources.requests` and `resources.limits` set for `cpu` and
   `memory`, with `requests.memory == limits.memory` so a memory bug hits the container cgroup
   limit cleanly instead of jeopardizing `bitcoind` or `lnd`.
7. **Deterministic labels:** `app: garimpo-job`, `app.kubernetes.io/managed-by: garimpo`,
   `garimpo.io/run-id`, `garimpo.io/project`, `garimpo.io/target`, and `garimpo.io/kind` on both
   Job metadata and Pod template metadata.

### Zero-Egress Network Isolation (Calico)

Runner Pods require zero network access: the kubelet pulls container images on the host, and jobs
read inputs and write corpora, crash artifacts, and logs strictly through `/data` and stdout/stderr.

- A Calico `NetworkPolicy` selects runner Pods (`app.kubernetes.io/managed-by: garimpo`) with
  `policyTypes: [Ingress, Egress]` and empty `ingress`/`egress` lists, denying all inbound and
  outbound traffic (including DNS).
- Because Kubernetes `NetworkPolicy` rules are additive, if `garimpo` jobs run in the `default`
  namespace, `infra/namespaces/netpol-default.yaml`'s `allow-dns-egress` selector MUST exclude
  `app: garimpo-job` (following the exact `elo-fuzz` precedent in `lorenzolfm/homelab`).

## 4. Deployment Model

`garimpo` is **not** deployed as a NixOS module. The homelab runs `kubeadm` Kubernetes managed
through ArgoCD GitOps in `lorenzolfm/homelab`:

1. **Reproducible OCI builds (`flake.nix`):** `garimpo` publishes minimal non-root (`65532:65532`)
   OCI images `ghcr.io/lorenzolfm/garimpo` (Rust backend) and `ghcr.io/lorenzolfm/garimpo-web`
   (SvelteKit BFF) built with Nix.
2. **ArgoCD GitOps manifests:** Deployed as two hardened Kubernetes Deployments (`garimpo` and
   `garimpo-web`) with `strategy: Recreate` (for `ReadWriteOnce` PVC attachment), `/healthz` and
   `/readyz` HTTP probes, per-app Calico `NetworkPolicy` manifests, Bitnami `SealedSecret` for
   runtime secrets, shared `postgres:5432` database in `default`, and Tailscale Ingress for private
   operator access.
3. **Node storage bootstrap:** `/mnt/data/garimpo` on `homelab-2` is provisioned with
   `install -d -o 65532 -g 65532 -m 700 /mnt/data/garimpo` so the `hostPath` (`type: Directory`)
   PersistentVolume never falls back to a root-owned directory.

## 5. Local Development Runner

To test end-to-end scheduling, cancellation, deadline enforcement, and log streaming locally
without a Kubernetes cluster, the `runner` crate also ships `runner::local::LocalRunner`:

- Spawns each run via `tokio::process::Command` in an isolated per-run directory tree
  (`<base_dir>/<job_handle>/{work,tmp,data}`) with `env_clear()`, explicit `TMPDIR`/`HOME`,
  `GARIMPO_*` metadata variables, and `stdin` closed.
- Redirects stdout and stderr to `<base_dir>/<job_handle>/run.log` for incremental offset-based
  reads via `Runner::read_logs`.
- Enforces `deadline_seconds`, bounded concurrent slots, and clean kill-and-reap cancellation.
- **Not for production use:** `LocalRunner` provides directory/env hygiene only, not container,
  process-group, seccomp, cgroup, or network isolation (cancellation kills the direct child
  process only).
