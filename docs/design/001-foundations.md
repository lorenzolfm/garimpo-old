# Foundations: `scaffold` Baseline and Frontend Stack

Records the baseline architecture and tooling choices for `garimpo` (issue #5).

## 1. Backend Baseline (`lorenzolfm/scaffold`)

`garimpo` is bootstrapped from `lorenzolfm/scaffold` at commit
`f6ce73c98c7929d97098bed71d6305407267316d`, renamed from `scaffold` to `garimpo`.

- **Kept intact:**
  - Postgres `SERIALIZABLE` runtime, dedicated connection pools (`public`, `admin`, `outbox`,
    `crons`), transactional outbox, advisory-lock leader election, distributed cron scheduler,
    and Postgres `LISTEN`/`NOTIFY` watch hub.
  - Admin gRPC service and security crates (`blind_index`, `keytext`, `password`, `seal`, `totp`,
    `webauthn`) plus CLI subcommands (`admin create`, `admin deactivate`, `admin remove-passkeys`).
  - OpenTelemetry traces, logs, and metrics (`telemetry`) and graceful drain/shutdown (`stop`).
  - Nix flake build, reproducible OCI `image`, `dev` CLI, `ast-grep` rules, `buf` proto checks,
    `cargo-deny`, `cargo-mutants`, `vulnix`, and GitHub Actions CI.
- **Trimmed:**
  - Removed the demo `samples` domain (table, queries, feature, REST/gRPC handlers, cron,
    outbox handler, gauge, and sample-only tests).
  - Squashed the initial schema into a single reversible baseline migration
    (`migrations/2026-12-12-120000-0000_baseline`) since `garimpo` starts from an empty database.

## 2. Frontend Stack

The scheduling and run-inspection UI lives in `frontend/` and uses:

- **SvelteKit (Svelte 5 + TypeScript)** with `@sveltejs/adapter-node` (SSR/BFF).
- **Tailwind CSS v4** (`@tailwindcss/vite`) for styling.
- **Typed gRPC clients** generated from `proto/` using `protoc` and `@protobuf-ts/plugin`
  (`client_grpc1`) over `@grpc/grpc-js`. Generated files under `frontend/src/lib/proto/` are
  gitignored and produced during `npm run proto` / `npm run build`.

This matches the SSR/BFF pattern in `lorenzolfm/despesas` while keeping `.proto` as the single
contract across backend, UI, CLI, and future workers.

## 3. API Boundary

- **Protobuf / gRPC is the single application API surface:**
  - `proto/garimpo/v1/garimpo.proto` (`garimpo.v1.GarimpoService`, plus scheduling/run services).
  - `proto/garimpo/admin/v1/admin.proto` (`garimpo.admin.v1.AdminService`).
- **SvelteKit BFF (`frontend/src/lib/server/grpc.ts`):**
  - Server loaders, form actions, and `+server.ts` routes call `garimpo` gRPC (`GARIMPO_GRPC_URL`)
    and admin gRPC (`GARIMPO_ADMIN_GRPC_URL`) directly over cluster-internal TCP.
  - Admin session tokens stay in `HttpOnly` cookies on the BFF and are never exposed to browser JS.
  - Live run status and log streams are bridged from gRPC server-streaming RPCs to browser SSE in
    SvelteKit `+server.ts` endpoints.
- **Axum HTTP (`REST_SOCKET`):**
  - Serves Kubernetes probes (`/healthz`, `/readyz`) without duplicating domain endpoints.

## 4. Nix Packaging and Homelab Deployment

`flake.nix` builds both components reproducibly:

- `packages.garimpo` (default) & `packages.image`: minimal non-root OCI image (`65532:65532`)
  containing only the `garimpo` Rust binary.
- `packages.web` & `packages.webImage`: SvelteKit Node bundle built with `pkgs.buildNpmPackage`
  (generating TypeScript gRPC clients from `proto/` in the Nix sandbox via `pkgs.protobuf`) and
  packaged as a minimal non-root OCI image (`65532:65532`, `node build/index.js`, exposing
  `/healthz`).
- `checks.webCheck`: runs `npm run check` (`svelte-check` + TypeScript validation) in Nix.
- In the `homelab` Kubernetes cluster, `garimpo` and `garimpo-web` deploy as two hardened
  Deployments (`runAsNonRoot: true`, `readOnlyRootFilesystem: true`) with Calico `NetworkPolicy`
  allowing `garimpo-web` to reach `garimpo`'s gRPC ports and exposing `garimpo-web` over Tailscale
  Ingress.
