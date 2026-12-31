# Lurh — state migration for Stellar CAP-85 contract fleets

**Repository:** https://github.com/lksxyz/lurh  
**Network:** Stellar Testnet  
**Manager contract:** `CDAK3XBQ5JZLG6DPI2YXF2GRBGUXQODXCFDRZ6XJALUNF3NTHEPIFJ3P`  
**One-command verification:** `bun install && bun run demo`

## The problem

Stellar CAP-85 lets many contracts share one executable reference: changing one tag re-points every instance to new Wasm in a single transaction. That upgrades the **code**, but it does not change the **stored data** inside each instance.

If v2 expects a new storage schema, every instance still holds old-schema data. Upgrading a fleet without a migration layer creates three problems:

1. Unmigrated instances can accept deposits against data the new code does not understand.
2. One bad or inconsistent instance can block the whole fleet from completing an upgrade.
3. Rolling back the code after some instances already migrated can corrupt state.

Existing CAP-85 fleet tools govern **who may flip the tag** (timelock, multisig, canary, guardian): they do not migrate per-instance storage. Lurh provides the missing state-migration layer.

## How it works

Lurh has one manager contract, a shared vault storage library, and demo vault contracts (v1 and v2).

1. **Publish and deploy** — the manager publishes the CAP-85 tag `vault` pointing at vault v1 Wasm, then deploys 13 vault instances using `ContractExecutable::ExternalRef(manager, "vault")`. All 13 resolve their code from the same tag.
2. **Preflight and propose** — a read-only preflight checks every registered instance (schema, balances, token conservation) and produces a report hash. The admin proposes `vault v1 → vault v2, schema 1 → 2` with a 60-second timelock; the report hash is stored on-chain.
3. **Execute the code flip** — after the timelock, anyone can call `execute(tag)`. It updates the CAP-85 tag once; all 13 vaults now run v2 code. Storage is untouched, so every vault is still at `schema 1`.
4. **Schema gate** — v2 blocks `deposit` on unmigrated instances (`#5 NotMigrated`). `withdraw` and `withdraw_all` remain open so users can always exit; users are never locked in while migration is pending.
5. **Batched migration** — anyone can call `migrate_batch(tag, limit ≤ 16)`. It walks the registry with a resumable cursor and calls each instance's `migrate(caller, from_schema, expected_wasm)` through `try_invoke`, isolating failures per vault. Each `migrate` checks:
   - caller is the manager or the instance owner;
   - storage is at `from_schema`;
   - the executable hash matches the expected vault v2 Wasm;
   - token conservation: `token.balance(vault) == Σ user balances`.

   Only then does it write `schema 2` and the new `total_deposited` state.
6. **Failure isolation and quarantine** — a failed instance records its error code for the current epoch and does not revert other instances. If an instance cannot be migrated (for example, a direct 1-stroop transfer broke conservation with `#13 ConservationMismatch`), the admin can `quarantine_instance(admin, tag, instance)`. Quarantine clears the failure marker and records an `InstanceQuarantined` event and history entry. The fleet schema promotes when `failed == 0 && migrated + quarantined == total`.
7. **Post-migration locks** — once any instance has migrated, `rollback()` is rejected (`#6 MigrationStarted`). Before any migration, rollback is allowed and clears epoch markers. `renounce_upgrade()` permanently freezes the tag; it is rejected while migration is pending. `deploy_instance` is frozen during migration and after renounce.

## Key features

- **One-transaction fleet code upgrade** through CAP-85 executable references.
- **Schema-gated deposits** while keeping user withdrawals open.
- **Permissionless, bounded, resumable migration batches** (max 16 vaults per call).
- **Per-instance failure isolation** with recorded contract error codes.
- **Quarantine** for a broken instance so one vault cannot deadlock the fleet or block future upgrades.
- **Rollback lock** after migration starts; **irreversible renounce** to freeze a tag.
- **Preflight report hash** anchored in the upgrade proposal.
- **Read-only verification** (`bun run demo`) with no keys and no transactions sent.
- **Machine-readable evidence** in `evidence/` and committed testnet transactions.

## Live testnet result

13 vaults under tag `vault`; 12 healthy and vault[12] deliberately given +1 stroop by direct SAC transfer.

