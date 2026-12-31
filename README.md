<p align="center"><img src="assets/logo/lurh-logo.svg" alt="Lurh" width="420"></p>

# Lurh — upgrade safety + state migration for Stellar CAP-85 fleets

**Stellar Hacks: Full Orbit** entry.

CAP-85 removes N upgrade transactions for an instance fleet — it does **not** remove N state-migration transactions. The nine competing Full Orbit fleet/upgrade submissions answer *who may flip the ref and how safely*. None handle what happens **after** the flip: per-instance storage still holds the old schema.

Lurh is the missing layer:

- **Schema gate** — every instance reports `schema_version()`. After the flip, unmigrated instances reject `deposit` with `#NotMigrated` until migrated. `withdraw` stays open so users can always exit.
- **Permissionless bounded migration** — `migrate_batch(tag, limit ≤ 16)` walks the registry with a resumable cursor, isolates failures via `try_invoke`, records per-instance error codes, and promotes the fleet schema when `migrated + quarantined == total && failed == 0`.
- **Quarantine for unfixable instances** — admin can write off one broken instance for the current schema epoch (`quarantine_instance`, recorded in history + event) so a single bad vault cannot deadlock future upgrades or rollback. It cannot be used on an already-migrated instance.
- **Rollback lock** — `rollback()` restores previous code and clears epoch markers **only while zero instances have migrated**; afterwards `#MigrationStarted`.
- **Preflight** — read-only report over every registered instance (schema, balances, conservation prediction), hash anchored on-chain in the proposal (`preflight_hash`).
- **Irreversible lock** — `renounce_upgrade()` freezes the tag forever; rejected while migration is pending (`#MigrationStarted`).

Live on Stellar testnet. Read-only verification passes with no secrets: **43/43 checks** in a built repo, **40/40 (+3 skipped wasm-hash checks)** from a fresh checkout without `target/`.

## Who it is for

Protocol teams that deploy multiple instances of the same contract under one CAP-85 executable reference (vaults, markets, pools, accounts) and need to change contract code without leaving each instance's stored data behind. Also useful to auditors and operators who need an on-chain, permissionless migration progress trail.

## How to run

### One-command judge demo (read-only, no secrets)

Prerequisites: Bun (`bun`). Rust 1.91+ and Stellar CLI 30.1.0 are needed only to rebuild wasm from source.

```bash
bun install
bun run demo                    # alias of `bun scripts/verify.mjs`
```

`bun run demo` is the one command that starts the demo: it reads committed `evidence/` and public testnet RPC, checks every recorded transaction, contract state, balance, rejection code, quarantine marker, and live v2 behavior via simulation. It sends no transactions and needs no keys or environment variables. It exits non-zero if any claim below fails. Last run: **43/43 checks, 44/44 recorded transactions `SUCCESS`** (built repo); from a fresh checkout without `target/`: **40/40 + 3 skipped wasm-hash checks**.

### Build and test from source

```bash
stellar contract build          # builds 3 wasm into target/wasm32v1-none/release/
cargo test --workspace          # 18 tests (manager 13, vault-v1 3, vault-v2 2)
bun scripts/verify.mjs          # same read-only verification
```

### Full reproduction on testnet (needs testnet funds, no existing keys)

```bash
bun scripts/deploy.mjs          # manager + 12 healthy vaults + 1 poisoned vault + deposits; keys → var/keys.json (gitignored)
bun scripts/preflight.mjs       # read-only report; writes evidence/preflight.json
bun scripts/flip.mjs            # propose → timelock → flip → batches → quarantine → renounce; writes evidence/flip.json
bun scripts/verify.mjs          # verification of the fresh run
```

`deploy.mjs` creates two random keys and funds them via Friendbot. Everything else uses only the testnet RPC.

## Demo video

Optional silent presentation (78s, light theme, 1920×1080): `video/out/lurh-presentation.mp4`. Source and render command are in `video/README.md`. It covers the same flow and numbers shown below; no narration or sound.

---

## Live testnet evidence

Network: Stellar testnet · RPC `https://soroban-testnet.stellar.org` · explorer links use `stellar.expert/explorer/testnet`.

