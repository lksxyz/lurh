# Lurh — upgrade safety + state migration for Stellar CAP-85 fleets

**Stellar Hacks: Full Orbit** entry.

CAP-85 removes N upgrade transactions for an instance fleet — it does **not** remove N state-migration transactions. The nine competing Full Orbit fleet/upgrade submissions answer *who may flip the ref and how safely*. None handle what happens **after** the flip: per-instance storage still holds the old schema.

Lurh is the missing layer:

- **Schema gate** — every instance reports `schema_version()`. After the flip, unmigrated instances reject business calls with `#NotMigrated` until migrated.
- **Permissionless bounded migration** — `migrate_batch(tag, limit ≤ 16)` walks the registry with a resumable cursor, isolates failures via `try_invoke`, records per-instance error codes, and promotes the fleet schema only when every instance succeeded.
- **Rollback lock** — `rollback()` restores previous code **only while zero instances have migrated**; afterwards `#MigrationStarted`. This is the invariant every rival explicitly lacks.
- **Preflight** — read-only compatibility report over every instance, anchored on-chain in the proposal (`preflight_hash`).
- **Irreversible lock** — `renounce_upgrade()` freezes the tag forever (Sui `UpgradeCap`-style).

Live on Stellar testnet. Read-only verification passes with no secrets: 35/35 checks in a built repo; 32/32 (+3 skipped wasm-hash checks) from a fresh checkout without `target/`.

---

## Quickstart verification (no secrets, no transactions)

Prerequisites: Bun (`bun`), Rust 1.91+, Stellar CLI 30.1.0 (only for building).

```bash
stellar contract build          # builds 3 wasm into target/wasm32v1-none/release/
cargo test --workspace          # 16 tests (manager 11, vault-v1 3, vault-v2 2)
bun install
bun scripts/verify.mjs          # read-only: reads evidence/ + live testnet RPC, sends nothing
```

`verify` exits non-zero if any claim below fails. It checks recorded tx hashes on-chain, live manager/vault state, balances, rejection error codes, and live v2 behavior via simulation. Last runs: **35/35 checks passed, 40/40 recorded transactions `SUCCESS`** (built repo); **32/32 + 3 skipped wasm-hash checks** from a fresh copy with no `target/`, no `var/`, no secrets.

## Full reproduction on testnet (needs testnet funds, no existing keys)

```bash
bun scripts/deploy.mjs          # fresh manager + 12 vaults + deposits + poisoned vault; keys → var/keys.json (gitignored)
bun scripts/preflight.mjs       # read-only report; writes evidence/preflight.json
bun scripts/flip.mjs            # propose → timelock → flip → batches → rollback check → renounce; writes evidence/flip.json
bun scripts/verify.mjs          # verification of the fresh run
```

`deploy.mjs` creates two random keys and funds them via Friendbot. Everything else uses only the testnet RPC.

---

## Live testnet evidence

Network: Stellar testnet · RPC `https://soroban-testnet.stellar.org` · explorer links use `stellar.expert/explorer/testnet`.

