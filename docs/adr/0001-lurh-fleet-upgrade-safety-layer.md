---
adr: 0001
title: Build Lurh — a state-migration and upgrade-safety layer for Stellar CAP-85 contract fleets
status: implemented (testnet, 2026-12-31)
date: 2026-12-30
deciders: [project owner]
tags: [hackathon, stellar, soroban, cap-85, upgrade-safety, state-migration]
supersedes: draft pick "Armada" (plain CAP-85 upgrade control plane; rejected, see §4)
---

# ADR-0001 — Lurh: fleet upgrade safety layer for CAP-85

## 0. TL;DR (for humans and agents)

- **Event:** Stellar Hacks: Full Orbit (DoraHacks). Prize pool $10,000. Deadline extended to **2027-01-01 17:00 UTC** (`2027-01-02 00:00` UTC+7). ADR written 2026-12-30 → ~36h left.
- **Decision:** Build **Lurh** — the missing post-flip layer for Stellar CAP-85 contract fleets: schema-gated state migration in permissionless bounded batches, on-chain policy/rollback lock, read-only preflight, irreversible lock.
- **Why:** CAP-85 gives atomic code flips. 9 competing submissions already wrap *who may flip and how safely*. **None** handle what happens after the flip: per-instance storage migration, compatibility policy, preflight, or rollback safety after state changes — gaps the rivals explicitly disclaim.
- **One-line pitch:** CAP-85 removes N upgrade transactions. It does not remove N migration transactions. Lurh does.
- **Cost:** ~30h build budget, $0 infra, no external protocol dependencies.
- **Definition of done:** see §6. **Normative invariants:** see §5.4. **Risks:** see §8.

---

## 1. Context

### 1.1 Event constraints