| Item | Value |
|---|---|
| Manager contract | [`CDAK3XBQ5JZLG6DPI2YXF2GRBGUXQODXCFDRZ6XJALUNF3NTHEPIFJ3P`](https://stellar.expert/explorer/testnet/contract/CDAK3XBQ5JZLG6DPI2YXF2GRBGUXQODXCFDRZ6XJALUNF3NTHEPIFJ3P) |
| Manager deploy tx | [`32b0feb3…26e70c5`](https://stellar.expert/explorer/testnet/tx/32b0feb37ec374a71cf9b77c1f2df0ea0d57d79951e2a8765e423f74d26e70c5) |
| vault v1 wasm hash | `cc1168d2edf5d54a712d8686b0f90a5dd02dd40aeee86cdfd17721608e140f41` |
| vault v2 wasm hash | `5dbc50760642be55a984ebbb431ae427060342b034e91365a34b920ca9970d1a` |
| Tag `vault` registry | 13 instances: 12 healthy + 1 poisoned (see `evidence/deploy.json` for all IDs, deposits, tx hashes) |
| Preflight report hash (on-chain in proposal) | `3e17beccc4a42b4967bb11f995f8dfd60bdc6a03ff36b0facdee02c9fe5c8b69` |
| Propose tx (schema 2) | [`314e8bbf…ab3c90`](https://stellar.expert/explorer/testnet/tx/314e8bbf4bf00fd8fda0b02125d80c75801ddbe226a4c25edc22056d74ab3c90) |
| Execute (CAP-85 ref flip) tx | [`fff615ac…22475a`](https://stellar.expert/explorer/testnet/tx/fff615ac9f64ad57d33bbfb0d1648c53728dd26355e69ce781164cb98a22475a) |
| migrate_batch #1 (4 vaults) | [`be780128…2bd97b`](https://stellar.expert/explorer/testnet/tx/be780128f5d8fa0372ff69b4f23627257261417444a7f5b4a4c1f881132bd97b) |
| migrate_batch #2 (4 vaults) | [`ad522a6a…5a7ed`](https://stellar.expert/explorer/testnet/tx/ad522a6af3a8527d179de07fc84c192422b0646f9f7965d8a8846777db75a7ed) |
| migrate_batch #3 (4 vaults) | [`8804d2da…6dcfad`](https://stellar.expert/explorer/testnet/tx/8804d2da0bb63221ee7daff79caac98e61f2b0491deb525c26c47cde6e6dcfad) |
| migrate_batch #4 (poison only, fails #13) | [`59170527…74ae1`](https://stellar.expert/explorer/testnet/tx/59170527485bb0e2413c84b7e1f6ec85a761a696d071666c708b67afff274ae1) |
| Quarantine tx (clears failure, promotes schema 2) | [`457dd968…588101`](https://stellar.expert/explorer/testnet/tx/457dd968a47eb6f72225aa98ed593e1e882b0f43ffe7b1fbb2b27eb953588101) |
| Renounce tx (tag immutable) | [`c179bd44…ca081d`](https://stellar.expert/explorer/testnet/tx/c179bd4421bcb45f11b77f250101853c25f824a7911df3f663e3954942ca081d) |
| Poisoned vault (conservation broken) | `CA7JO3XRB62DA44TSQ45LIEAFJDHSDHK644NAWEG6SNJZ4CGYNMJHD3S` — stays schema 1, quarantined for schema 2 |
| Final progress | `total=13 migrated=12 failed=0 quarantined=1 current_schema=2 target_schema=2 immutable=true` |

### Claim → proof

| Claim | Evidence |
|---|---|
| One tx re-points all 13 vaults from v1 to v2 code | Execute tx above; `verify` confirms all vaults resolve to v2 wasm while 12 are `schema_version()=2` and 1 stays schema 1 (state untouched by flip) |
| Deposits on unmigrated instances are blocked | Post-flip simulated `deposit` on vault[0] → `HostError: Error(Contract, #5)` (`NotMigrated`) |
| Users can still exit an unmigrated vault | Post-flip simulated `withdraw` on vault[12] → succeeds (new balance 219000000); after quarantine live simulation still succeeds |
| Migration is permissionless, bounded, resumable | 4 batch txs with cursor 4 → 8 → 12 → 12; migrated 4 → 8 → 12; `execute`/`migrate_batch`/`quarantine` do not require admin signature except quarantine |
| Failures are isolated, not fatal | vault[12] received a direct 1-stroop transfer, breaking conservation; batches #1–3 migrated 12 others, batch #4 recorded failure code 13 for vault[12] without reverting others |
| Broken instance cannot deadlock the fleet | `quarantine_instance(admin, tag, vault12)` cleared failure marker (failed 1→0), marked quarantined=1, promoted `current_schema` 1→2; progress shows 12 migrated + 1 quarantined = 13 |
| Quarantine is safe/audited | Admin-only (`NotAdmin`), rejects already-migrated instances (`#4`), recorded as `InstanceQuarantined` event + history action `6`, idempotent per epoch |
| Rollback refused after any migration | Simulated `rollback(admin)` → `HostError: Error(Contract, #6)` (`MigrationStarted`) |
| Registry frozen during migration | Unit tests: `deploy_instance` during pending migration or after renounce returns `#6`/`#7`; tests cover both |
| Renounce blocked during pending migration; allowed after promotion | Unit test: pending migration → `#6`; after quarantine promotion → succeeds; then `propose`/`execute`/`rollback`/`migrate_batch` → `#7 Immutable` |
| Preflight anchored before flip | `proposal.preflight_hash == sha256(preflight report) == 3e17be…`; preflight flagged vault[12] before the flip |
| Timelock enforced | Simulated `execute` before ETA → `HostError: Error(Contract, #2)` (`TooEarly`) |
| Balances preserved across migration | `verify`: each migrated vault `total_deposited == Σ balances == SAC token balance`; live simulation `deposit` on vault[0] returns new balance |
| No admin required for `execute`, `migrate_batch`, `retry_migrate` | Signatures take no admin; auth only on instance `migrate` (manager or owner) and admin ops (`publish`, `propose`, `cancel`, `rollback`, `quarantine_instance`, `renounce_upgrade`) |

Full machine-readable evidence: `evidence/deploy.json`, `evidence/preflight.json`, `evidence/flip.json`, `evidence/verify.json`.

---

## Architecture

```text
LurhManager (contracts/manager)
 ├─ publish(tag, wasm_hash, schema, policy)      one-time, sets CAP-85 ExternalRef tag
 ├─ propose(admin, ..., preflight_hash)          timelocked, admin-auth
 ├─ execute(tag)                                 permissionless after timelock, O(1) ref write
 ├─ cancel / rollback(admin)                     rollback only while migrated_count == 0; clears epoch markers
 ├─ renounce_upgrade(admin)                      irreversible freeze; rejected during pending migration
 ├─ deploy_instance(tag, salt, token, owner)     permissionless while idle; frozen during migration/immutable
 ├─ migrate_batch(tag, limit)                    permissionless; bounded 1..=16; try_invoke isolation
 ├─ retry_migrate(tag, instance)                 clears failure marker (permissionless)
 ├─ quarantine_instance(admin, tag, instance)    writes off one failed instance per epoch; clears failure, may promote
 └─ views: tag_state, pending, progress, history, instances, failed_code, is_quarantined

vault-v1 / vault-v2 (share contracts/vault-common storage layout)
 ├─ balance, deposit, withdraw
 ├─ v2: migrate(caller, from_schema, expected_wasm)  auth = manager OR owner; checks schema + wasm hash + conservation
 ├─ v2: deposit gated on schema_version >= 2; withdraw / withdraw_all stay open (user exit)
 └─ v2: total_deposited (new v2 state; updated on deposit/withdraw only after migration)
```

Key invariants:
- `execute`/`renounce_upgrade` do not iterate instances; the CAP-85 tag flip is one storage write.
- Migration state is tracked per epoch `(tag, target_schema, instance)`: `Failed`, `Migrated`, `Quarantined`. `rollback` before any migration removes all markers for the abandoned epoch.
- A failed instance increases `failed_count` and blocks promotion until migrated or explicitly quarantined by admin.
- Fleet schema promotes only when `failed_count == 0 && migrated_count + quarantined_count == total && total > 0`.
- Quarantined instances stay at their old schema; their code is v2 and their funds remain withdrawable, but deposits remain gated `#NotMigrated`.
- `migrate` is idempotent, binds to expected wasm hash, and checks token conservation before writing schema 2.

### Error codes (selected)

| Code | Name | When |
|---|---|---|
| 2 | `TooEarly` | `execute` before `proposed_at + min_timelock` |
| 4 | `AlreadyMigrated` | quarantine on migrated instance / quarantine when no migration pending; vault `migrate` on schema ≥ 2 returns Ok idempotently |
| 5 | `NotMigrated` | v2 `deposit` while `schema_version < 2` (+ withdraw_all when unmigrated handled as normal exit, not error) |
| 6 | `MigrationStarted` | `rollback` after ≥1 migrated; `renounce_upgrade` or `deploy_instance` while migration pending |
| 7 | `Immutable` | any mutation after `renounce_upgrade` |
| 8 | `NoSuchInstance` | quarantine/retry on unknown instance or no failure marker |
| 9 | `BadSchema` | wrong schema step (`target != current + 1` or mismatched `from`) |
| 10 | `NotManager` | vault `migrate` caller is neither manager nor owner |
| 11 | `WrongWasm` | vault executable hash ≠ expected wasm hash |
| 13 | `ConservationMismatch` | `token.balance(vault) != Σ user balances` at migrate |
| 15 | `InvalidLimit` | `migrate_batch` limit 0 or > 16 |
| 16 | `PendingExists` | proposal already pending |
| 17 | `InvalidPolicy` | policy outside `{0 Additive, 1 Full}` (metadata only — see limits) |
| 100 / 101 | `InvalidAmount` / `InsufficientBalance` | vault deposit/withdraw |

---

## Honest limits and threat model

- **Single admin + timelock (60s).** No multisig/PQ quorum, no admin rotation — out of scope; rivals cover governance. Admin can propose a malicious wasm, quarantine any instance (trust assumption; event + history recorded), and rollback before migration starts. Timelock gives users a window to withdraw from v1; withdrawals stay open after the flip too.
- **Quarantine is an admin write-off, not a fix.** A quarantined instance stops blocking the fleet but stays at old schema forever until someone fixes and applies a future migration; deposits stay blocked, user withdrawals work. If the admin never quarantines, the fleet stays pending forever by design.
- **Forward-only migration.** `migrate` moves schema 1 → 2 and checks conservation. No reverse migration; rollback is code-only and disallowed after migration starts.
- **`policy` is recorded metadata only.** `publish`/`propose` validate `0|1` and store it for audit; the contract does not enforce different behavior by policy. Do not rely on it as a compatibility enforcement mechanism.
- **Preflight is not a proof or full simulator.** It reads schema/balances/token balances from RPC, predicts conservation failures, and hashes the report; the proposal stores that hash as an integrity anchor. It does not simulate `migrate_batch` or verify wasm interfaces.
- **Token donation bricks migration until quarantined.** A direct SAC transfer to a vault makes token balance exceed Σ balances (`#13 ConservationMismatch`); this is intentional strictness for the demo and can be handled by admin quarantine, not auto-forgiven.
- **v1 has no schema gate** (v1 code predates v2); gating starts with v2 code after the flip. v2 `withdraw` before migration does not update `total_deposited` (v2 state is initialized at migration from live balances).
- **Batch scanning caveat.** `migrate_batch` processes at most `limit` unprocessed attempts per call, but it may scan skipped/quarantined entries in the registry up to one full pass; work is not strictly O(limit).
- **`instances` registry grows unbounded** (one Vec in `TagState`); deploying is permissionless while idle and frozen during migration/immutable. Large fleets not benchmarked (demo is 13).
- **testnet only, unaudited.** No audit, no mainnet deployment, no formal verification.
- **RPC retention.** `stellar.expert` links and RPC `getTransaction` require index retention; `verify.mjs` treats aged-out hashes as warnings and checks live state regardless.
- **Deploy keys are in `var/keys.json`** (gitignored) for local reproduction only; never reused on mainnet.

## Design deltas vs ADR

Recorded in [ADR As-built deltas](docs/adr/0001-lurh-fleet-upgrade-safety-layer.md): `policy: u32` metadata, separate `Pending(tag)` storage key, `prev_schema`, per-epoch `Migrated`/`Failed`/`Quarantined` markers, `retry_migrate`, `quarantine_instance`, `ConservationMismatch`, `MAX_BATCH=16`, vault-common crate, instance `owner` view, withdrawal exit while unmigrated, rollback epoch cleanup, and Bun scripts under `scripts/`.

## Repo layout

```text
contracts/manager/        LurhManager (CAP-85 factory + migration control plane)
contracts/vault-common/   shared storage keys + token accounting
contracts/vault-v1/       schema 1 demo vault
contracts/vault-v2/       schema 2 demo vault (migrate + new state)
contracts/manager/testdata/  wasm fixtures used by Rust tests
scripts/                  Bun: deploy, preflight, flip, verify (lib.mjs shared)
evidence/                 committed testnet evidence (deploy, preflight, flip, verify)
docs/adr/                 ADR-0001 (decision, design, costs, risks, AI instructions)
assets/logo/              Lurh logo (SVG + PNG, transparent and paper-background variants)
video/                    HyperFrames presentation source + rendered MP4 (optional demo)
```

## Submission checklist status

- [x] Contracts + tests green (`cargo test --workspace`: 18 passed)
- [x] Testnet deployment + proof txs (`evidence/`)
- [x] No-secret read-only verification (`bun scripts/verify.mjs`: 43/43 built; 40/40 + 3 skipped from fresh checkout)
- [x] README + evidence tables + threat model
- [x] `git init` + public GitHub repo (`https://github.com/lksxyz/lurh`)
- [x] OPTIONAL demo video: `video/out/lurh-presentation.mp4` (silent, 78s)
- [x] Public repo contains full source, README, testnet contract IDs/tx hashes, and explicit How to run
- [x] No secrets or private keys committed (`var/keys.json` gitignored; `bun run demo` needs no keys)
- [x] Third-party fonts licensed (OFL notices in `video/assets/fonts/`); project code MIT-licensed (`LICENSE`)
- [x] Logo assets: `assets/logo/lurh-logo.svg`, `lurh-mark.svg`, PNG exports
- [ ] DoraHacks BUIDL submission (user account)

---

*This file is judge-facing. Normative design/rationale lives in `docs/adr/0001-lurh-fleet-upgrade-safety-layer.md`.*