| Item | Value |
|---|---|
| Manager contract | [`CCJVEWK3AXHFJWE72OFOK2EO5PER3JAID6LV6HHNKXLFYVUPAJDI3G2Y`](https://stellar.expert/explorer/testnet/contract/CCJVEWK3AXHFJWE72OFOK2EO5PER3JAID6LV6HHNKXLFYVUPAJDI3G2Y) |
| Manager deploy tx | [`2ee90045…36c6b75`](https://stellar.expert/explorer/testnet/tx/2ee90045bb96cb9154b33a077c7fc8d0bfd54620874afe7add1cfe70336c6b75) |
| vault v1 wasm hash | `cc1168d2edf5d54a712d8686b0f90a5dd02dd40aeee86cdfd17721608e140f41` |
| vault v2 wasm hash | `1c55b4dbbd980fe49e170f94e5d4ce18b0fd889c2579e601822f21534eae1b35` |
| Tag `vault` registry | 12 instances (see `evidence/deploy.json` for all IDs, deposits, tx hashes) |
| Preflight report hash (on-chain in proposal) | `58b3bf1742f236828ef3656cdb3994042c99ceb795305f3a0e54c4bd34ba5755` |
| Propose tx (schema 2, Full policy) | [`d8c7473e…e3d312d`](https://stellar.expert/explorer/testnet/tx/d8c7473e9cf92d5dc494f105d3b492c599bc7f9a8a05ba7bed6d96b78e3d312d) |
| Execute (CAP-85 ref flip) tx | [`1ee4e268…424d393`](https://stellar.expert/explorer/testnet/tx/1ee4e268b84f75cbaf49675708a2b9fedaf3f58a75e5a6859e5c35d77424d393) |
| migrate_batch #1 (4 vaults) | [`bb73b156…fe86ae`](https://stellar.expert/explorer/testnet/tx/bb73b156d4b6016bae61b0785eb9d6439c3588a95e6e82b5ecb1c35bd9fe86ae) |
| migrate_batch #2 (4 vaults) | [`68eb76ed…53ba0`](https://stellar.expert/explorer/testnet/tx/68eb76ed4cb3ed4c914cfe642176e84ae170f58235eaf1be4c9e51ef41d53ba0) |
| migrate_batch #3 (3 ok, 1 isolated failure) | [`bf1b1496…38826a`](https://stellar.expert/explorer/testnet/tx/bf1b1496850d419c72e1ca8cb7e418220f01642f6f0f2b014975998a9b38826a) |
| Renounce tx (tag immutable) | [`da5dad07…fcd553`](https://stellar.expert/explorer/testnet/tx/da5dad071e6c295c5972af6cdda2b722a733b7f76f9d3973905a248e6dfcd553) |
| Poisoned vault (conservation broken) | `CD6TOOKIAWQJEJK3ETABZNHTL7VJVZEXJTRQZU42ZHS7MRIJXKG76MQU` — stays schema 1, failure code `13` (`ConservationMismatch`) |
| Final progress | `total=12 migrated=11 failed=1 current_schema=1 target_schema=2 immutable=true` |

### Claim → proof

| Claim | Evidence |
|---|---|
| One tx re-points all 12 vaults from v1 to v2 code | Execute tx above; `verify` confirms every vault reports `version()=2` while 11 are `schema_version()=2` and 1 stays schema 1 (state not touched by flip) |
| Unmigrated instances are blocked | Post-flip simulated `deposit` on vault[0] → `HostError: Error(Contract, #5)` (`NotMigrated`), captured in `evidence/flip.json` |
| Migration is permissionless, bounded, resumable | 3 batch txs by a non-admin-style call (`execute`, `migrate_batch` need no admin auth) — cursor 4 → 8 → 0 with 11 migrated, 1 failed |
| Failures are isolated, not fatal | vault[11] donation of 1 stroop broke conservation; batch #3 migrated 3 others and recorded code 13 for vault[11]; fleet schema stays pending until all succeed |
| Rollback refused after any migration | Simulated `rollback(admin)` → `HostError: Error(Contract, #6)` (`MigrationStarted`) |
| Preflight anchored before flip | `proposal.preflight_hash == sha256(preflight report) == 58b3bf…`; preflight flagged vault[11] before the flip |
| Timelock enforced | Simulated `execute` before ETA → `HostError: Error(Contract, #2)` (`TooEarly`) |
| Renounce makes tag immutable | After renounce: simulated `propose` → `#7 Immutable`; `rollback` → `#7`; `migrate_batch` → `#7` |
| Balances preserved across migration | `verify`: each migrated vault `total_deposited == Σ balances == SAC token balance`; live simulation `deposit` on vault[0] returns new balance |
| No admin required for `execute`, `migrate_batch`, `retry_migrate` | Signatures take no admin; auth only on instance `migrate` (manager or owner) |

Full machine-readable evidence: `evidence/deploy.json`, `evidence/preflight.json`, `evidence/flip.json`, `evidence/verify.json`.

---

## Architecture

```text
LurhManager (contracts/manager)
 ├─ publish(tag, wasm_hash, schema, policy)      one-time, sets CAP-85 ExternalRef tag
 ├─ propose(admin, ..., preflight_hash)          timelocked, admin-auth
 ├─ execute(tag)                                 permissionless after timelock, O(1) ref write
 ├─ cancel / rollback(admin)                     rollback allowed only while migrated_count == 0
 ├─ renounce_upgrade(admin)                      irreversible freeze
 ├─ deploy_instance(tag, salt, token, owner)     deploys ExternalRef instance, appends registry
 ├─ migrate_batch(tag, limit)                    permissionless; bounded 1..=16; try_invoke isolation
 ├─ retry_migrate(tag, instance)                 clears failure marker (permissionless)
 └─ views: tag_state, pending, progress, history, instances, failed_code

vault-v1 / vault-v2 (share contracts/vault-common storage layout)
 ├─ balance, deposit, withdraw
 ├─ v2: migrate(caller, from_schema, expected_wasm)  auth = manager OR owner; checks schema + wasm hash + conservation
 ├─ v2: deposit/withdraw/withdraw_all gated on schema_version >= 2
 └─ v2: total_deposited (new v2 state)
```

Key invariants (normative list in [ADR §5.4](docs/adr/0001-lurh-fleet-upgrade-safety-layer.md)):
- `execute`/`renounce_upgrade` do not iterate instances; the CAP-85 tag flip is one storage write.
- Migration state is tracked per epoch `(tag, target_schema, instance)` so a later schema 3 can re-run batches without stale markers.
- A failed instance can never be silently skipped: fleet schema promotes only when `migrated_count == total && failed_count == 0`.
- `rollback` is impossible once `migrated_count > 0` (`#MigrationStarted`).
- `migrate` is idempotent, binds to the expected wasm hash, and checks token conservation before writing schema 2.

### Error codes (selected)

| Code | Name | When |
|---|---|---|
| 2 | `TooEarly` | `execute` before `proposed_at + min_timelock` |
| 4 | `AlreadyMigrated` | vault `migrate` on schema ≥ 2 (returns Ok idempotently; unused code reserved) |
| 5 | `NotMigrated` | v2 business call while `schema_version < 2` |
| 6 | `MigrationStarted` | `rollback` after ≥1 instance migrated |
| 7 | `Immutable` | any mutation after `renounce_upgrade` |
| 9 | `BadSchema` | wrong schema step (`target != current + 1` or mismatched `from`) |
| 10 | `NotManager` | vault `migrate` caller is neither manager nor owner |
| 11 | `WrongWasm` | vault executable hash ≠ expected wasm hash |
| 13 | `ConservationMismatch` | `token.balance(vault) != Σ user balances` at migrate |
| 15 | `InvalidLimit` | `migrate_batch` limit 0 or > 16 |
| 16 | `PendingExists` | proposal already pending |
| 17 | `InvalidPolicy` | policy outside `{0 Additive, 1 Full}` |
| 100 / 101 | `InvalidAmount` / `InsufficientBalance` | vault deposit/withdraw |

---

## Honest limits and threat model

- **Single admin + timelock (60s).** No multisig/PQ quorum — explicitly out of scope; rivals cover that axis. The admin can propose a malicious wasm within policy; timelock gives an exit window (users hold balances inside instances and can withdraw on v1/v2; `pin`/per-instance exit is left to fleets that want it).
- **Forward-only migration.** `migrate` moves schema 1 → 2 and checks conservation. No reverse migration tooling; rollback is code-only and disallowed after migration starts.
- **A poisoned instance halts promotion by design.** The poisoned vault stays schema 1 with recorded failure; operator uses `retry_migrate` (e.g., after fixing the discrepancy) or the vault owner calls `migrate` directly as an escape hatch. There is no on-chain "skip instance" — skipping would hide data loss.
- **v1 has no gate** (v1 code predates the schema gate and accepts deposits regardless); gating starts with v2 code after the flip.
- **testnet only, unaudited.** No audit, no mainnet deployment, no formal verification.
- **RPC retention.** `stellar.expert` links and RPC `getTransaction` require index retention; `verify.mjs` treats aged-out hashes as warnings but fails on FAILED/active mismatches and checks live state regardless.
- **Deploy keys are in `var/keys.json`** (gitignored) for local reproduction only; never reused on mainnet.

## Design deltas vs ADR

Recorded in [ADR §As-built deltas](docs/adr/0001-lurh-fleet-upgrade-safety-layer.md): `policy: u32` (`Additive=0, Full=1`), separate `Pending(tag)` storage key, `prev_schema`, per-epoch `Migrated`/`Failed` markers, `retry_migrate`, `ConservationMismatch`, `MAX_BATCH=16`, vault-common crate, instance `owner` view, and Bun scripts under `scripts/`.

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
```

## Submission checklist status

- [x] Contracts + tests green (`cargo test --workspace`: 16 passed)
- [x] Testnet deployment + proof txs (`evidence/`)
- [x] No-secret read-only verification (`bun scripts/verify.mjs`: 35/35 built / 32/32 fresh copy)
- [x] README + evidence tables + threat model
- [ ] `git init` + public GitHub repo push (user credentials)
- [ ] DoraHacks BUIDL submission (user account)

---

*This file is judge-facing. Normative design/rationale lives in `docs/adr/0001-lurh-fleet-upgrade-safety-layer.md`.*