| Item | Value | Source |
|---|---|---|
| Hackathon | Stellar Hacks: Full Orbit | [Ideas page](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/ideas) |
| Submission deadline | 2027-01-01 17:00 UTC (extended) | [Rules §2](https://dorahacks.io/hackathon/stellar-hacks-full-orbit/rules), event page |
| Scale | 1,990 builds, 2,618 hackers (at time of writing) | event page |
| Prizes | 1st $3,000 · 2nd $2,000 · 3rd $1,250 · 4th $1,000 · 5th $750 · 6th–10th $400 each, paid in XLM | Rules §6 |
| Submission must include | Public repo, contract IDs or tx hashes on testnet/mainnet, run instructions or live link | Rules §4 |
| Judging (100 pts) | Working product **30** · Innovation **25** · Market fit **25** · Code quality **20**. Judges clone, build, run, check on-chain references. **Unconfirmable claims count as not done.** Ties go to higher Working product. | Rules §5 |
| Payment condition | Payee passes Didit identity verification (ID + selfie) before prize payout | Rules §7 |

**Scoring consequence:** a finished, judge-runnable artifact with clickable tx hashes beats a moonshot. Working product is the largest and most tie-broken axis.

### 1.2 Protocol background (CAP-85)

Protocol 28 "Adapter" (mainnet 2026-09-16) added **CAP-85: externally managed contract executables**:

- A contract's executable can be `ContractExecutable::ExternalRef(owner_contract, tag)` instead of a fixed Wasm hash.
- The owner contract writes `env.executable_refs().set(&tag, &wasm_hash)`; the next call to every instance resolves to the new code.
- Soroban SDK v28+: `ExecutableRefs`, `ContractExecutable::ExternalRef`, `DeployerWithAddress::deploy_contract`. Protocol 30: `MuxedAddress`, `Crypto::ml_dsa_*_verify`.
- **What CAP-85 does not do:** it swaps code only. Per-instance storage stays as-is. Constructors do not re-run. There is no compatibility policy, no migration mechanism, no rollback guard once storage shape changed.

### 1.3 Competitor scan (search-indexed; treat as a floor, not ceiling)

Nine fleet/CAP-85 submissions found and studied from source (cloned and read: contracts, READMEs, APIs):

| Entry | Core pitch | Distinguishing feature |
|---|---|---|
| `mg-mg-mg/fleet` (DoraHacks BUIDL 55490) | Manager + timelock + public proposal + user exit | Anyone executes after ETA; 5-vs-5 cost benchmark; verifier script; 35 tx evidence; replay page |
| `ALIPHATICHYD/convoy` | Council-owned fleet release | M-of-N council, canary subset, post-swap `version`/`health` readback with full revert, rollback, OZ ownership handover, dashboard |
| `Olayeniii/testudo` | Quorum governor, no classic admin | ML-DSA-65 approvals, single-use bound approvals, per-scope nonces, signer rotation, fleet templates, console |
| `duolaAmengweb3/QSwitch` | Post-quantum fleet cutover (+2 other tracks) | Permissionless 1-tx cutover of 100 vaults, canary trigger, benchmarks vs Crossmint |
| `capinhoooo/decoy` | Fleet kill-switch as on-chain bug bounty | Tag repoints to frozen build on exploit; ZK anonymous claims; Registry-gated patches |
| `Terrakin99/fleetsafe` | Canary→prod two-ref gate | 4 on-chain invariant probes via `try_invoke`, verified receipt unlocks promotion, guardian 1-tx rollback, live control plane |
| `mainspring-labs/mainspring-contracts` | Owner contract written once | Per-tag timelock (raise-only), guardian cancel/rollback, per-instance `pin()` exit, factory + instance lib + spec |
| `Tekno-kraft/fleetlock-contract` | Governor + registry suite | M-of-N + timelock + guardian veto/pause, separate registry contract, companion app |
| `Babyhex7/bellgate` (DoraHacks BUIDL 55657) | Merchant payment gateway, uses CAP-85 incidentally | Merchant gateway factory; one `upgrade()` for all merchants |

Also adjacent: `Brozorec`-style confidential-token entries, MPP streaming entries, CCTP treasury entries, yield routers — **every idea category on the ideas page is saturated** (see §10 search log). Idea selection no longer differentiates; execution and an unclaimed wedge do.

### 1.4 Feature coverage matrix

`✓` built · `~` partial/incidental · `–` absent

| Feature | fleet | convoy | testudo | QSwitch | decoy | fleetsafe | mainspring | fleetlock |
|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|
| Atomic flip | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Timelock | ✓ | ✓ | – | – | ✓ | – | ✓ | ✓ |
| Multisig / quorum | – | ✓ | ✓ | – | – | – | – | ✓ |
| Canary | – | ✓ | – | ✓ | – | ✓ | – | – |
| Post-swap check | – | ✓ | ~ | – | ✓ | ✓ | – | – |
| Rollback | – | ✓ | – | – | n/a | ✓ | ✓ | – |
| Per-instance exit/pin | ~ | – | – | – | – | – | ✓ | – |
| Registry + history | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ |
| Templates / PQ | – | – | ✓ | ✓ | – | – | – | – |
| **State migration** | **–** | **–** | **–** | **–** | **–** | **–** | **–** | **–** |
| **Compatibility policy** | **–** | **–** | **–** | **–** | **–** | **–** | **–** | **–** |
| **Preflight over all instances** | **–** | **–** | **–** | **–** | **–** | **–** | **–** | **–** |
| **Immutable / renounce upgrade** | **–** | **–** | **–** | **–** | **–** | **–** | **–** | **–** |

### 1.5 The gap, in the rivals' own words

- `convoy/README.md:142` — *"Rollback restores code, not storage. If a release migrates data into a shape the old code cannot read, rolling back will not fix that. Convoy does not run migrations."*
- `mainspring-contracts/examples/tipjar-v2/src/lib.rs:4` — *"Same storage as tipjar-v1, so a spring can move a fleet between the two versions without a data migration."*
- `decoy/contracts/pool-core/src/lib.rs:4` — *"The builds differ only in how withdraw computes payouts, so a tag repoint between them never needs a storage migration."*
- `fleetsafe/README.md:137` — the probe gate is *"not a substitute for offline audits, fuzzing, or schema-migration testing"*.

Grep across all 8 repositories: **zero** `migrate` entry points; only `fleetsafe` tracks a `schema_version`, and only to reject mismatches, not to migrate.

### 1.6 What Ethereum, Solana and Sui have that Stellar does not

| Ecosystem | Good thing they have | Stellar today |
|---|---|---|
| **Ethereum** | `BeaconProxy`/`UpgradeableBeacon`: many proxies read one beacon; one beacon update moves all ([OZ proxy docs](https://docs.openzeppelin.com/contracts/4.x/api/proxy)). | Has parity via CAP-85. |
| Ethereum | Pre-upgrade validation: OZ Upgrades plugins `validateUpgrade` / `validate` reject storage-layout incompatibilities and unsafe upgrades before sending ([OZ FAQ](https://docs.openzeppelin.com/upgrades-plugins/faq), [upgrades-core](http://docs.openzeppelin.com/upgrades-plugins/api-core)). | None of the 8 entries validates compatibility; only post-flip probes. |
| Ethereum | `upgradeToAndCall` + `reinitializer`: new implementation initializes/migrates state atomically with the upgrade ([OZ writing-upgradeable](https://docs.openzeppelin.com/upgrades-plugins/writing-upgradeable)). | CAP-85 flip runs no per-instance call; constructors never re-run. |
| **Solana** | One program owns all user PDAs in many accounts; upgrade once; account layout migration is explicit app work. | N contracts → the N-account migration problem is N× harder and unattended. |
| Solana | Squads: multisig upgrade authority, time locks, read-only preflight in upgrade proposals, verified builds ([Squads action](https://github.com/magicblock-labs/.github/tree/main/actions/squads-program-upgrade), [verified builds](https://solana.com/developers/docs/programs/verified-builds)). | Timelock/multisig covered by convoy/testudo/fleetlock; preflight and build verification gate largely absent. |
| **Sui** | Package upgrade applies to all objects; validator enforces compatibility policy — Compatible / Additive / Dependency-only / Immutable, strictness only tightens — plus `UpgradeCap`; `sui client upgrade` checks rules first ([Sui custom policies](https://docs.sui.io/guides/developer/packages/custom-policies)). | No compatibility class at flip; no capability/immutable model; rollback allowed even after storage shape changed. |

**Summary:** Eth/Sui enforce pre-upgrade compatibility; Eth supports migrate-with-upgrade; Solana/Squads has preflight + multisig + verified builds; Sui has policy tightening + irreversibility. Stellar CAP-85 fleets have none of these in one layer.

---

## 2. Decision

Build **Lurh**: a minimal CAP-85 manager + instance convention + CLI that makes fleet upgrades *safe after the flip*:

1. **Schema-gated migration** — instances declare `schema_version()`; v2 business calls fail `#NotMigrated` until `migrate(from)` runs.
2. **Permissionless bounded batch runner** — `migrate_batch(tag, limit)` walks registered instances with a cursor; `try_invoke` isolates failures; resumable across txs.
3. **Policy + rollback lock** — tag records upgrade policy and target schema; `rollback` rejected once any instance migrated (`#MigrationStarted`).
4. **Irreversible lock** — `renounce_upgrade(tag)` freezes the tag forever (Sui Immutable / Solana revoked authority analog).
5. **Read-only preflight** — CLI simulates flip + migration batches against live ledger state for every instance before touching the ref; report saved as evidence.

**Stretch (drop first):** offline wasm contract-spec diff (`stellar contract info interface`) gated by policy; optional minimal status page.

---

## 3. Goals and non-goals

### Goals (observable)

- G1: 12 testnet vault instances under one CAP-85 tag, balances preserved across v1→v2.
- G2: One flip tx; pre-migration business calls rejected with a contract error.
- G3: Three permissionless batch txs reach `migrated = 12/12`; one deliberately broken instance is isolated with its error code, others proceed.
- G4: `rollback` after first migration rejected on-chain.
- G5: `renounce_upgrade` makes tag permanently immutable (propose/execute/rollback rejected).
- G6: Preflight report generated before flip (12/12 simulated OK), saved in repo evidence.
- G7: One-command verifier re-checks all of the above from public testnet RPC, without secrets.

### Non-goals

- Not a governance product: no council UI, no ML-DSA quorum, no timelock dashboard (covered by 8 rivals).
- No reverse/downgrade migrations (forward-only; rollback locked after first migration — tradeoff accepted, documented).
- No mainnet deployment, no audit claim; testnet-only, explicitly unaudited.
- No cross-chain, no confidential tokens, no PQ migration.
- No monitoring daemon / auto-rollback watcher.

---

## 4. Options considered

| Option | Verdict | Reason |
|---|---|---|
| Plain CAP-85 upgrade control plane ("Armada") | **Rejected** | 8 direct competitors incl. `mg-mg-mg/fleet` with identical timelock+proposal+exit pitch; innovation score capped. |
| **Lurh: migration + policy + preflight layer** | **Accepted** | Gap explicitly disclaimed by all 8 rivals; borrows proven Eth/Sui/Solana safety patterns; ~30h feasible. |
| Preflight-only tool (simulate + ABI diff) | Rejected as primary | Thin contract surface; easier for judges to discount as "a script"; keep preflight as a feature of Lurh. |
| Cross-project fleet explorer | Rejected | Indexer/UI product, low working-product score risk, data availability risk; weak differentiation vs rival dashboards. |
| Confidential token wallet / MPP streaming / cross-chain treasury / oracle guard | **Rejected** | 3–10+ entries each already; see §10. |

---

## 5. Design

### 5.1 Architecture

```text
        admin (timelock + deployer)
              │
              ▼
       ┌───────────────┐   executable_refs().set(tag, wasm)   ┌──────────────┐
       │  LurhManager  │──────────────────────────────────────▶│  ref entry   │
       │  (owns tag    │◀──────────────────────────────────────│  "vault"     │
       │   "vault")    │   registry: instances[], schema,      └──────┬───────┘
       └──────┬────────┘   migrated_count, cursor, target_wasm       │ ExternalRef(manager,"vault")
              │ migrate_batch(limit)                                    │
              │ try_invoke(instance.migrate(from_schema))               ▼
        ┌─────┴─────┬───────────┬───────────┐                    (resolves on each call)
        ▼           ▼           ▼           ▼
   Vault #0     Vault #1    Vault #2 …  Vault #N
   schema 1→2   schema 1→2  schema 1→2  (each keeps own state: balances/token)
```

- Manager owns the CAP-85 executable ref entries (one per tag).
- Instances are deployed by the manager (or factory) with `ExternalRef(manager, tag)`.
- State stays per instance; only the manager drives per-instance `migrate`.
- **Manager never iterates the fleet on `execute`** — flip is O(1). Migration is the batched part.

### 5.2 Contracts

#### `lurh-manager`

State per tag (`TagState`): `current_wasm`, `prev_wasm`, `current_schema`, `target_schema`, `policy: {Additive, Full}`, `pending: Option<Proposal{wasm_hash, target_schema, policy, preflight_hash, proposed_at}>`, `min_timelock`, `migrated_count`, `cursor`, `failed: Map<Address, u32>`, `immutable: bool`, `instances: Vec<Address>`, `history: Vec<UpgradeRecord>`.

| Function | Caller | Behavior |
|---|---|---|
| `__constructor(admin, min_timelock_secs)` | deploy | Set admin, timelock. |
| `publish(tag, wasm_hash, schema, policy)` | admin | One-time initial ref write; registers tag. |
| `deploy_instance(tag, salt, init_args)` | anyone | Deploys vault via `ExternalRef(manager, tag)`, registers it. |
| `propose(tag, wasm_hash, target_schema, policy, preflight_hash)` | admin | Requires `target_schema == current_schema + 1`, not immutable, target wasm uploaded. Overwrites pending only if none (or explicit cancel first). |
| `cancel(tag)` | admin | Clears pending. |
| `execute(tag, now)` | **anyone** | Rejected before `proposed_at + min_timelock` (`#TooEarly`). Writes ref, stores target schema, resets `migrated_count = 0`, `cursor = 0`, clears `failed`, appends history. |
| `migrate_batch(tag, limit) -> BatchReport` | **anyone** | `1 ≤ limit ≤ MAX_BATCH (16)`. Scans `instances` from `cursor`, at most `limit` candidates whose `schema_version() < target_schema`; per instance calls `try_invoke(instance.migrate(current_schema))`. Success → `migrated_count += 1`; failure → record `failed[instance] = code` and skip; advances cursor (wraps). Emits `BatchMigrated` event. |
| `retry_migrate(tag, instance)` | anyone | Optional explicit single-instance retry for a failed entry (clears from failed on success). |
| `rollback(tag, now)` | admin | Requires `migrated_count == 0`, else `#MigrationStarted`. Flips ref back to `prev_wasm`, resets pending/target/cursor. |
| `renounce_upgrade(tag)` | admin | Sets `immutable = true`; irreversible. |
| `tag_state(tag)`, `progress(tag)`, `pending(tag)`, `history(tag)`, `instances(tag)` | read | Views for CLI/preflight/status. |

Auth rules:
- `admin.require_auth()` on `publish`, `propose`, `cancel`, `rollback`, `renounce_upgrade`.
- `execute` and `migrate_batch` permissionless (no signature) — anyone can pay gas to push the fleet forward, like a crank; timelock already gates `execute`.
- `deploy_instance` permissionless; the deployer supplies salt + init args; instance owner is recorded inside instance.

#### Instance convention (example `lurh-vault` v1 / v2)

| Function | v1 | v2 | Notes |
|---|---|---|---|
| `__constructor(manager, tag, token, owner)` | ✓ | ✓ | Stores manager/tag, schema = 1. |
| `schema_version() -> u32` | ✓ | ✓ | Immutable storage read. |
| `migrate(from_schema: u32) -> Result<(), Error>` | – | ✓ | Only callable with `manager.require_auth()` OR by instance owner self-migrate (escape hatch). Requires `schema_version() == from_schema` and `env.current_contract_address().executable() == Wasm(manager.current_wasm(tag))`. Idempotent: already-target returns Ok (no-op). |
| `balance(user)`, `deposit()`, `withdraw()` | ✓ | ✓ | Guarded by `ensure_migrated()` → `#NotMigrated` when `schema != target_schema` and target set. |
| `total_deposited() -> i128` | – | ✓ | New v2 aggregate field computed during migrate from **v1 state** (small per-instance user list for demo), observable proof migration ran. |
| `withdraw_all(to)` | – | ✓ | New v2-only behavior, mirrors rival demos. |

Storage (demo vault):
- v1: `Manager`, `Tag`, `Token`, `Owner`, `Schema=1`, `Balances: Map<Address,i128>`, `Users: Vec<Address>`.
- v2 adds: `TotalDeposited`, and migration sets `Schema=2`, `TotalDeposited = sum(Balances)`.

Error codes: `#1 NotAdmin`, `#2 TooEarly`, `#3 NoPending`, `#4 AlreadyMigrated`, `#5 NotMigrated`, `#6 MigrationStarted`, `#7 Immutable`, `#8 NoSuchInstance`, `#9 BadSchema`, `#10 NotManager`, `#11 WrongWasm`, `#12 BatchTooLarge`.

### 5.3 Lifecycle / state machine

```text
 PUBLISHED(schema=1, wasm=v1)
    │ propose(v2, schema=2)
    ▼
 PENDING(proposed_at + timelock)
    │ execute (permissionless, after ETA)          ── cancel → PUBLISHED
    ▼
 MIGRATING(wasm=v2, target=2, migrated=0)         ── rollback allowed ONLY here (migrated==0)
    │ migrate_batch ×k (permissionless, bounded)
    ▼
 MIGRATED(migrated=N)                              ── rollback rejected #MigrationStarted
                                                      propose(schema=3) allowed (same cycle)
 any state ── renounce_upgrade ──▶ IMMUTABLE (terminal)
```

### 5.4 Normative invariants

A change violating any of these requires a new ADR.

- **INV-1:** The executable ref for a tag is written only by `publish` (once), `execute` (after timelock), or `rollback` (only when `migrated_count == 0`). No other code path writes it.
- **INV-2:** After `execute`, any instance whose `schema_version() < target_schema` rejects `deposit`/`withdraw` with `#NotMigrated`.
- **INV-3:** `migrate` is idempotent and monotonic: only `from_schema == current_schema` and `to_schema == from_schema + 1` transitions; re-invocation returns Ok or `#AlreadyMigrated`.
- **INV-4:** A migration only runs when the instance's resolved executable hash equals the manager's recorded `current_wasm` for its tag, and `from_schema` equals the manager's `current_schema`.
- **INV-5:** `rollback` returns `#MigrationStarted` whenever `migrated_count > 0`.
- **INV-6:** After `renounce_upgrade`, `propose`/`execute`/`rollback` always return `#Immutable`.
- **INV-7:** One instance failure inside `migrate_batch` never reverts the batch for others; error code recorded in `failed`; cursor advances.
- **INV-8:** Migration preserves user balances: for every user, `balance_v2(user) == balance_v1(user)`; `total_deposited() == Σ balances` at migration.
- **INV-9:** `migrate_batch` bounded: `limit ≤ 16`, work per call O(limit), resumable from stored cursor across txs.
- **INV-10:** `execute` never loops over instances (flip stays O(1)).

### 5.5 Events

`TagPublished{tag, wasm, schema, policy}`, `UpgradeProposed{tag, wasm, target_schema, preflight_hash, eta}`, `UpgradeExecuted{tag, prev_wasm, wasm, schema}`, `BatchMigrated{tag, processed, migrated_count, cursor, failed_count}`, `InstanceFailed{instance, error_code}`, `RolledBack{tag, wasm}`, `Renounced{tag}`.

### 5.6 CLI / scripts (read-only by default)

| Command | Writes? | Purpose |
|---|---|---|
| `preflight --tag` | no | For every registered instance: read state, `simulateTransaction` the flip (if pending) and each migration call; output pass/fail/CPU/error + report hash. Saved to `evidence/preflight.json`. |
| `flip --tag` | yes | Calls `execute` (builds + signs with testnet key from env/file; never committed). |
| `migrate-loop --tag --limit 5` | yes | Calls `migrate_batch` until `migrated + failed == total` or progress view says done; prints one tx hash per batch. |
| `status --tag` | no | Prints progress, failures, immutable flag, pending ETA. |
| `verify` | no | Re-reads public testnet RPC; checks INV-1..INV-8 evidence: schemas, balances preserved, failure recorded, rollback rejected, immutable. Exits non-zero on mismatch. |

Implementation language: whatever ships fastest in the spike (Rust or Bun/TS with `@stellar/stellar-sdk`); contract-facing truth stays on-chain.

---

## 6. Acceptance / demo plan (proof artifacts)

All evidence saved under `evidence/` and linked from README. Every claim must have a testnet tx hash or contract ID (rules: unconfirmed claims = not done).

| # | Step | Expected observable | Evidence to capture |
|---|---|---|---|
| 1 | Deploy manager + 12 vaults v1, fund with test XLM, deposits | 12 contract IDs, balances | `deploy.json` |
| 2 | `preflight` before flip | 12/12 simulated OK; report hash | `preflight.json` + hash |
| 3 | `propose` v2 (schema 2), wait ETA, premature `execute` | premature → `#TooEarly` (simulation) | proposal tx |
| 4 | `execute` flip | one tx; ref → v2 | **flip tx hash** |
| 5 | Call `deposit` on an unmigrated instance | rejected `#NotMigrated` (simulation/error) | error capture |
| 6 | `migrate_batch(limit=5)` ×2, then `(limit=5)` with 1 broken instance | migrated 5 → 10 → 12; broken instance recorded `failed` code `#X`, others proceed | **3 batch tx hashes** |
| 7 | `rollback` attempt | rejected `#MigrationStarted` | simulation/error capture |
| 8 | Post-migration checks | every instance `schema_version()==2`; user balances unchanged; `total_deposited()` == pre-upgrade sum; `withdraw_all` works; `deposit` works | `verify.json` |
| 9 | `renounce_upgrade` then `propose` | `#Immutable` | tx + rejection capture |
| 10 | `verify` from fresh clone | exit 0, no secrets | output log in README |

Stretch/demo-optional: minimal static status page reading `progress(tag)`; broken instance is created by deploying a vault whose migration intentionally errors (e.g., one user entry flag), kept deterministic.

---

## 7. Effort, schedule, cost

### 7.1 Time budget (single developer, ~30h)

| Work | Hours |
|---|---:|
| Spike: CAP-85 + `try_invoke` + manager-ref auth test in `cargo test` (de-risk before anything else) | 3 |
| Manager contract + vault v1/v2 + unit tests (INV-1..INV-10) | 10 |
| Testnet deploy + evidence capture (steps 1–9) | 4 |
| Preflight + migrate-loop + verify scripts | 5 |
| README (judge-first: quickstart, tx table, honest limits, threat model) + evidence sync | 6 |
| Buffer | 2 |
| **Total** | **30** |

Cut order if behind: **stop page → renounce (INV-6) → preflight → CLI sugar**. Never cut: batch runner, failure isolation (INV-7), rollback lock (INV-5), verify script, tx evidence.

### 7.2 Monetary / infra cost

| Item | Cost |
|---|---|
| Testnet XLM | $0 (Friendbot) |
| Hosting (static README/optional page) | $0 (GitHub Pages) |
| Services / APIs | $0 (public Soroban testnet RPC + explorer links) |
| External dependencies | none (no oracle, no CCTP, no facilitator) |

### 7.3 Post-hackathon cost note

If selected as winner: payee must complete Didit ID + selfie + tax form within 14 days of notice (Rules §7); XLM price at payout is volatile (Rules §6). Not a build risk; schedule it.

---

## 8. Risks and mitigations

| # | Risk | Likelihood | Impact | Mitigation / trigger |
|---|---|---|---|---|
| R1 | Judges discount Lurh as "another CAP-85 wrapper" among 8 | Med | High | README opens with rivals' own quotes (§1.5) + matrix (§1.4); title states the missing half; demo step 5 (`#NotMigrated`) shows behavior no rival has. |
| R2 | CAP-85 / SDK v30 testnet quirk blocks deploy | Low | High | 3h spike first; 8 rivals already run ExternalRef on testnet → API proven. Use SDK v30.0.1 / CLI 30.0.1 like `mg-mg-mg/fleet`. |
| R3 | Preflight `simulateTransaction` flaky or cannot simulate auth paths | Med | Med | Preflight is read-only and non-blocking (stretch-grade); cut from acceptance table, keep static report of calls. Never gate core proof on it. |
| R4 | Cross-contract auth bugs (`manager.require_auth()` in sub-call, forged migration) | Med | High | Test in spike; add negative tests: direct call by attacker → `#NotManager`, migrate with wrong wasm → `#WrongWasm`, wrong schema → `#BadSchema`. |
| R5 | Batch exceeds soroban resource limits | Med | Med | `MAX_BATCH=16`; measure CPU/storage in tests; cursor makes any smaller batch valid; document per-instance cost. |
| R6 | "Lazy migration is simpler" objection | Med | Med | README answers: dormant instances never touched; cross-instance accounting/indexers read stale data; rollback hazard; explicit gate makes state observable. |
| R7 | Rollback lock removes recovery path; judges see it as limitation | Med | Low | Documented tradeoff (forward-only migrations, same as production DB practice); `renounce` is separate; `prev_wasm` kept for pre-migration rollback only. |
| R8 | Deadline slip (36h window) | Med | High | Fixed cut order (§7.1); core contract + 3 tx hashes committed by hour 20; README draft by hour 24. |
| R9 | Testnet RPC history retention (~7 days) hides old tx | Low | Med | Record tx hashes + explorer links in README immediately; run `verify` from fresh clone near submission; evidence JSON in repo. |
| R10 | A late competitor ships the same migration idea | Med | Med | Speed + sharper proof; track on submission day; if seen, emphasize executed tx evidence & failure isolation. |
| R11 | Security/audit objection (unaudited, admin key) | High | Low | Honest trust model section: manager admin holds upgrade authority by design; timelock + rollback lock + immutable switch bound it; testnet only, unaudited stated up front. |
| R12 | Eligibility/KYC problem at payout (18+, sanctioned region, Didit) | Low | High (no payout) | Verify own eligibility against Rules §3 §7 now; unrelated to code. |
| R13 | Workspace `/tmp` clones lost; links drift | High | Low | Evidence lives in repo (`docs/`, `evidence/`), not in /tmp; cite GitHub URLs in README. |

---

## 9. Open questions (resolve in spike or drop)

1. Does `simulateTransaction` support simulating `migrate_batch` across the planned 5 instances within resource limits on testnet? If not, preflight degrades to per-instance simulation and is cut from acceptance.
2. Can the instance verify its own resolved executable hash (`Address::executable`) inside `migrate` under `ExternalRef` (INV-4)? Test first; if unavailable, bind via manager `current_wasm` argument + instance checks manager ref entry (weaker, document).
3. Anchor `preflight_hash` on-chain in `propose` (yes/no) — costs one field, zero risk; default yes.
4. Scripts in Rust or Bun/TS — pick whichever builds faster in spike.
5. Final name: **Lurh** (from Indonesian *luruh*, "to shed/fall away"; short form). Rejected: **Molt** (`wildanrhmn/molt` is already a Full Orbit entry), **Slite** (collides with slite.com), **Armada**. `lurh` has 20 GitHub repos, none relevant.

---

## 10. Sources and evidence

### Hackathon
- Ideas: https://dorahacks.io/hackathon/stellar-hacks-full-orbit/ideas
- Rules: https://dorahacks.io/hackathon/stellar-hacks-full-orbit/rules
- Event detail: https://dorahacks.io/hackathon/stellar-hacks-full-orbit/detail
- BUIDL examples: https://dorahacks.io/build/55490 (Fleet), https://dorahacks.io/build/55657 (BellGate)

### Competitor repositories (studied from source)
- https://github.com/mg-mg-mg/fleet
- https://github.com/ALIPHATICHYD/convoy
- https://github.com/Olayeniii/testudo
- https://github.com/duolaAmengweb3/QSwitch
- https://github.com/capinhoooo/decoy
- https://github.com/Terrakin99/fleetsafe
- https://github.com/mainspring-labs/mainspring-contracts
- https://github.com/Tekno-kraft/fleetlock-contract
- https://github.com/Babyhex7/bellgate (incidental CAP-85 use)

### Cross-ecosystem
- OZ Upgrades FAQ / validation: https://docs.openzeppelin.com/upgrades-plugins/faq , http://docs.openzeppelin.com/upgrades-plugins/api-core
- OZ reinitializer / writing upgradeable: https://docs.openzeppelin.com/upgrades-plugins/writing-upgradeable
- OZ proxy / beacon: https://docs.openzeppelin.com/contracts/4.x/api/proxy
- Sui custom upgrade policies: https://docs.sui.io/guides/developer/packages/custom-policies
- Sui upgrade packages: https://www.docs.sui.io/develop/publish-upgrade-packages/upgrade
- Squads program upgrade action (preflight): https://github.com/magicblock-labs/.github/tree/main/actions/squads-program-upgrade
- Solana verified builds: https://solana.com/developers/docs/programs/verified-builds

### Protocol
- CAP-85: https://github.com/stellar/stellar-protocol/blob/master/core/cap-0085.md
- Soroban SDK v28 (executable references): https://stellar.org/blog/developers/soroban-rust-sdk-v28
- Soroban SDK v30 (`_migrating` / `executable_refs`): https://docs.rs/soroban-sdk/latest/soroban_sdk/executable_refs/struct.ExecutableRefs.html

### Saturation check (why other ideas were rejected)
Searches found 3–10+ Full Orbit entries for: deposit addresses (Myriad), CLI x402/MPP checkout (upstream `stellar-cli` `stellar checkout`, `stellar-pay`, `agent-pay-stellar`), price guards (`stellar-parrot`, `oracle-firewall`), agent wallets (`keygate-for-agents`, `guard-orbit`), confidential tokens (`confidential-issuer-wizard`, `warrant`, `sealary`, `Hushfold`), MPP streaming (`tollstream`, `orbit-channels`, `orbit-pay`), cross-chain treasury (`scrub`, `guardrailxlm`, `tyche`, `Tallyrail`), yield routers (`veil`, `covenant_stellar`, `laci`), source verification (`provenance`, `orbit-receipts`).

---

## Appendix A — Instructions for AI agents

1. **Read order:** this ADR → `docs/` implementation notes → contract sources → `evidence/verify.json`.
2. **Normative:** §5.4 invariants and §6 acceptance table. If code or README contradicts them, code/README is wrong until a new ADR changes the decision.
3. **Change rules:**
   - Do not add governance/PQ/multisig features; they are out of scope (§3).
   - Do not weaken INV-5 (rollback lock) or INV-7 (failure isolation) to make a demo pass.
   - New public function or storage key → update §5.2, add a test, bump error table if needed.
4. **Evidence rule:** no claim in README without a contract ID, tx hash, or test name. Unverifiable = remove.
5. **Definition of ready-to-submit:** `cargo test --workspace` green; `verify` exits 0 from clean checkout with no secrets; README §Quickstart reproduces deploy on testnet; §6 table fully populated; no TODO/stub in shipped critical paths.
6. **Where things live (planned):**
   ```text
   contracts/manager/      LurhManager
   contracts/vault-v1/     schema 1 demo instance
   contracts/vault-v2/     schema 2 demo instance (migrate)
   scripts/                preflight, flip, migrate-loop, verify
   evidence/               deploy.json, preflight.json, tx.json, verify.json
   docs/adr/0001-lurh-fleet-upgrade-safety-layer.md   (this file)
   README.md               judge-facing
   ```
   As-built: `contracts/vault-common/` added; evidence files are `deploy.json`, `preflight.json`, `flip.json`, `verify.json`; scripts are Bun ESM + `@stellar/stellar-sdk` 17.5.0.

---

## As-built deltas (2026-12-31)

Implemented on testnet. Where code diverges from the design above, code is authoritative and the delta is listed here:

1. **Policy is `u32`.** `UpgradePolicy` enum replaced by constants `POLICY_ADDITIVE = 0`, `POLICY_FULL = 1` so args encode as plain `ScVal::U32`; error `17 InvalidPolicy` for out-of-range.
2. **Error 16 `PendingExists`** added (proposal already pending).
3. **Storage keys:** `Pending(tag)` is a separate key (SDK `#[contracttype]` cannot hold `Option<Struct>`); `prev_schema` added to `TagState` for rollback; `Failed`/`Migrated` keys are per epoch `(tag, schema, instance)` so `execute` stays O(1) and schema 3+ can re-track.
4. **`retry_migrate(tag, instance)`** added (permissionless) to clear a failure marker; the next `migrate_batch` re-attempts it.
5. **`deploy_instance(tag, salt, token, owner)`** signature extended vs original sketch; it deploys `ExternalRef` with `(manager, tag, token, owner)` constructor and appends to the registry.
6. **Vault sharing:** `contracts/vault-common` holds shared storage keys and accounting so v1/v2 storage layouts are identical; vault errors `100 InvalidAmount`, `101 InsufficientBalance` appended after shared codes.
7. **Migration checks:** `migrate(caller, from_schema, expected_wasm)` requires manager or owner auth, idempotent when already schema 2, validates executable wasm hash, and enforces conservation `token.balance(vault) == Σ user balances` before writing schema 2 (`13 ConservationMismatch`).
8. **`MAX_BATCH = 16`** exported constant; `migrate_batch` rejects `limit == 0` or `> MAX_BATCH` (`15 InvalidLimit`). Batch runs are permissionless and the cursor is persisted on success (`migrated_count`/`failed_count` incremented incrementally; `failed_count` saturating on retry clear).
9. **Rollback** restores `current_wasm = prev_wasm`, `current_schema = prev_schema`, clears pending, and is rejected when `migrated_count > 0` (`6 MigrationStarted`) or immutable (`7`). `renounce_upgrade` clears pending and freezes the tag.
10. **Evidence & verification:** committed `evidence/{deploy,preflight,flip,verify}.json`; `scripts/verify.mjs` is read-only, needs no secrets, and last run passed **35/35 checks** with **40/40 recorded txs SUCCESS**. `cargo test --workspace`: manager 11, vault-v1 3, vault-v2 2 (16 total).
11. **Testnet demo specifics (first run, superseded):** 12 vaults, batch limit 4, 3 real migration batches (4/4/4 → 4/8/11 migrated; third batch processes the poisoned vault and records failure 13), then a 4th no-op batch in evidence, poisoned vault receives 1 stroop SAC transfer to break conservation before the flip. Fleet ended stuck at `current_schema=1 target_schema=2` with 1 failed instance and 1 renounced. Superseded by iteration 2 below.

---

## Iteration 2 deltas (2026-12-31) — basic-product gaps closed

1. **Quarantine (`quarantine_instance(admin, tag, instance)`)** — per-epoch marker `(tag, target_schema, instance)`. Admin-only; clears the `Failed` marker and decrements `failed_count`; rejects already-migrated instances (`4 AlreadyMigrated`); idempotent per epoch; records `InstanceQuarantined` event and history action `6 Quarantined`. Promotion rule is now `failed_count == 0 && migrated_count + quarantined_count == total && total > 0`. `TagState`/`Progress`/`BatchReport` gained `quarantined_count`/`quarantined`; view `is_quarantined(tag, instance)` added.
2. **User exit before migration** — v2 `withdraw` and `withdraw_all` are no longer gated on schema; only `deposit` returns `#NotMigrated`. `total_deposited` is updated only when schema ≥ 2 (initialized by `migrate`). Unmigrated funds cannot be locked by a stuck migration.
3. **Lifecycle guards** — `renounce_upgrade` rejects while `current_schema != target_schema` (`6 MigrationStarted`); `deploy_instance` rejects while migration pending (`6`) or immutable (`7`).
4. **Rollback clears epoch markers** — before restoring previous code/schema, `rollback` removes `Failed`/`Migrated`/`Quarantined` keys for all registered instances at the abandoned target schema and resets `failed_count`/`quarantined_count`, so re-proposing the same schema starts clean.
5. **Claims corrected** — `policy` is recorded metadata only (no behavioral enforcement); `preflight` reads schema/balances/conservation and anchors a report hash, not a full simulator or interface diff; `migrate_batch` attempts are bounded by `limit` but scan may cover one full registry pass (not strict O(limit)); README limits updated accordingly.
6. **Testnet rerun (final evidence):** 13 instances (12 healthy + vault[12] poisoned with 1 stroop before flip); preflight predicted 12 migrate + 1 failure; 4 batches (`migrated 4→8→12`, batch 4 failed vault[12] `#13`); `quarantine_instance` promoted fleet to `current_schema=2` (`migrated=12 failed=0 quarantined=1 total=13`); rollback rejected `#6`; unmigrated withdraw succeeded; renounce succeeded and froze tag. `bun scripts/verify.mjs` → **43/43 checks, 44/44 txs SUCCESS**. `cargo test --workspace` → **18 passed** (manager 13, vault-v1 3, vault-v2 2).
