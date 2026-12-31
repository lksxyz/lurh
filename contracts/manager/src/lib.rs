#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN,
    ContractExecutable, ContractExecutableRef, Env, InvokeError, IntoVal, String, Symbol, Val,
    Vec,
};

#[contractevent]
pub struct TagPublished {
    #[topic]
    pub tag: String,
    pub wasm_hash: BytesN<32>,
    pub schema: u32,
    pub policy: u32,
}

#[contractevent]
pub struct UpgradeProposed {
    #[topic]
    pub tag: String,
    pub wasm_hash: BytesN<32>,
    pub target_schema: u32,
    pub preflight_hash: BytesN<32>,
    pub proposed_at: u64,
}

#[contractevent]
pub struct UpgradeCancelled {
    #[topic]
    pub tag: String,
    pub wasm_hash: BytesN<32>,
}

#[contractevent]
pub struct UpgradeExecuted {
    #[topic]
    pub tag: String,
    pub prev_wasm: BytesN<32>,
    pub wasm_hash: BytesN<32>,
    pub target_schema: u32,
}

#[contractevent]
pub struct RolledBack {
    #[topic]
    pub tag: String,
    pub wasm_hash: BytesN<32>,
    pub schema: u32,
}

#[contractevent]
pub struct InstanceDeployed {
    #[topic]
    pub tag: String,
    pub instance: Address,
}

#[contractevent]
pub struct BatchMigrated {
    #[topic]
    pub tag: String,
    pub processed: u32,
    pub migrated: u32,
    pub failed: u32,
    pub quarantined: u32,
    pub total: u32,
    pub cursor: u32,
}

#[contractevent]
pub struct InstanceFailed {
    #[topic]
    pub tag: String,
    pub instance: Address,
    pub schema: u32,
    pub code: u32,
}

#[contractevent]
pub struct InstanceQuarantined {
    #[topic]
    pub tag: String,
    pub instance: Address,
    pub schema: u32,
}

#[contractevent]
pub struct UpgradeRenounced {
    #[topic]
    pub tag: String,
}

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ManagerError {
    NotAdmin = 1,
    TooEarly = 2,
    NoPending = 3,
    AlreadyMigrated = 4,
    NotMigrated = 5,
    MigrationStarted = 6,
    Immutable = 7,
    NoSuchInstance = 8,
    BadSchema = 9,
    NotManager = 10,
    WrongWasm = 11,
    BatchTooLarge = 12,
    TagNotFound = 13,
    TagExists = 14,
    InvalidLimit = 15,
    PendingExists = 16,
    InvalidPolicy = 17,
}

