#![no_std]

use lurh_vault_common::{self as common, VaultError};
use soroban_sdk::{contract, contractimpl, Address, Env, String};

#[contract]
pub struct LurhVaultV1;

#[contractimpl]
impl LurhVaultV1 {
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
        1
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

    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<i128, VaultError> {
        common::deposit(&env, from, amount)
    }

    pub fn withdraw(
        env: Env,
        user: Address,
        to: Address,
        amount: i128,
    ) -> Result<i128, VaultError> {
        common::withdraw(&env, user, to, amount)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{
        testutils::Address as _,
        token::{Client as TokenClient, StellarAssetClient},
        Env,
    };

    fn setup(env: &Env) -> (LurhVaultV1Client<'_>, Address, Address, Address) {
        let admin = Address::generate(env);
        let manager = Address::generate(env);
        let owner = Address::generate(env);
        let sac = env.register_stellar_asset_contract_v2(admin.clone());
        let token = sac.address();
        let tag = String::from_str(env, "vault");
        let id = env.register(LurhVaultV1, (&manager, &tag, &token, &owner));
        (LurhVaultV1Client::new(env, &id), id, token, admin)
    }

    #[test]
    fn version_schema_and_metadata() {
        let env = Env::default();
        let (vault, _, token, _) = setup(&env);
        assert_eq!(vault.version(), 1);
        assert_eq!(vault.schema_version(), 1);
        assert_eq!(vault.token(), token);
        assert_eq!(vault.tag(), String::from_str(&env, "vault"));
    }

    #[test]
    fn deposit_and_withdraw_move_tokens_and_track_balances() {
        let env = Env::default();
        env.mock_all_auths();
        let (vault, vault_id, token, _) = setup(&env);
        let user = Address::generate(&env);
        let recipient = Address::generate(&env);
        StellarAssetClient::new(&env, &token).mint(&user, &1_000);

        assert_eq!(vault.deposit(&user, &250), 250);
        assert_eq!(vault.balance(&user), 250);
        assert_eq!(TokenClient::new(&env, &token).balance(&vault_id), 250);

        assert_eq!(vault.withdraw(&user, &recipient, &100), 150);
        assert_eq!(vault.balance(&user), 150);
        assert_eq!(TokenClient::new(&env, &token).balance(&recipient), 100);
        assert_eq!(TokenClient::new(&env, &token).balance(&vault_id), 150);
    }

    #[test]
    fn rejects_zero_amount_and_overdraw() {
        let env = Env::default();
        env.mock_all_auths();
        let (vault, _, token, _) = setup(&env);
        let user = Address::generate(&env);
        let recipient = Address::generate(&env);
        StellarAssetClient::new(&env, &token).mint(&user, &100);
        vault.deposit(&user, &50);

        let err = vault.try_deposit(&user, &0).unwrap_err().unwrap();
        assert_eq!(err, VaultError::InvalidAmount);

        let err = vault.try_withdraw(&user, &recipient, &0).unwrap_err().unwrap();
        assert_eq!(err, VaultError::InvalidAmount);

        let err = vault
            .try_withdraw(&user, &recipient, &51)
            .unwrap_err()
            .unwrap();
        assert_eq!(err, VaultError::InsufficientBalance);
    }
}
