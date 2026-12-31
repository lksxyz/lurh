// Deploys a fresh Lurh fleet on Stellar testnet:
// manager + 12 healthy vaults + 1 conservation-broken vault (CAP-85 ExternalRef)
// + deposits. Writes var/keys.json (gitignored) and evidence/deploy.json.

import { Keypair } from "@stellar/stellar-sdk";
import {
  EVIDENCE_DIR,
  EXPLORER,
  NATIVE_XLM_SAC,
  VAR_DIR,
  deployContract,
  ensureDirs,
  friendbot,
  invoke,
  scAddr,
  scBytes32,
  scI128,
  scStr,
  scU32,
  scU64,
  uploadWasm,
  wasmPath,
  writeJson,
} from "./lib.mjs";
import path from "node:path";
import { randomBytes } from "node:crypto";

const VAULT_COUNT = 13; // 12 healthy + last one poisoned after deposits
const TIMELOCK_SECS = 60;
const STROOPS = 10_000_000n;

async function main() {
  ensureDirs();
  const admin = Keypair.random();
  const user2 = Keypair.random();
  console.log("admin:", admin.publicKey());
  console.log("user2:", user2.publicKey());
  await friendbot(admin.publicKey());
  await friendbot(user2.publicKey());

  writeJson(path.join(VAR_DIR, "keys.json"), {
    network: "testnet",
    rpc: "https://soroban-testnet.stellar.org",
    adminSecret: admin.secret(),
    admin: admin.publicKey(),
    user2Secret: user2.secret(),
    user2: user2.publicKey(),
  });

  const managerWasm = await uploadWasm(admin, wasmPath("lurh_manager"));
  const vaultV1Wasm = await uploadWasm(admin, wasmPath("lurh_vault_v1"));
  const vaultV2Wasm = await uploadWasm(admin, wasmPath("lurh_vault_v2"));
  console.log("wasm uploaded:", managerWasm.wasmHash, vaultV1Wasm.wasmHash, vaultV2Wasm.wasmHash);

  const manager = await deployContract(admin, managerWasm.wasmHash, [
    scAddr(admin.publicKey()),
    scU64(TIMELOCK_SECS),
  ]);
  console.log("manager:", manager.contractId, "tx", manager.txHash);

  const published = await invoke(admin, manager.contractId, "publish", [
    scAddr(admin.publicKey()),
    scStr("vault"),
    scBytes32(vaultV1Wasm.wasmHash),
    scU32(1),
    scU32(1),
  ]);
  console.log("published:", published.hash);

  const vaults = [];
  let totalDeposited = 0n;
  for (let i = 0; i < VAULT_COUNT; i++) {
    const salt = randomBytes(32);
    const deployed = await invoke(admin, manager.contractId, "deploy_instance", [
      scStr("vault"),
      scBytes32(salt.toString("hex")),
      scAddr(NATIVE_XLM_SAC),
      scAddr(admin.publicKey()),
    ]);
    const address = deployed.value;
    const adminAmount = BigInt(10 + i) * STROOPS;
    const deposit = await invoke(admin, address, "deposit", [
      scAddr(admin.publicKey()),
      scI128(adminAmount),
    ]);
    totalDeposited += adminAmount;
    let user2Amount = 0n;
    let user2DepositTx;
    if (i % 4 === 0) {
      user2Amount = 5n * STROOPS;
      const dep2 = await invoke(user2, address, "deposit", [
        scAddr(user2.publicKey()),
        scI128(user2Amount),
      ]);
      user2DepositTx = dep2.hash;
      totalDeposited += user2Amount;
    }
    vaults.push({
      index: i,
      address,
      deployTx: deployed.hash,
      salt: salt.toString("hex"),
      depositTx: deposit.hash,
      adminBalance: adminAmount.toString(),
      user2DepositTx,
      user2Balance: user2Amount.toString(),
      expectedTotal: (adminAmount + user2Amount).toString(),
      poisoned: i === VAULT_COUNT - 1,
    });
    console.log(`vault[${i}] ${address}`);
  }

  // Break conservation on the last vault only: direct SAC transfer 1 stroop.
  const poisoned = vaults[VAULT_COUNT - 1];
  const poisonTx = await invoke(admin, NATIVE_XLM_SAC, "transfer", [
    scAddr(admin.publicKey()),
    scAddr(poisoned.address),
    scI128(1),
  ]);
  poisoned.poisonTx = poisonTx.hash;
  poisoned.poisoned = true;
  console.log("poisoned vault", poisoned.index, "tx", poisonTx.hash);

  const evidence = {
    network: "testnet",
    rpc: "https://soroban-testnet.stellar.org",
    explorer: EXPLORER,
    deployedAt: new Date().toISOString(),
    admin: admin.publicKey(),
    user2: user2.publicKey(),
    xlmSac: NATIVE_XLM_SAC,
    tag: "vault",
    timelockSecs: TIMELOCK_SECS,
    manager: {
      id: manager.contractId,
      area: "manager",
      deploymentTx: manager.txHash,
      wasmHash: managerWasm.wasmHash,
      wasmUploadTx: managerWasm.txHash,
    },
    vaultV1: {
      wasmHash: vaultV1Wasm.wasmHash,
      wasmUploadTx: vaultV1Wasm.txHash,
    },
    vaultV2: {
      wasmHash: vaultV2Wasm.wasmHash,
      wasmUploadTx: vaultV2Wasm.txHash,
    },
    publishTx: published.hash,
    vaults,
    totalDepositedStr: totalDeposited.toString(),
  };
  writeJson(path.join(EVIDENCE_DIR, "deploy.json"), evidence);
  writeJson(path.join(VAR_DIR, "deploy.json"), evidence);
  console.log("wrote evidence/deploy.json");
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