pub const POLICY_ADDITIVE: u32 = 0;
pub const POLICY_FULL: u32 = 1;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proposal {
    pub wasm_hash: BytesN<32>,
    pub target_schema: u32,
    pub policy: u32,
    pub preflight_hash: BytesN<32>,
    pub proposed_at: u64,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HistoryAction {
    Published = 0,
    Proposed = 1,
    Cancelled = 2,
    Executed = 3,
    RolledBack = 4,
    Renounced = 5,
    Quarantined = 6,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpgradeRecord {
    pub action: HistoryAction,
    pub wasm_hash: BytesN<32>,
    pub schema: u32,
    pub ledger: u32,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TagState {
    pub current_wasm: BytesN<32>,
    pub prev_wasm: BytesN<32>,
    pub current_schema: u32,
    pub prev_schema: u32,
    pub target_schema: u32,
    pub policy: u32,
    pub migrated_count: u32,
    pub failed_count: u32,
    pub quarantined_count: u32,
    pub cursor: u32,
    pub immutable: bool,
    pub instances: Vec<Address>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Progress {
    pub total: u32,
    pub migrated: u32,
    pub failed: u32,
    pub quarantined: u32,
    pub cursor: u32,
    pub current_schema: u32,
    pub target_schema: u32,
    pub immutable: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    Admin,
    MinTimelock,
    Tag(String),
    Pending(String),
    History(String),
    Failed(InstanceEpochKey),
    Migrated(InstanceEpochKey),
    Quarantined(InstanceEpochKey),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstanceEpochKey {
    pub tag: String,
    pub schema: u32,
    pub instance: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchReport {
    pub processed: u32,
    pub migrated: u32,
    pub failed: u32,
    pub quarantined: u32,
    pub total: u32,
    pub cursor: u32,
}

pub const MAX_BATCH: u32 = 16;
const ABORT_CODE: u32 = u32::MAX;

const TTL_THRESHOLD: u32 = 4_096;
const TTL_EXTEND_TO: u32 = 100_000;

#[contract]
pub struct LurhManager;

#[contractimpl]
impl LurhManager {
    pub fn __constructor(env: Env, admin: Address, min_timelock_secs: u64) {
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage()
            .instance()
            .set(&DataKey::MinTimelock, &min_timelock_secs);
    }

    pub fn version(_env: Env) -> u32 {
        1
    }

    pub fn admin(env: Env) -> Address {
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .expect("admin set in constructor")
    }

    pub fn min_timelock(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::MinTimelock)
            .expect("timelock set in constructor")
    }

    /// One-time publication of a tag: writes the executable reference and
    /// stores the initial schema and policy.
    pub fn publish(
        env: Env,
        admin: Address,
        tag: String,
        wasm_hash: BytesN<32>,
        schema: u32,
        policy: u32,
    ) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        if schema == 0 {
            return Err(ManagerError::BadSchema);
        }
        if policy > POLICY_FULL {
            return Err(ManagerError::InvalidPolicy);
        }
        let key = DataKey::Tag(tag.clone());
        if env.storage().persistent().has(&key) {
            return Err(ManagerError::TagExists);
        }

        env.executable_refs().set(&tag, &wasm_hash);
        env.executable_refs()
            .extend_ttl(&tag, TTL_THRESHOLD, TTL_EXTEND_TO);

        let state = TagState {
            current_wasm: wasm_hash.clone(),
            prev_wasm: wasm_hash.clone(),
            current_schema: schema,
            prev_schema: schema,
            target_schema: schema,
            policy,
            migrated_count: 0,
            failed_count: 0,
            quarantined_count: 0,
            cursor: 0,
            immutable: false,
            instances: Vec::new(&env),
        };
        put_tag(&env, &tag, &state);
        push_history(&env, &tag, HistoryAction::Published, wasm_hash.clone(), schema);
        TagPublished {
            tag,
            wasm_hash,
            schema,
            policy,
        }
        .publish(&env);
        Ok(())
    }

    pub fn propose(
        env: Env,
        admin: Address,
        tag: String,
        wasm_hash: BytesN<32>,
        target_schema: u32,
        policy: u32,
        preflight_hash: BytesN<32>,
    ) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        let state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        if policy > POLICY_FULL {
            return Err(ManagerError::InvalidPolicy);
        }
        if state.current_schema != state.target_schema
            || target_schema != state.current_schema + 1
        {
            return Err(ManagerError::BadSchema);
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::Pending(tag.clone()))
        {
            return Err(ManagerError::PendingExists);
        }
        let proposed_at = env.ledger().timestamp();
        let proposal = Proposal {
            wasm_hash: wasm_hash.clone(),
            target_schema,
            policy,
            preflight_hash: preflight_hash.clone(),
            proposed_at,
        };
        let pending_key = DataKey::Pending(tag.clone());
        env.storage().persistent().set(&pending_key, &proposal);
        env.storage()
            .persistent()
            .extend_ttl(&pending_key, TTL_THRESHOLD, TTL_EXTEND_TO);
        push_history(
            &env,
            &tag,
            HistoryAction::Proposed,
            wasm_hash.clone(),
            target_schema,
        );
        UpgradeProposed {
            tag,
            wasm_hash,
            target_schema,
            preflight_hash,
            proposed_at,
        }
        .publish(&env);
        Ok(())
    }

    pub fn cancel(env: Env, admin: Address, tag: String) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        let state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        let pending_key = DataKey::Pending(tag.clone());
        let pending: Proposal = env
            .storage()
            .persistent()
            .get(&pending_key)
            .ok_or(ManagerError::NoPending)?;
        env.storage().persistent().remove(&pending_key);
        push_history(
            &env,
            &tag,
            HistoryAction::Cancelled,
            pending.wasm_hash.clone(),
            pending.target_schema,
        );
        UpgradeCancelled {
            tag,
            wasm_hash: pending.wasm_hash,
        }
        .publish(&env);
        Ok(())
    }

    /// Permissionless after the timelock expires. Writes the executable ref
    /// once and never iterates the registered instances.
    pub fn execute(env: Env, tag: String) -> Result<(), ManagerError> {
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        let pending_key = DataKey::Pending(tag.clone());
        let pending: Proposal = env
            .storage()
            .persistent()
            .get(&pending_key)
            .ok_or(ManagerError::NoPending)?;
        let min_timelock: u64 = env
            .storage()
            .instance()
            .get(&DataKey::MinTimelock)
            .expect("timelock set in constructor");
        if env.ledger().timestamp() < pending.proposed_at + min_timelock {
            return Err(ManagerError::TooEarly);
        }

        env.executable_refs().set(&tag, &pending.wasm_hash);
        env.executable_refs()
            .extend_ttl(&tag, TTL_THRESHOLD, TTL_EXTEND_TO);

        state.prev_wasm = state.current_wasm.clone();
        state.prev_schema = state.current_schema;
        state.current_wasm = pending.wasm_hash.clone();
        state.policy = pending.policy;
        state.target_schema = pending.target_schema;
        state.migrated_count = 0;
        state.failed_count = 0;
        state.quarantined_count = 0;
        state.cursor = 0;
        if state.instances.is_empty() {
            state.current_schema = pending.target_schema;
        }
        put_tag(&env, &tag, &state);
        env.storage().persistent().remove(&pending_key);

        push_history(
            &env,
            &tag,
            HistoryAction::Executed,
            pending.wasm_hash.clone(),
            pending.target_schema,
        );
        UpgradeExecuted {
            tag,
            prev_wasm: state.prev_wasm,
            wasm_hash: pending.wasm_hash,
            target_schema: pending.target_schema,
        }
        .publish(&env);
        Ok(())
    }

    /// Permissionless, bounded, resumable migration. Visits at most `limit`
    /// instances per call, isolates failures with `try_invoke`, and promotes
    /// `current_schema` to `target_schema` once every instance succeeded.
    pub fn migrate_batch(env: Env, tag: String, limit: u32) -> Result<BatchReport, ManagerError> {
        if limit == 0 || limit > MAX_BATCH {
            return Err(ManagerError::InvalidLimit);
        }
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        let total = state.instances.len();
        if total == 0 || state.current_schema == state.target_schema {
            return Ok(BatchReport {
                processed: 0,
                migrated: state.migrated_count,
                failed: state.failed_count,
                quarantined: state.quarantined_count,
                total,
                cursor: state.cursor,
            });
        }

        let target_schema = state.target_schema;
        let from_schema = state.current_schema;
        let expected_wasm = state.current_wasm.clone();
        let mut cursor = state.cursor % total;
        let mut scanned = 0u32;
        let mut attempts = 0u32;
        let mut processed = 0u32;

        while scanned < total && attempts < limit {
            let idx = cursor % total;
            let instance = state
                .instances
                .get(idx)
                .ok_or(ManagerError::NoSuchInstance)?;
            cursor = (idx + 1) % total;
            scanned += 1;

            let epoch = InstanceEpochKey {
                tag: tag.clone(),
                schema: target_schema,
                instance: instance.clone(),
            };
            if env.storage().persistent().has(&DataKey::Failed(epoch.clone()))
                || env
                    .storage()
                    .persistent()
                    .has(&DataKey::Migrated(epoch.clone()))
                || env
                    .storage()
                    .persistent()
                    .has(&DataKey::Quarantined(epoch.clone()))
            {
                continue;
            }
            attempts += 1;
            processed += 1;

            let args: Vec<Val> = Vec::new(&env);
            let schema_res = env.try_invoke_contract::<u32, InvokeError>(
                &instance,
                &Symbol::new(&env, "schema_version"),
                args.clone(),
            );
            let current: u32 = match schema_res {
                Ok(Ok(v)) => v,
                Ok(Err(_)) => {
                    record_failure(&env, &mut state, &epoch, ABORT_CODE);
                    continue;
                }
                Err(Ok(err)) => {
                    record_failure(&env, &mut state, &epoch, invoke_code(err));
                    continue;
                }
                Err(Err(_)) => {
                    record_failure(&env, &mut state, &epoch, ABORT_CODE);
                    continue;
                }
            };

            if current >= target_schema {
                mark_migrated(&env, &mut state, &epoch);
                continue;
            }
            if current != from_schema {
                record_failure(&env, &mut state, &epoch, ManagerError::BadSchema as u32);
                continue;
            }

            let mut args: Vec<Val> = Vec::new(&env);
            let caller = env.current_contract_address();
            args.push_back(caller.into_val(&env));
            args.push_back(from_schema.into_val(&env));
            args.push_back(expected_wasm.clone().into_val(&env));
            let migrated = env.try_invoke_contract::<(), InvokeError>(
                &instance,
                &Symbol::new(&env, "migrate"),
                args,
            );
            match migrated {
                Ok(Ok(())) => mark_migrated(&env, &mut state, &epoch),
                Ok(Err(_)) => record_failure(&env, &mut state, &epoch, ABORT_CODE),
                Err(Ok(err)) => record_failure(&env, &mut state, &epoch, invoke_code(err)),
                Err(Err(_)) => record_failure(&env, &mut state, &epoch, ABORT_CODE),
            }
        }

        state.cursor = if total == 0 { 0 } else { cursor };
        if state.failed_count == 0
            && state.migrated_count + state.quarantined_count == total
            && total > 0
        {
            state.current_schema = target_schema;
        }
        put_tag(&env, &tag, &state);

        BatchMigrated {
            tag,
            processed,
            migrated: state.migrated_count,
            failed: state.failed_count,
            quarantined: state.quarantined_count,
            total,
            cursor: state.cursor,
        }
        .publish(&env);

        Ok(BatchReport {
            processed,
            migrated: state.migrated_count,
            failed: state.failed_count,
            quarantined: state.quarantined_count,
            total,
            cursor: state.cursor,
        })
    }

    /// Clears a recorded failure so the next `migrate_batch` retries the
    /// instance. Permissionless.
    pub fn retry_migrate(env: Env, tag: String, instance: Address) -> Result<(), ManagerError> {
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        let epoch = InstanceEpochKey {
            tag: tag.clone(),
            schema: state.target_schema,
            instance,
        };
        let key = DataKey::Failed(epoch);
        if !env.storage().persistent().has(&key) {
            return Err(ManagerError::NoSuchInstance);
        }
        env.storage().persistent().remove(&key);
        state.failed_count = state.failed_count.saturating_sub(1);
        put_tag(&env, &tag, &state);
        Ok(())
    }

    /// Admin writes off one unmigratable instance for the current target
    /// schema. Clears its failure marker; once every other instance is
    /// migrated/quarantined the schema promotes. Idempotent per epoch.
    pub fn quarantine_instance(
        env: Env,
        admin: Address,
        tag: String,
        instance: Address,
    ) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }

        let target = state.target_schema;
        let epoch = InstanceEpochKey {
            tag: tag.clone(),
            schema: target,
            instance: instance.clone(),
        };
        let qkey = DataKey::Quarantined(epoch.clone());
        if env.storage().persistent().has(&qkey) {
            return Ok(());
        }
        if state.current_schema == state.target_schema {
            return Err(ManagerError::AlreadyMigrated);
        }
        if !state.instances.iter().any(|a| a == instance) {
            return Err(ManagerError::NoSuchInstance);
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::Migrated(epoch.clone()))
        {
            return Err(ManagerError::AlreadyMigrated);
        }
        let fkey = DataKey::Failed(epoch.clone());
        if env.storage().persistent().has(&fkey) {
            env.storage().persistent().remove(&fkey);
            state.failed_count = state.failed_count.saturating_sub(1);
        }
        env.storage().persistent().set(&qkey, &true);
        env.storage()
            .persistent()
            .extend_ttl(&qkey, TTL_THRESHOLD, TTL_EXTEND_TO);
        state.quarantined_count += 1;
        if state.failed_count == 0
            && state.migrated_count + state.quarantined_count == state.instances.len()
        {
            state.current_schema = target;
        }
        put_tag(&env, &tag, &state);
        push_history(
            &env,
            &tag,
            HistoryAction::Quarantined,
            state.current_wasm.clone(),
            target,
        );
        InstanceQuarantined {
            tag,
            instance,
            schema: target,
        }
        .publish(&env);
        Ok(())
    }

    /// Permanently freezes the tag. Irreversible.
    pub fn renounce_upgrade(env: Env, admin: Address, tag: String) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        if state.current_schema != state.target_schema {
            return Err(ManagerError::MigrationStarted);
        }
        state.immutable = true;
        put_tag(&env, &tag, &state);
        env.storage()
            .persistent()
            .remove(&DataKey::Pending(tag.clone()));
        push_history(
            &env,
            &tag,
            HistoryAction::Renounced,
            state.current_wasm.clone(),
            state.current_schema,
        );
        UpgradeRenounced { tag }.publish(&env);
        Ok(())
    }

    /// Restores the previous code and schema. Allowed only while no instance
    /// has migrated (`MigrationStarted` otherwise).
    pub fn rollback(env: Env, admin: Address, tag: String) -> Result<(), ManagerError> {
        require_admin(&env, &admin)?;
        let mut state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        if state.migrated_count > 0 {
            return Err(ManagerError::MigrationStarted);
        }

        env.executable_refs().set(&tag, &state.prev_wasm);
        env.executable_refs()
            .extend_ttl(&tag, TTL_THRESHOLD, TTL_EXTEND_TO);

        let abandoned_schema = state.target_schema;
        for instance in state.instances.iter() {
            let epoch = InstanceEpochKey {
                tag: tag.clone(),
                schema: abandoned_schema,
                instance,
            };
            env.storage()
                .persistent()
                .remove(&DataKey::Failed(epoch.clone()));
            env.storage()
                .persistent()
                .remove(&DataKey::Migrated(epoch.clone()));
            env.storage()
                .persistent()
                .remove(&DataKey::Quarantined(epoch));
        }

        state.current_wasm = state.prev_wasm.clone();
        state.current_schema = state.prev_schema;
        state.target_schema = state.prev_schema;
        state.cursor = 0;
        state.failed_count = 0;
        state.quarantined_count = 0;
        put_tag(&env, &tag, &state);
        env.storage()
            .persistent()
            .remove(&DataKey::Pending(tag.clone()));

        push_history(
            &env,
            &tag,
            HistoryAction::RolledBack,
            state.prev_wasm.clone(),
            state.prev_schema,
        );
        RolledBack {
            tag,
            wasm_hash: state.prev_wasm,
            schema: state.prev_schema,
        }
        .publish(&env);
        Ok(())
    }

    /// Deploys a vault instance bound to this manager's executable reference
    /// and appends it to the tag's registry. Permissionless.
    pub fn deploy_instance(
        env: Env,
        tag: String,
        salt: BytesN<32>,
        token: Address,
        owner: Address,
    ) -> Result<Address, ManagerError> {
        let key = DataKey::Tag(tag.clone());
        let mut state = get_tag(&env, &key)?;
        if state.immutable {
            return Err(ManagerError::Immutable);
        }
        if state.current_schema != state.target_schema {
            return Err(ManagerError::MigrationStarted);
        }
        let manager = env.current_contract_address();
        let address = env
            .deployer()
            .with_current_contract(salt)
            .deploy_contract(
                ContractExecutable::ExternalRef(ContractExecutableRef {
                    owner: manager.clone(),
                    tag: tag.clone(),
                }),
                (manager, tag.clone(), token, owner),
            );
        state.instances.push_back(address.clone());
        put_tag(&env, &tag, &state);
        InstanceDeployed {
            tag,
            instance: address.clone(),
        }
        .publish(&env);
        Ok(address)
    }

    pub fn tag_state(env: Env, tag: String) -> Result<TagState, ManagerError> {
        let key = DataKey::Tag(tag);
        get_tag(&env, &key)
    }

    pub fn pending(env: Env, tag: String) -> Result<Option<Proposal>, ManagerError> {
        let _ = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        Ok(env
            .storage()
            .persistent()
            .get(&DataKey::Pending(tag)))
    }

    pub fn progress(env: Env, tag: String) -> Result<Progress, ManagerError> {
        let key = DataKey::Tag(tag);
        let state = get_tag(&env, &key)?;
        Ok(Progress {
            total: state.instances.len(),
            migrated: state.migrated_count,
            failed: state.failed_count,
            quarantined: state.quarantined_count,
            cursor: state.cursor,
            current_schema: state.current_schema,
            target_schema: state.target_schema,
            immutable: state.immutable,
        })
    }

    pub fn history(env: Env, tag: String) -> Result<Vec<UpgradeRecord>, ManagerError> {
        let key = DataKey::Tag(tag.clone());
        let _ = get_tag(&env, &key)?;
        Ok(get_history(&env, &tag))
    }

    pub fn instances(env: Env, tag: String) -> Result<Vec<Address>, ManagerError> {
        let key = DataKey::Tag(tag);
        Ok(get_tag(&env, &key)?.instances)
    }

    pub fn failed_code(env: Env, tag: String, instance: Address) -> Option<u32> {
        let state: TagState = env
            .storage()
            .persistent()
            .get(&DataKey::Tag(tag.clone()))?;
        env.storage()
            .persistent()
            .get(&DataKey::Failed(InstanceEpochKey {
                tag,
                schema: state.target_schema,
                instance,
            }))
    }

    pub fn is_quarantined(env: Env, tag: String, instance: Address) -> Result<bool, ManagerError> {
        let state = get_tag(&env, &DataKey::Tag(tag.clone()))?;
        let key = DataKey::Quarantined(InstanceEpochKey {
            tag,
            schema: state.target_schema,
            instance,
        });
        Ok(env.storage().persistent().has(&key))
    }

}