| Step | Evidence |
|---|---|
| Manager | [`CDAK3XBQ5JZLG6DPI2YXF2GRBGUXQODXCFDRZ6XJALUNF3NTHEPIFJ3P`](https://stellar.expert/explorer/testnet/contract/CDAK3XBQ5JZLG6DPI2YXF2GRBGUXQODXCFDRZ6XJALUNF3NTHEPIFJ3P) |
| Execute flip (all 13 vaults → v2 code) | [tx `fff615ac…22475a`](https://stellar.expert/explorer/testnet/tx/fff615ac9f64ad57d33bbfb0d1648c53728dd26355e69ce781164cb98a22475a) |
| Batch #1 / #2 / #3 | [4](https://stellar.expert/explorer/testnet/tx/be780128f5d8fa0372ff69b4f23627257261417444a7f5b4a4c1f881132bd97b) → [8](https://stellar.expert/explorer/testnet/tx/ad522a6af3a8527d179de07fc84c192422b0646f9f7965d8a8846777db75a7ed) → [12](https://stellar.expert/explorer/testnet/tx/8804d2da0bb63221ee7daff79caac98e61f2b0491deb525c26c47cde6e6dcfad) migrated |
| Batch #4 | [vault[12] fails `#13 ConservationMismatch`](https://stellar.expert/explorer/testnet/tx/59170527485bb0e2413c84b7e1f6ec85a761a696d071666c708b67afff274ae1) |
| Quarantine | [clears failure, promotes fleet schema to 2](https://stellar.expert/explorer/testnet/tx/457dd968a47eb6f72225aa98ed593e1e882b0f43ffe7b1fbb2b27eb953588101) |
| Renounce | [tag immutable](https://stellar.expert/explorer/testnet/tx/c179bd4421bcb45f11b77f250101853c25f824a7911df3f663e3954942ca081d) |

**Final state:** `total=13 migrated=12 failed=0 quarantined=1 current_schema=2 target_schema=2 immutable=true`  
**Read-only verification:** `43/43 checks passed`, all `44/44` recorded transactions confirmed on testnet.  
**Demo video:** silent 78-second light-theme presentation at `video/out/lurh-presentation.mp4`.

## Tech stack

- **Contracts:** Rust `1.91` minimum, `soroban-sdk 30.1.0`, Stellar CLI `30.1.0`, CAP-85 executable references (`ContractExecutable::ExternalRef`, `executable_refs()`), Stellar Asset Contract (native XLM SAC).
- **Contracts layout:** `LurhManager`, `vault-common` shared storage/accounting library, `vault-v1`, `vault-v2`.
- **Tests:** `cargo test --workspace` — 18 passing (manager 13, vault-v1 3, vault-v2 2).
- **Scripts:** Bun 1.5 + TypeScript ESM (`@stellar/stellar-sdk 17.5.0`) for deploy, preflight, flip, and verify.
- **Demo video:** HyperFrames `0.10.84` HTML/CSS/GSAP composition rendered to MP4.
- **Network:** Stellar Testnet RPC (`https://soroban-testnet.stellar.org`), Friendbot for throwaway test accounts.

## How to run

**One-command judge demo** (no keys, no transactions, no environment variables):

```bash
bun install
bun run demo
```

`bun run demo` reads `evidence/` and public testnet RPC, checks all recorded transaction hashes, manager/vault state, balances, rejection codes, quarantine state, and simulations. Last run: **43/43 checks passed**.

**Build and test from source:**

```bash
stellar contract build          # builds manager, vault-v1, vault-v2 wasm
cargo test --workspace          # 18 tests
bun run demo
```

**Full testnet reproduction** (creates random test accounts funded by Friendbot):

```bash
bun scripts/deploy.mjs
bun scripts/preflight.mjs
bun scripts/flip.mjs
bun scripts/verify.mjs
```

No private keys or environment variables are required for verification. `var/keys.json` is gitignored and never committed.

## Hackathon requirements and honest limits

- **Open-source repo:** public GitHub repository with full source, README, tests, and scripts; MIT `LICENSE`.
- **Runs on Stellar:** testnet contract IDs and transaction hashes above; `evidence/deploy.json`, `preflight.json`, `flip.json`, `verify.json`.
- **Clear instructions:** README has **Who it is for**, **How to run**, one-command demo, and full reproduction steps.
- **Original work:** all contracts, scripts, tests, and presentation authored for this submission; third-party font licenses (Inter, JetBrains Mono — OFL) included in `video/assets/fonts/`.
- **No secrets:** tracked-file scan is clean; `var/` is ignored.

**Limits (deliberately stated):** testnet only and unaudited; single admin + 60-second timelock, no multisig/PQ quorum or admin rotation; `policy` is recorded metadata only and does not alter enforcement; preflight predicts state/conservation and anchors a report hash but does not fully simulate migration or diff Wasm interfaces; migration is forward-only; a strict conservation mismatch blocks migration until the admin quarantines the instance; registry size is unbounded and batch scanning is not strictly O(limit); no large-fleet benchmark beyond 13 instances.
