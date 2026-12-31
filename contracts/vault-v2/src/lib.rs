#![no_std]

use lurh_vault_common::{self as common, VaultError};
use soroban_sdk::{contract, contractimpl, token, Address, BytesN, Env, Executable, String};

#[contract]
pub struct LurhVaultV2;

#[contractimpl]
impl LurhVaultV2 {
    pub fn __constructor(
        env: Env,
        manager: Address,
        tag: String,
        token: Address,
        owner: Address,
    ) {
        common::init(&env, manager, tag, token, owner, 1);
    }

    pub fn version(_env: Env) -> u32 {
        2
    }

    pub fn schema_version(env: Env) -> u32 {
        common::schema(&env)
    }

    pub fn manager(env: Env) -> Address {
        common::manager(&env)
    }

    pub fn tag(env: Env) -> String {
        common::tag(&env)
    }

    pub fn token(env: Env) -> Address {
        common::token(&env)
    }

    pub fn owner(env: Env) -> Address {
        common::owner(&env)
    }

    pub fn balance(env: Env, user: Address) -> i128 {
        common::balance(&env, &user)
    }

    pub fn total_deposited(env: Env) -> i128 {
        common::total_deposited(&env)
    }

    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<i128, VaultError> {
        ensure_migrated(&env)?;
        let balance = common::deposit(&env, from, amount)?;
        let total = common::total_deposited(&env)
            .checked_add(amount)
            .ok_or(VaultError::InvalidAmount)?;
        common::set_total_deposited(&env, total);
        Ok(balance)
    }

    /// Withdrawals stay open while the instance is unmigrated so users can
    /// always exit; only `deposit` is gated until `migrate` runs.
    pub fn withdraw(
        env: Env,
        user: Address,
        to: Address,
        amount: i128,
    ) -> Result<i128, VaultError> {
        let migrated = common::schema(&env) >= 2;
        let balance = common::withdraw(&env, user, to, amount)?;
        if migrated {
            let total = common::total_deposited(&env) - amount;
            common::set_total_deposited(&env, total);
        }
        Ok(balance)
    }

    pub fn withdraw_all(env: Env, user: Address, to: Address) -> Result<i128, VaultError> {
        let amount = common::balance(&env, &user);
        if amount == 0 {
            user.require_auth();
            return Ok(0);
        }
        let migrated = common::schema(&env) >= 2;
        common::withdraw(&env, user, to, amount)?;
        if migrated {
            let total = common::total_deposited(&env) - amount;
            common::set_total_deposited(&env, total);
        }
        Ok(0)
    }

    /// Moves an instance from schema 1 to schema 2. Idempotent: a second
    /// call after success returns Ok without touching state.
    ///
    /// Callable by the manager contract (batch path) or by the instance
    /// owner as an escape hatch. Both paths require real authorization.
    pub fn migrate(
        env: Env,
        caller: Address,
        from_schema: u32,
        expected_wasm: BytesN<32>,
    ) -> Result<(), VaultError> {
        let manager = common::manager(&env);
        let owner = common::owner(&env);
        if caller == manager {
            manager.require_auth();
        } else if caller == owner {
            caller.require_auth();
        } else {
            return Err(VaultError::NotManager);
        }

        let current = common::schema(&env);
        if current == 2 {
            return Ok(());
        }
        if current != 1 || from_schema != 1 {
            return Err(VaultError::BadSchema);
        }

        let resolved = env
            .current_contract_address()
            .executable()
            .ok_or(VaultError::WrongWasm)?;
        match resolved {
            Executable::Wasm(hash) if hash == expected_wasm => {}
            _ => return Err(VaultError::WrongWasm),
        }

        let total = common::sum_balances(&env)?;
        let token_addr = common::token(&env);
        let on_hand = token::Client::new(&env, &token_addr)
            .balance(&env.current_contract_address());
        if on_hand != total {
            return Err(VaultError::ConservationMismatch);
        }

        common::set_total_deposited(&env, total);
        common::set_schema(&env, 2);
        env.storage()
            .instance()
            .extend_ttl(common::TTL_THRESHOLD, common::TTL_EXTEND_TO);
        Ok(())
    }
}

fn ensure_migrated(env: &Env) -> Result<(), VaultError> {
    if common::schema(env) < 2 {
        Err(VaultError::NotMigrated)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{
        testutils::Address as _,
        token::StellarAssetClient,
        Env, String,
    };

    fn setup(env: &Env) -> (LurhVaultV2Client<'_>, Address, Address, Address) {
        let admin = Address::generate(env);
        let manager = Address::generate(env);
        let owner = Address::generate(env);
        let sac = env.register_stellar_asset_contract_v2(admin);
        let token = sac.address();
        let tag = String::from_str(env, "vault");
        let id = env.register(LurhVaultV2, (&manager, &tag, &token, &owner));
        (LurhVaultV2Client::new(env, &id), id, token, owner)
    }

    fn own_wasm_hash(id: &Address) -> BytesN<32> {
        match id.executable() {
            Some(Executable::Wasm(hash)) => hash,
            _ => panic!("test contract must resolve to wasm"),
        }
    }

    #[test]
    fn deposit_is_blocked_until_migrated_but_withdraw_is_not_gated() {
        let env = Env::default();
        env.mock_all_auths();
        let (vault, _, token, _) = setup(&env);
        let user = Address::generate(&env);
        let recipient = Address::generate(&env);
        StellarAssetClient::new(&env, &token).mint(&user, &100);

        let err = vault.try_deposit(&user, &10).unwrap_err().unwrap();
        assert_eq!(err, VaultError::NotMigrated);
        // Withdraw reaches the balance check, not the schema gate.
        let err = vault
            .try_withdraw(&user, &recipient, &1)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, VaultError::InsufficientBalance);
        assert_eq!(vault.withdraw_all(&user, &recipient), 0);
    }

    #[test]
    fn migrate_checks_auth_schema_wasm_then_unlocks_v2() {
        let env = Env::default();
        env.mock_all_auths();
        let (vault, id, token, owner) = setup(&env);
        let attacker = Address::generate(&env);
        let wasm = own_wasm_hash(&id);

        let err = vault.try_migrate(&attacker, &1, &wasm).unwrap_err().unwrap();
        assert_eq!(err, VaultError::NotManager);

        let wrong = BytesN::from_array(&env, &[9u8; 32]);
        let err = vault.try_migrate(&owner, &1, &wrong).unwrap_err().unwrap();
        assert_eq!(err, VaultError::WrongWasm);

        let err = vault.try_migrate(&owner, &2, &wasm).unwrap_err().unwrap();
        assert_eq!(err, VaultError::BadSchema);

        vault.migrate(&owner, &1, &wasm);
        assert_eq!(vault.schema_version(), 2);
        // Idempotent.
        vault.migrate(&owner, &1, &wasm);

        let user = Address::generate(&env);
        StellarAssetClient::new(&env, &token).mint(&user, &500);
        assert_eq!(vault.deposit(&user, &200), 200);
        assert_eq!(vault.balance(&user), 200);
        assert_eq!(vault.total_deposited(), 200);
        assert_eq!(vault.withdraw_all(&user, &Address::generate(&env)), 0);
        assert_eq!(vault.balance(&user), 0);
        assert_eq!(vault.total_deposited(), 0);
    }
}