fn invoke_code(err: InvokeError) -> u32 {
    match err {
        InvokeError::Contract(code) => code,
        InvokeError::Abort => ABORT_CODE,
    }
}

fn record_failure(env: &Env, state: &mut TagState, epoch: &InstanceEpochKey, code: u32) {
    let key = DataKey::Failed(epoch.clone());
    env.storage().persistent().set(&key, &code);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    state.failed_count += 1;
    InstanceFailed {
        tag: epoch.tag.clone(),
        instance: epoch.instance.clone(),
        schema: epoch.schema,
        code,
    }
    .publish(env);
}

fn mark_migrated(env: &Env, state: &mut TagState, epoch: &InstanceEpochKey) {
    let key = DataKey::Migrated(epoch.clone());
    env.storage().persistent().set(&key, &true);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    state.migrated_count += 1;
}

fn require_admin(env: &Env, caller: &Address) -> Result<(), ManagerError> {
    let admin: Address = env
        .storage()
        .instance()
        .get(&DataKey::Admin)
        .expect("admin set in constructor");
    if &admin != caller {
        return Err(ManagerError::NotAdmin);
    }
    caller.require_auth();
    Ok(())
}

fn get_tag(env: &Env, key: &DataKey) -> Result<TagState, ManagerError> {
    env.storage()
        .persistent()
        .get(key)
        .ok_or(ManagerError::TagNotFound)
}

