import {
  Address,
  BASE_FEE,
  Keypair,
  Networks,
  Operation,
  TransactionBuilder,
  nativeToScVal,
  rpc,
  scValToNative,
  xdr,
} from "@stellar/stellar-sdk";
import { createHash, randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const RPC_URL = process.env.LURH_RPC_URL || "https://soroban-testnet.stellar.org";
export const NETWORK_PASSPHRASE = Networks.TESTNET;
export const EXPLORER = "https://stellar.expert/explorer/testnet";
export const NATIVE_XLM_SAC = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";
export const FRIENDBOT = "https://friendbot.stellar.org";

export const ROOT = path.resolve(import.meta.dir, "..");
export const VAR_DIR = path.join(ROOT, "var");
export const EVIDENCE_DIR = path.join(ROOT, "evidence");

export const server = new rpc.Server(RPC_URL, { allowHttp: false });

export function ensureDirs() {
  for (const dir of [VAR_DIR, EVIDENCE_DIR]) {
    fs.mkdirSync(dir, { recursive: true });
  }
}

export function readJson(file, fallback = undefined) {
  if (!fs.existsSync(file)) return fallback;
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

export function writeJson(file, value) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(value, jsonReplacer, 2) + "\n");
}

export function jsonReplacer(_key, value) {
  return typeof value === "bigint" ? value.toString() : value;
}

export function sha256Hex(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

export async function friendbot(address) {
  const res = await fetch(`${FRIENDBOT}/?addr=${encodeURIComponent(address)}`);
  const body = await res.text();
  if (!res.ok && !/already|op_already_exists/i.test(body)) {
    throw new Error(`friendbot failed for ${address}: ${res.status} ${body}`);
  }
}

// ---------- ScVal builders ----------

export const scAddr = (id) => Address.fromString(id).toScVal();
export const scStr = (value) => nativeToScVal(value, { type: "string" });
export const scU32 = (value) => nativeToScVal(value, { type: "u32" });
export const scU64 = (value) => nativeToScVal(BigInt(value), { type: "u64" });
export const scI128 = (value) => nativeToScVal(BigInt(value), { type: "i128" });
export const scBytes32 = (hex) => xdr.ScVal.scvBytes(Buffer.from(hex.replace(/^0x/, ""), "hex"));
export const scSymbol = (value) => xdr.ScVal.scvSymbol(value);

// ---------- Transactions ----------

async function accountFor(source) {
  const kp = source instanceof Keypair ? source : null;
  return server.getAccount(kp ? kp.publicKey() : source);
}

export function buildInvokeTx(sourceKp, contractId, fn, args = []) {
  const op = Operation.invokeContractFunction({
    contract: contractId,
    function: fn,
    args,
  });
  return buildTx(sourceKp, op);
}

async function buildTx(sourceKp, op) {
  const account = await server.getAccount(sourceKp.publicKey());
  return new TransactionBuilder(account, {
    fee: BASE_FEE,
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(op)
    .setTimeout(60)
    .build();
}

export async function pollTx(hash, attempts = 90) {
  for (let i = 0; i < attempts; i++) {
    const tx = await server.getTransaction(hash);
    if (tx.status === "SUCCESS") return tx;
    if (tx.status === "FAILED") {
      throw new Error(`tx ${hash} FAILED: ${JSON.stringify(tx, jsonReplacer).slice(0, 800)}`);
    }
    await new Promise((resolve) => setTimeout(resolve, 1_000));
  }
  throw new Error(`tx ${hash} not confirmed after ${attempts}s`);
}

export async function submitTx(sourceKp, tx) {
  const prepared = await server.prepareTransaction(tx);
  prepared.sign(sourceKp);
  const sent = await server.sendTransaction(prepared);
  if (sent.status === "ERROR" || sent.status === "DUPLICATE") {
    throw new Error(`send failed: ${JSON.stringify(sent).slice(0, 600)}`);
  }
  const final = await pollTx(sent.hash);
  return { hash: sent.hash, ledger: final.ledger, tx: final };
}

export async function invoke(sourceKp, contractId, fn, args = []) {
  const tx = await buildInvokeTx(sourceKp, contractId, fn, args);
  const result = await submitTx(sourceKp, tx);
  const raw = result.tx.returnValue;
  return {
    hash: result.hash,
    ledger: result.ledger,
    value: raw === undefined ? undefined : scValToNative(raw),
  };
}

export function parseContractErrorCode(message) {
  if (!message) return undefined;
  const named = /Error\(Contract,\s*#(\d+)\)/.exec(message);
  if (named) return Number(named[1]);
  const generic = /#(\d+)/.exec(message);
  return generic ? Number(generic[1]) : undefined;
}

export async function simulateCall(sourceKp, contractId, fn, args = []) {
  let lastError;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      const tx = await buildInvokeTx(sourceKp, contractId, fn, args);
      const sim = await server.simulateTransaction(tx);
      if (sim.error) {
        if (typeof sim.error === "string") {
          return { ok: false, error: sim.error, code: parseContractErrorCode(sim.error) };
        }
        lastError = JSON.stringify(sim.error);
        await new Promise((r) => setTimeout(r, 800 * (attempt + 1)));
        continue;
      }
      const value = sim.result ? scValToNative(sim.result.retval) : undefined;
      return { ok: true, value };
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      lastError = message;
      await new Promise((r) => setTimeout(r, 800 * (attempt + 1)));
    }
  }
  return { ok: false, error: lastError, code: parseContractErrorCode(lastError) };
}

export async function readView(sourceKp, contractId, fn, args = []) {
  const sim = await simulateCall(sourceKp, contractId, fn, args);
  if (!sim.ok) {
    throw new Error(`view ${fn} failed: ${sim.error}`);
  }
  return sim.value;
}

// ---------- Deploy helpers ----------

export async function uploadWasm(sourceKp, wasmPath) {
  const wasm = fs.readFileSync(wasmPath);
  const wasmHash = sha256Hex(wasm);
  const op = Operation.uploadContractWasm({ wasm });
  const tx = await buildTx(sourceKp, op);
  const result = await submitTx(sourceKp, tx);
  return { wasmHash, txHash: result.hash, ledger: result.ledger, size: wasm.length };
}

export async function deployContract(sourceKp, wasmHashHex, constructorArgs = [], saltHex = undefined) {
  const salt = saltHex ? Buffer.from(saltHex, "hex") : randomBytes(32);
  const op = Operation.createCustomContract({
    address: Address.fromString(sourceKp.publicKey()),
    wasmHash: Buffer.from(wasmHashHex, "hex"),
    salt,
    constructorArgs,
  });
  const tx = await buildTx(sourceKp, op);
  const result = await submitTx(sourceKp, tx);
  const contractId = scValToNative(result.tx.returnValue);
  return { contractId, txHash: result.hash, ledger: result.ledger, salt: salt.toString("hex") };
}

export function loadKeys() {
  const file = path.join(VAR_DIR, "keys.json");
  const keys = readJson(file);
  if (!keys) throw new Error(`missing ${file}; run bun scripts/deploy.mjs first`);
  return {
    admin: Keypair.fromSecret(keys.adminSecret),
    user2: Keypair.fromSecret(keys.user2Secret),
  };
}

export function wasmPath(name) {
  return path.join(ROOT, "target", "wasm32v1-none", "release", `${name}.wasm`);
}
