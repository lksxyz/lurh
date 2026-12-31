#![no_std]

use soroban_sdk::{contracterror, contracttype, token, Address, Env, String, Vec};

/// Shared by v1 and v2. Codes 4/5/9/10/11/13 match the ADR error table.
#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VaultError {
    AlreadyMigrated = 4,
    NotMigrated = 5,
    BadSchema = 9,
    NotManager = 10,
    WrongWasm = 11,
    ConservationMismatch = 13,
    InvalidAmount = 100,
    InsufficientBalance = 101,
}

/// Storage keys. Order MUST stay identical across v1 and v2 wasm builds,
/// because both implementations read the same instance storage.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    Manager,
    Tag,
    Token,
    Owner,
    Schema,
    TotalDeposited,
    Users,
    Balances(Address),
}

pub const TTL_THRESHOLD: u32 = 4_096;
pub const TTL_EXTEND_TO: u32 = 100_000;

pub fn init(
    env: &Env,
    manager: Address,
    tag: String,
    token: Address,
    owner: Address,
    schema: u32,
) {
    let storage = env.storage().instance();
    storage.set(&DataKey::Manager, &manager);
    storage.set(&DataKey::Tag, &tag);
    storage.set(&DataKey::Token, &token);
    storage.set(&DataKey::Owner, &owner);
    storage.set(&DataKey::Schema, &schema);
    storage.extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
}

pub fn manager(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&DataKey::Manager)
        .expect("manager set in constructor")
}

pub fn tag(env: &Env) -> String {
    env.storage()
        .instance()
        .get(&DataKey::Tag)
        .expect("tag set in constructor")
}

pub fn token(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&DataKey::Token)
        .expect("token set in constructor")
}

pub fn owner(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&DataKey::Owner)
        .expect("owner set in constructor")
}

pub fn schema(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&DataKey::Schema)
        .expect("schema set in constructor")
}

pub fn set_schema(env: &Env, schema: u32) {
    env.storage().instance().set(&DataKey::Schema, &schema);
}

pub fn total_deposited(env: &Env) -> i128 {
    env.storage()
        .persistent()
        .get(&DataKey::TotalDeposited)
        .unwrap_or(0)
}

pub fn set_total_deposited(env: &Env, total: i128) {
    let key = DataKey::TotalDeposited;
    env.storage().persistent().set(&key, &total);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

pub fn balance(env: &Env, user: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&DataKey::Balances(user.clone()))
        .unwrap_or(0)
}

fn set_balance(env: &Env, user: &Address, amount: i128) {
    let key = DataKey::Balances(user.clone());
    env.storage().persistent().set(&key, &amount);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

pub fn users(env: &Env) -> Vec<Address> {
    env.storage()
        .persistent()
        .get(&DataKey::Users)
        .unwrap_or_else(|| Vec::new(env))
}

fn set_users(env: &Env, users: &Vec<Address>) {
    let key = DataKey::Users;
    env.storage().persistent().set(&key, users);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

pub fn deposit(env: &Env, from: Address, amount: i128) -> Result<i128, VaultError> {
    if amount <= 0 {
        return Err(VaultError::InvalidAmount);
    }
    from.require_auth();
    let token_addr = token(env);
    token::Client::new(env, &token_addr).transfer(&from, &env.current_contract_address(), &amount);

    let key = DataKey::Balances(from.clone());
    if !env.storage().persistent().has(&key) {
        let mut list = users(env);
        list.push_back(from.clone());
        set_users(env, &list);
    }
    let new_balance = balance(env, &from)
        .checked_add(amount)
        .ok_or(VaultError::InvalidAmount)?;
    set_balance(env, &from, new_balance);
    env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
    Ok(new_balance)
}

pub fn withdraw(
    env: &Env,
    user: Address,
    to: Address,
    amount: i128,
) -> Result<i128, VaultError> {
    if amount <= 0 {
        return Err(VaultError::InvalidAmount);
    }
    user.require_auth();
    let current = balance(env, &user);
    if amount > current {
        return Err(VaultError::InsufficientBalance);
    }
    let new_balance = current - amount;
    set_balance(env, &user, new_balance);
    let token_addr = token(env);
    token::Client::new(env, &token_addr).transfer(
        &env.current_contract_address(),
        &to,
        &amount,
    );
    env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
    Ok(new_balance)
}

pub fn sum_balances(env: &Env) -> Result<i128, VaultError> {
    let mut total: i128 = 0;
    for user in users(env).iter() {
        total = total
            .checked_add(balance(env, &user))
            .ok_or(VaultError::ConservationMismatch)?;
    }
    Ok(total)
}