fn put_tag(env: &Env, tag: &String, state: &TagState) {
    let key = DataKey::Tag(tag.clone());
    env.storage().persistent().set(&key, state);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn get_history(env: &Env, tag: &String) -> Vec<UpgradeRecord> {
    env.storage()
        .persistent()
        .get(&DataKey::History(tag.clone()))
        .unwrap_or_else(|| Vec::new(env))
}

fn push_history(
    env: &Env,
    tag: &String,
    action: HistoryAction,
    wasm_hash: BytesN<32>,
    schema: u32,
) {
    let key = DataKey::History(tag.clone());
    let mut history = get_history(env, tag);
    history.push_back(UpgradeRecord {
        action,
        wasm_hash,
        schema,
        ledger: env.ledger().sequence(),
        timestamp: env.ledger().timestamp(),
    });
    env.storage().persistent().set(&key, &history);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

#[cfg(test)]
mod test {
    extern crate std;
    use super::*;
    use lurh_vault_common::VaultError;
    use lurh_vault_v1::LurhVaultV1Client;
    use lurh_vault_v2::LurhVaultV2Client;
    use soroban_sdk::{
        testutils::{Address as _, Ledger},
        token::StellarAssetClient,
        InvokeError, Symbol,
    };

    const VAULT_V1_WASM: &[u8] = include_bytes!("../testdata/lurh_vault_v1.wasm");
    const VAULT_V2_WASM: &[u8] = include_bytes!("../testdata/lurh_vault_v2.wasm");

    fn setup(env: &Env) -> (LurhManagerClient<'_>, Address) {
        let admin = Address::generate(env);
        let id = env.register(LurhManager, (&admin, &60u64));
        (LurhManagerClient::new(env, &id), admin)
    }

    #[test]
    fn external_ref_flips_all_instances_in_one_write() {
        let env = Env::default();
        env.mock_all_auths();
        let (manager, admin) = setup(&env);
        env.ledger().set_timestamp(1_000);
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        let h2 = env.deployer().upload_contract_wasm(VAULT_V2_WASM);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_FULL);

        let token = Address::generate(&env);
        let owner = Address::generate(&env);
        let a = manager.deploy_instance(
            &tag,
            &BytesN::from_array(&env, &[1u8; 32]),
            &token,
            &owner,
        );
        let b = manager.deploy_instance(
            &tag,
            &BytesN::from_array(&env, &[2u8; 32]),
            &token,
            &owner,
        );
        assert_ne!(a, b);
        assert_eq!(manager.instances(&tag).len(), 2);

        let version = Symbol::new(&env, "version");
        let schema = Symbol::new(&env, "schema_version");
        let args = Vec::new(&env);

        assert_eq!(env.invoke_contract::<u32>(&a, &version, args.clone()), 1);
        assert_eq!(env.invoke_contract::<u32>(&b, &version, args.clone()), 1);
        assert_eq!(env.invoke_contract::<u32>(&a, &schema, args.clone()), 1);

        let preflight = BytesN::from_array(&env, &[9u8; 32]);
        manager.propose(&admin, &tag, &h2, &2u32, &POLICY_FULL, &preflight);
        env.ledger().set_timestamp(1_060);
        manager.execute(&tag);

        assert_eq!(env.invoke_contract::<u32>(&a, &version, args.clone()), 2);
        assert_eq!(env.invoke_contract::<u32>(&b, &version, args.clone()), 2);
        // Code flipped, per-instance state is still schema 1 until migrated.
        assert_eq!(env.invoke_contract::<u32>(&a, &schema, args), 1);
    }

    #[test]
    fn try_invoke_captures_contract_failure_without_aborting() {
        let env = Env::default();
        env.mock_all_auths();
        let (manager, admin) = setup(&env);
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_FULL);
        let vault = manager.deploy_instance(
            &tag,
            &BytesN::from_array(&env, &[1u8; 32]),
            &Address::generate(&env),
            &Address::generate(&env),
        );

        let ok = env.try_invoke_contract::<u32, InvokeError>(
            &vault,
            &Symbol::new(&env, "schema_version"),
            Vec::new(&env),
        );
        assert_eq!(ok, Ok(Ok(1)));

        let missing = env.try_invoke_contract::<u32, InvokeError>(
            &vault,
            &Symbol::new(&env, "does_not_exist"),
            Vec::new(&env),
        );
        assert!(matches!(missing, Err(Ok(_))), "unexpected: {missing:?}");
    }

    #[test]
    fn publish_writes_ref_and_state_once() {
        let env = Env::default();
        let (manager, admin) = setup(&env);
        env.mock_all_auths();
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);

        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_ADDITIVE);

        let state = manager.tag_state(&tag);
        assert_eq!(state.current_wasm, h1);
        assert_eq!(state.current_schema, 1);
        assert_eq!(state.target_schema, 1);
        assert_eq!(state.policy, POLICY_ADDITIVE);
        assert!(!state.immutable);
        assert_eq!(manager.progress(&tag).total, 0);

        let history = manager.history(&tag);
        assert_eq!(history.len(), 1);
        assert_eq!(history.get(0).unwrap().action, HistoryAction::Published);

        let err = manager
            .try_publish(&admin, &tag, &h1, &2u32, &POLICY_ADDITIVE)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::TagExists);
    }

    #[test]
    fn publish_rejects_non_admin_and_bad_schema() {
        let env = Env::default();
        let (manager, admin) = setup(&env);
        let attacker = Address::generate(&env);
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);

        let err = manager
            .try_publish(&attacker, &tag, &h1, &1u32, &POLICY_FULL)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::NotAdmin);

        env.mock_all_auths();
        let err = manager
            .try_publish(&admin, &tag, &h1, &0u32, &POLICY_FULL)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::BadSchema);
    }

    #[test]
    fn propose_execute_and_rollback_respect_timelock_and_ref() {
        let env = Env::default();
        let (manager, admin) = setup(&env);
        env.mock_all_auths();
        env.ledger().set_timestamp(1_000);
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        let h2 = env.deployer().upload_contract_wasm(VAULT_V2_WASM);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_FULL);

        let salt = BytesN::from_array(&env, &[7u8; 32]);
        let vault = manager.deploy_instance(
            &tag,
            &salt,
            &Address::generate(&env),
            &Address::generate(&env),
        );
        let version = Symbol::new(&env, "version");
        let args = Vec::new(&env);
        assert_eq!(env.invoke_contract::<u32>(&vault, &version, args.clone()), 1);

        let preflight = BytesN::from_array(&env, &[9u8; 32]);
        manager.propose(&admin, &tag, &h2, &2u32, &POLICY_FULL, &preflight);
        assert!(manager.pending(&tag).is_some());

        let err = manager.try_execute(&tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::TooEarly);

        env.ledger().set_timestamp(1_060);
        manager.execute(&tag);
        assert!(manager.pending(&tag).is_none());
        let state = manager.tag_state(&tag);
        assert_eq!(state.current_wasm, h2);
        assert_eq!(state.prev_wasm, h1);
        // One registered instance → state migration is still pending.
        assert_eq!(state.current_schema, 1);
        assert_eq!(state.target_schema, 2);
        assert_eq!(state.prev_schema, 1);
        assert_eq!(manager.progress(&tag).total, 1);
        assert_eq!(manager.progress(&tag).migrated, 0);
        assert_eq!(env.invoke_contract::<u32>(&vault, &version, args.clone()), 2);

        // Migration is in progress, so another upgrade cannot be queued.
        let h3 = h1.clone();
        let err = manager
            .try_propose(&admin, &tag, &h3, &2u32, &POLICY_FULL, &preflight)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::BadSchema);

        manager.rollback(&admin, &tag);
        let state = manager.tag_state(&tag);
        assert_eq!(state.current_wasm, h1);
        assert_eq!(state.current_schema, 1);
        assert_eq!(state.target_schema, 1);
        assert_eq!(env.invoke_contract::<u32>(&vault, &version, args), 1);
    }

    #[test]
    fn propose_and_cancel_validation() {
        let env = Env::default();
        let (manager, admin) = setup(&env);
        env.mock_all_auths();
        let attacker = Address::generate(&env);
        let tag = String::from_str(&env, "vault");
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        let h2 = env.deployer().upload_contract_wasm(VAULT_V2_WASM);
        let preflight = BytesN::from_array(&env, &[9u8; 32]);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_ADDITIVE);

        let err = manager
            .try_propose(&attacker, &tag, &h2, &2u32, &POLICY_FULL, &preflight)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::NotAdmin);

        let err = manager
            .try_propose(&admin, &tag, &h2, &3u32, &POLICY_FULL, &preflight)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::BadSchema);

        let err = manager.try_cancel(&admin, &tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::NoPending);

        manager.propose(&admin, &tag, &h2, &2u32, &POLICY_FULL, &preflight);
        let err = manager
            .try_propose(&admin, &tag, &h2, &2u32, &POLICY_FULL, &preflight)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::PendingExists);

        manager.cancel(&admin, &tag);
        assert!(manager.pending(&tag).is_none());
        let actions: std::vec::Vec<_> = manager
            .history(&tag)
            .iter()
            .map(|r| r.action)
            .collect();
        assert_eq!(
            actions,
            std::vec![
                HistoryAction::Published,
                HistoryAction::Proposed,
                HistoryAction::Cancelled
            ]
        );
    }

    #[test]
    fn deploy_instance_registers_fleet_metadata() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let manager_id = env.register(LurhManager, (&admin, &60u64));
        let manager = LurhManagerClient::new(&env, &manager_id);
        let tag = String::from_str(&env, "vault");
        let missing = String::from_str(&env, "missing");
        let token = Address::generate(&env);
        let owner = Address::generate(&env);
        let salt = BytesN::from_array(&env, &[5u8; 32]);

        let err = manager
            .try_deploy_instance(&missing, &salt, &token, &owner)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::TagNotFound);

        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_FULL);
        let vault = manager.deploy_instance(&tag, &salt, &token, &owner);

        let instances = manager.instances(&tag);
        assert_eq!(instances.len(), 1);
        assert_eq!(instances.get(0).unwrap(), vault);
        assert_eq!(manager.progress(&tag).total, 1);

        let args = Vec::new(&env);
        let manager_view = Symbol::new(&env, "manager");
        let tag_view = Symbol::new(&env, "tag");
        let token_view = Symbol::new(&env, "token");
        let owner_view = Symbol::new(&env, "owner");
        assert_eq!(
            env.invoke_contract::<Address>(&vault, &manager_view, args.clone()),
            manager_id
        );
        assert_eq!(
            env.invoke_contract::<String>(&vault, &tag_view, args.clone()),
            tag
        );
        assert_eq!(
            env.invoke_contract::<Address>(&vault, &token_view, args.clone()),
            token
        );
        assert_eq!(
            env.invoke_contract::<Address>(&vault, &owner_view, args),
            owner
        );
    }

    #[test]
    fn unknown_tag_returns_tag_not_found() {
        let env = Env::default();
        let (manager, _) = setup(&env);
        let tag = String::from_str(&env, "missing");
        let err = manager.try_tag_state(&tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::TagNotFound);
        let err = manager.try_progress(&tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::TagNotFound);
        let err = manager.try_execute(&tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::TagNotFound);
        let err = manager
            .try_deploy_instance(
                &tag,
                &BytesN::from_array(&env, &[1u8; 32]),
                &Address::generate(&env),
                &Address::generate(&env),
            )
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::TagNotFound);
        let err = manager.try_propose(
            &Address::generate(&env),
            &tag,
            &BytesN::from_array(&env, &[1u8; 32]),
            &2u32,
            &POLICY_FULL,
            &BytesN::from_array(&env, &[2u8; 32]),
        )
        .unwrap_err()
        .unwrap();
        assert_eq!(err, ManagerError::NotAdmin);
    }

    struct Fleet {
        manager: LurhManagerClient<'static>,
        admin: Address,
        token: Address,
        h1: BytesN<32>,
        h2: BytesN<32>,
        tag: String,
    }

    fn setup_fleet(env: &Env) -> Fleet {
        let admin = Address::generate(env);
        let manager_id = env.register(LurhManager, (&admin, &60u64));
        let manager = LurhManagerClient::new(env, &manager_id);
        let token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();
        let h1 = env.deployer().upload_contract_wasm(VAULT_V1_WASM);
        let h2 = env.deployer().upload_contract_wasm(VAULT_V2_WASM);
        let tag = String::from_str(env, "vault");
        env.ledger().set_timestamp(1_000);
        manager.publish(&admin, &tag, &h1, &1u32, &POLICY_FULL);
        Fleet {
            manager,
            admin,
            token,
            h1,
            h2,
            tag,
        }
    }

    fn deploy_fleet(env: &Env, f: &Fleet, count: u8) -> std::vec::Vec<Address> {
        let owner = Address::generate(env);
        let mut out = std::vec::Vec::new();
        for i in 1..=count {
            let mut salt = [0u8; 32];
            salt[31] = i;
            let vault = f.manager.deploy_instance(
                &f.tag,
                &BytesN::from_array(env, &salt),
                &f.token,
                &owner,
            );
            out.push(vault);
        }
        out
    }

    fn propose_and_flip(env: &Env, f: &Fleet) {
        let preflight = BytesN::from_array(env, &[9u8; 32]);
        f.manager
            .propose(&f.admin, &f.tag, &f.h2, &2u32, &POLICY_FULL, &preflight);
        env.ledger().set_timestamp(1_060);
        f.manager.execute(&f.tag);
    }

    #[test]
    fn migrate_batch_covers_fleet_and_preserves_balances() {
        let env = Env::default();
        env.mock_all_auths();
        let f = setup_fleet(&env);
        let vaults = deploy_fleet(&env, &f, 3);
        let a = vaults[0].clone();
        let b = vaults[1].clone();
        let c = vaults[2].clone();
        let u1 = Address::generate(&env);
        let u2 = Address::generate(&env);
        let sac = StellarAssetClient::new(&env, &f.token);
        sac.mint(&u1, &1_000);
        sac.mint(&u2, &1_000);

        LurhVaultV1Client::new(&env, &a).deposit(&u1, &100);
        LurhVaultV1Client::new(&env, &a).deposit(&u2, &50);
        LurhVaultV1Client::new(&env, &b).deposit(&u1, &70);
        LurhVaultV1Client::new(&env, &c).deposit(&u2, &30);

        propose_and_flip(&env, &f);

        // New code active, state still old schema: business call is gated.
        let mut args: Vec<Val> = Vec::new(&env);
        args.push_back(u1.clone().into_val(&env));
        args.push_back(10i128.into_val(&env));
        let gated = env.try_invoke_contract::<i128, InvokeError>(
            &a,
            &Symbol::new(&env, "deposit"),
            args,
        );
        assert_eq!(gated, Err(Ok(InvokeError::Contract(5))));

        let err = f.manager.try_migrate_batch(&f.tag, &0u32).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::InvalidLimit);
        let err = f
            .manager
            .try_migrate_batch(&f.tag, &(MAX_BATCH + 1))
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::InvalidLimit);

        let batch1 = f.manager.migrate_batch(&f.tag, &2u32);
        assert_eq!(batch1.processed, 2);
        assert_eq!(batch1.migrated, 2);
        assert_eq!(batch1.failed, 0);
        assert_eq!(batch1.total, 3);
        assert_eq!(batch1.cursor, 2);
        assert_eq!(
            LurhVaultV2Client::new(&env, &a).schema_version(),
            2
        );
        assert_eq!(
            LurhVaultV2Client::new(&env, &b).schema_version(),
            2
        );
        assert_eq!(
            LurhVaultV2Client::new(&env, &c).schema_version(),
            1
        );
        let mid = f.manager.tag_state(&f.tag);
        assert_eq!(mid.current_schema, 1);
        assert_eq!(mid.target_schema, 2);

        let batch2 = f.manager.migrate_batch(&f.tag, &2u32);
        assert_eq!(batch2.processed, 1);
        assert_eq!(batch2.migrated, 3);
        assert_eq!(batch2.failed, 0);
        let done = f.manager.tag_state(&f.tag);
        assert_eq!(done.current_schema, 2);
        assert_eq!(done.target_schema, 2);

        // No-op once the fleet is fully migrated.
        let idle = f.manager.migrate_batch(&f.tag, &5u32);
        assert_eq!(idle.processed, 0);

        let va = LurhVaultV2Client::new(&env, &a);
        assert_eq!(va.balance(&u1), 100);
        assert_eq!(va.balance(&u2), 50);
        assert_eq!(va.total_deposited(), 150);
        let vc = LurhVaultV2Client::new(&env, &c);
        assert_eq!(vc.balance(&u2), 30);
        assert_eq!(vc.total_deposited(), 30);

        // v2 works after migration.
        assert_eq!(va.deposit(&u1, &5), 105);
        assert_eq!(va.total_deposited(), 155);
    }

    #[test]
    fn failed_migration_is_isolated_and_blocks_promotion_and_rollback() {
        let env = Env::default();
        env.mock_all_auths();
        let f = setup_fleet(&env);
        let vaults = deploy_fleet(&env, &f, 3);
        let a = vaults[0].clone();
        let b = vaults[1].clone();
        let c = vaults[2].clone();
        let u1 = Address::generate(&env);
        let sac = StellarAssetClient::new(&env, &f.token);
        sac.mint(&u1, &1_000);
        for v in [&a, &b, &c] {
            LurhVaultV1Client::new(&env, v).deposit(&u1, &100);
        }
        // Donate one token directly to c: breaks balance/token conservation.
        sac.mint(&c, &1);

        propose_and_flip(&env, &f);

        let report = f.manager.migrate_batch(&f.tag, &5u32);
        assert_eq!(report.processed, 3);
        assert_eq!(report.migrated, 2);
        assert_eq!(report.failed, 1);
        assert_eq!(
            LurhVaultV2Client::new(&env, &a).schema_version(),
            2
        );
        assert_eq!(
            LurhVaultV2Client::new(&env, &b).schema_version(),
            2
        );
        assert_eq!(
            LurhVaultV2Client::new(&env, &c).schema_version(),
            1
        );
        assert_eq!(f.manager.failed_code(&f.tag, &c), Some(13));

        let state = f.manager.tag_state(&f.tag);
        assert_eq!(state.current_schema, 1);
        assert_eq!(state.target_schema, 2);

        let err = f.manager.try_rollback(&f.admin, &f.tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::MigrationStarted);

        // Retry clears the marker and re-attempts the same instance.
        f.manager.retry_migrate(&f.tag, &c);
        assert_eq!(f.manager.failed_code(&f.tag, &c), None);
        let retry = f.manager.migrate_batch(&f.tag, &5u32);
        assert_eq!(retry.processed, 1);
        assert_eq!(retry.migrated, 2);
        assert_eq!(retry.failed, 1);
        assert_eq!(f.manager.failed_code(&f.tag, &c), Some(13));
        let err = f
            .manager
            .try_retry_migrate(&f.tag, &a)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::NoSuchInstance);
    }

    #[test]
    fn rollback_after_migration_fails_and_renounce_freezes_tag() {
        let env = Env::default();
        env.mock_all_auths();
        let f = setup_fleet(&env);
        let vaults = deploy_fleet(&env, &f, 1);
        let u1 = Address::generate(&env);
        let sac = StellarAssetClient::new(&env, &f.token);
        sac.mint(&u1, &100);
        LurhVaultV1Client::new(&env, &vaults[0]).deposit(&u1, &100);
        propose_and_flip(&env, &f);
        let report = f.manager.migrate_batch(&f.tag, &1u32);
        assert_eq!(report.migrated, 1);

        let err = f.manager.try_rollback(&f.admin, &f.tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::MigrationStarted);

        let attacker = Address::generate(&env);
        let preflight = BytesN::from_array(&env, &[9u8; 32]);
        let err = f
            .manager
            .try_renounce_upgrade(&attacker, &f.tag)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::NotAdmin);

        f.manager.renounce_upgrade(&f.admin, &f.tag);
        assert!(f.manager.tag_state(&f.tag).immutable);
        let err = f
            .manager
            .try_propose(&f.admin, &f.tag, &f.h1, &3u32, &POLICY_FULL, &preflight)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::Immutable);
        let err = f.manager.try_execute(&f.tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::Immutable);
        let err = f.manager.try_rollback(&f.admin, &f.tag).unwrap_err().unwrap();
        assert_eq!(err, ManagerError::Immutable);
        let err = f
            .manager
            .try_migrate_batch(&f.tag, &1u32)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::Immutable);
    }

    #[test]
    fn quarantine_excludes_broken_instance_promotes_fleet_and_keeps_exit_open() {
        let env = Env::default();
        env.mock_all_auths();
        let f = setup_fleet(&env);
        let vaults = deploy_fleet(&env, &f, 3);
        let a = vaults[0].clone();
        let b = vaults[1].clone();
        let c = vaults[2].clone();
        let u1 = Address::generate(&env);
        let recipient = Address::generate(&env);
        let sac = StellarAssetClient::new(&env, &f.token);
        sac.mint(&u1, &1_000);
        for v in [&a, &b, &c] {
            LurhVaultV1Client::new(&env, v).deposit(&u1, &100);
        }
        sac.mint(&c, &1);

        propose_and_flip(&env, &f);
        let report = f.manager.migrate_batch(&f.tag, &5u32);
        assert_eq!(report.migrated, 2);
        assert_eq!(report.failed, 1);
        assert_eq!(report.quarantined, 0);
        assert_eq!(f.manager.failed_code(&f.tag, &c), Some(13));

        // Guards while migration is pending.
        let attacker = Address::generate(&env);
        let err = f
            .manager
            .try_renounce_upgrade(&f.admin, &f.tag)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::MigrationStarted);
        let err = f
            .manager
            .try_deploy_instance(
                &f.tag,
                &BytesN::from_array(&env, &[9u8; 32]),
                &f.token,
                &attacker,
            )
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::MigrationStarted);
        let err = f
            .manager
            .try_quarantine_instance(&attacker, &f.tag, &c)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::NotAdmin);
        let err = f
            .manager
            .try_quarantine_instance(&f.admin, &f.tag, &a)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::AlreadyMigrated);

        // Unmigrated v2 code still lets users withdraw their balance.
        let vc = LurhVaultV2Client::new(&env, &c);
        assert_eq!(vc.schema_version(), 1);
        assert_eq!(vc.withdraw(&u1, &recipient, &40), 60);
        assert_eq!(vc.balance(&u1), 60);
        let err = vc.try_deposit(&u1, &10).unwrap_err().unwrap();
        assert_eq!(err, VaultError::NotMigrated);

        // Quarantine clears the failure and promotes the fleet.
        f.manager.quarantine_instance(&f.admin, &f.tag, &c);
        f.manager.quarantine_instance(&f.admin, &f.tag, &c);
        assert!(f.manager.is_quarantined(&f.tag, &c));
        assert_eq!(f.manager.failed_code(&f.tag, &c), None);
        let state = f.manager.tag_state(&f.tag);
        assert_eq!(state.current_schema, 2);
        assert_eq!(state.target_schema, 2);
        assert_eq!(state.migrated_count, 2);
        assert_eq!(state.failed_count, 0);
        assert_eq!(state.quarantined_count, 1);
        let progress = f.manager.progress(&f.tag);
        assert_eq!(progress.quarantined, 1);
        assert_eq!(progress.total, 3);

        // Registry stays frozen during migration; after promotion renounce
        // works and locks everything.
        f.manager.renounce_upgrade(&f.admin, &f.tag);
        assert!(f.manager.tag_state(&f.tag).immutable);
        let err = f
            .manager
            .try_deploy_instance(
                &f.tag,
                &BytesN::from_array(&env, &[10u8; 32]),
                &f.token,
                &attacker,
            )
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::Immutable);
        let err = f
            .manager
            .try_migrate_batch(&f.tag, &1u32)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, ManagerError::Immutable);
    }

    #[test]
    fn rollback_before_any_migration_clears_epoch_markers() {
        let env = Env::default();
        env.mock_all_auths();
        let f = setup_fleet(&env);
        let vaults = deploy_fleet(&env, &f, 1);
        let c = vaults[0].clone();
        let u1 = Address::generate(&env);
        let sac = StellarAssetClient::new(&env, &f.token);
        sac.mint(&u1, &100);
        LurhVaultV1Client::new(&env, &c).deposit(&u1, &100);
        sac.mint(&c, &1);

        propose_and_flip(&env, &f);
        let report = f.manager.migrate_batch(&f.tag, &5u32);
        assert_eq!(report.migrated, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(f.manager.failed_code(&f.tag, &c), Some(13));

        f.manager.rollback(&f.admin, &f.tag);
        let state = f.manager.tag_state(&f.tag);
        assert_eq!(state.current_schema, 1);
        assert_eq!(state.target_schema, 1);
        assert_eq!(state.failed_count, 0);
        assert_eq!(state.quarantined_count, 0);
        assert_eq!(f.manager.failed_code(&f.tag, &c), None);

        // Can queue schema 2 again without manual retry_migrate cleanup.
        let preflight = BytesN::from_array(&env, &[9u8; 32]);
        f.manager
            .propose(&f.admin, &f.tag, &f.h2, &2u32, &POLICY_FULL, &preflight);
        assert!(f.manager.pending(&f.tag).is_some());
    }
}
