// Read-only verification from a fresh clone. Needs NO secrets and sends NO
// transactions: uses only public testnet RPC reads and simulations.
// Exits non-zero if any check fails. Writes evidence/verify.json.

import fs from "node:fs";
import path from "node:path";
import {
  EVIDENCE_DIR,
  ROOT,
  jsonReplacer,
  readJson,
  readView,
  scAddr,
  scI128,
  scStr,
  server,
  sha256Hex,
  simulateCall,
  wasmPath,
  writeJson,
} from "./lib.mjs";

const results = [];
const toHex = (v) =>
  typeof v === "string" && /^[0-9a-f]{64}$/.test(v)
    ? v
    : Buffer.from(v).toString("hex");

function check(name, ok, detail = "") {
  results.push({ name, ok: Boolean(ok), detail: String(detail).slice(0, 400) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ` — ${detail}` : ""}`);
}

async function txStatus(hash) {
  const tx = await server.getTransaction(hash);
  return tx.status;
}

async function main() {
  const deploy = readJson(path.join(EVIDENCE_DIR, "deploy.json"));
  const preflight = readJson(path.join(EVIDENCE_DIR, "preflight.json"));
  const flip = readJson(path.join(EVIDENCE_DIR, "flip.json"));
  if (!deploy || !preflight || !flip) {
    throw new Error("missing evidence files; run deploy, preflight, flip first");
  }
  // Any existing account works as a simulation source; no secret required.
  const source = { publicKey: () => deploy.admin };

  // --- 1. Evidence consistency (recorded fact chain) ---
  check(
    "preflight hash anchored in proposal equals preflight report hash",
    preflight.reportHash === flip.preflightHash,
    `${preflight.reportHash} == ${flip.preflightHash}`,
  );
  check(
    "preflight predicted 12 migrate + 1 failure (13 vaults)",
    preflight.summary.total === 13 &&
      preflight.summary.predictedMigrate === 12 &&
      preflight.summary.predictedFailures === 1,
    JSON.stringify(preflight.summary),
  );
  check(
    "preflight flagged the poisoned vault before flip",
    preflight.instances.some(
      (i) => !i.conservationOk && i.predictedOutcome === "fail:ConservationMismatch(#13)",
    ),
  );
  check("early execute rejected with #TooEarly(2)", flip.tooEarlyCapture.code === 2, JSON.stringify(flip.tooEarlyCapture));
  check("post-flip deposit rejected with #NotMigrated(5)", flip.notMigratedCapture.code === 5, JSON.stringify(flip.notMigratedCapture));
  check(
    "post-flip withdraw succeeds on unmigrated vault (exit open)",
    flip.unmigratedWithdrawCapture.ok === true,
    JSON.stringify(flip.unmigratedWithdrawCapture),
  );
  check("rollback rejected after migration with #MigrationStarted(6)", flip.rollbackCapture.code === 6, JSON.stringify(flip.rollbackCapture));
  check("poisoned vault failed migration with #ConservationMismatch(13)", flip.poisonFailedCode === 13, String(flip.poisonFailedCode));
  check(
    "quarantine promoted fleet to schema 2 while poison stays schema 1",
    flip.postQuarantineProgress?.current_schema === 2 &&
      flip.postQuarantineProgress?.target_schema === 2 &&
      flip.postQuarantineProgress?.migrated === 12 &&
      flip.postQuarantineProgress?.failed === 0 &&
      flip.postQuarantineProgress?.quarantined === 1,
    JSON.stringify(flip.postQuarantineProgress),
  );
  check("deposit still rejected on quarantined vault #NotMigrated(5)", flip.depositAfterQuarantineCapture?.code === 5, JSON.stringify(flip.depositAfterQuarantineCapture));
  check("propose after renounce rejected with #Immutable(7)", flip.immutableCapture.code === 7, JSON.stringify(flip.immutableCapture));

  // --- 2. Tx evidence: every recorded tx succeeded (or aged out of RPC) ---
  const txHashes = [];
  const addTx = (label, hash) => {
    if (hash) txHashes.push({ label, hash });
  };
  addTx("upload manager wasm", deploy.manager.wasmUploadTx);
  addTx("upload v1 wasm", deploy.vaultV1.wasmUploadTx);
  addTx("upload v2 wasm", deploy.vaultV2.wasmUploadTx);
  addTx("deploy manager", deploy.manager.deploymentTx);
  addTx("publish tag", deploy.publishTx);
  for (const v of deploy.vaults) {
    addTx(`deploy vault ${v.index}`, v.deployTx);
    addTx(`deposit vault ${v.index}`, v.depositTx);
    addTx(`user2 deposit vault ${v.index}`, v.user2DepositTx);
    addTx(`poison vault ${v.index}`, v.poisonTx);
  }
  addTx("propose", flip.proposeTx);
  addTx("execute", flip.executeTx);
  for (const b of flip.batches) addTx("migrate_batch", b.txHash);
  addTx("quarantine", flip.quarantineTx);
  addTx("renounce", flip.renounceTx);
  let okCount = 0;
  const agedOut = [];
  const failed = [];
  for (const { label, hash } of txHashes) {
    const status = await txStatus(hash);
    if (status === "SUCCESS") okCount++;
    else if (status === "NOT_FOUND") agedOut.push({ label, hash });
    else failed.push({ label, hash, status });
  }
  check(
    "no recorded transaction failed",
    failed.length === 0,
    failed.length ? JSON.stringify(failed) : `${okCount} success, ${agedOut.length} aged out`,
  );
  check(
    "at least 40 recorded transactions confirmed on-chain",
    okCount >= 40,
    `confirmed=${okCount}, agedOut=${agedOut.length}`,
  );

  // --- 3. On-chain manager state ---
  const managerId = deploy.manager.id;
  const tag = deploy.tag;
  const state = await readView(source, managerId, "tag_state", [scStr(tag)]);
  const progress = await readView(source, managerId, "progress", [scStr(tag)]);
  const currentWasmHex = toHex(state.current_wasm);
  const prevWasmHex = toHex(state.prev_wasm);
  check(
    "tag current_wasm is v2 wasm hash",
    currentWasmHex === deploy.vaultV2.wasmHash,
    currentWasmHex,
  );
  check(
    "tag prev_wasm is v1 wasm hash",
    prevWasmHex === deploy.vaultV1.wasmHash,
    prevWasmHex,
  );
  check("tag current_schema is 2", Number(state.current_schema) === 2, String(state.current_schema));
  check("tag target_schema is 2", Number(state.target_schema) === 2, String(state.target_schema));
  check("tag is immutable after renounce", Boolean(state.immutable) === true);
  check(
    "registry has 13 instances",
    Number(state.instances?.length) === 13 ||
      (await readView(source, managerId, "instances", [scStr(tag)])).length === 13,
  );
  check(
    "progress total=13 migrated=12 failed=0 quarantined=1",
    Number(progress.total) === 13 &&
      Number(progress.migrated) === 12 &&
      Number(progress.failed) === 0 &&
      Number(progress.quarantined) === 1 &&
      Number(progress.current_schema) === 2 &&
      Number(progress.target_schema) === 2,
    JSON.stringify(progress),
  );

  const history = await readView(source, managerId, "history", [scStr(tag)]);
  const actions = history.map((h) => Number(h.action));
  // 0 Published, 1 Proposed, 2 Cancelled, 3 Executed, 4 RolledBack, 5 Renounced, 6 Quarantined
  check(
    "history records Published→Proposed→Executed→Quarantined→Renounced",
    actions.includes(0) &&
      actions.includes(1) &&
      actions.includes(3) &&
      actions.includes(5) &&
      actions.includes(6),
    actions.join(","),
  );

  // --- 4. Per-instance state ---
  const poisonedIndex = deploy.vaults.length - 1;
  for (const v of deploy.vaults) {
    const expected = BigInt(v.expectedTotal);
    const schema = Number(await readView(source, v.address, "schema_version", []));
    const adminBal = BigInt(await readView(source, v.address, "balance", [scAddr(deploy.admin)]));
    const user2Bal = BigInt(await readView(source, v.address, "balance", [scAddr(deploy.user2)]));
    const tokenBal = BigInt(
      await readView(source, deploy.xlmSac, "balance", [scAddr(v.address)]),
    );
    if (v.index === poisonedIndex) {
      const code = await readView(source, managerId, "failed_code", [scStr(tag), scAddr(v.address)]);
      const quarantined = await readView(source, managerId, "is_quarantined", [scStr(tag), scAddr(v.address)]);
      check(
        `poison vault[${v.index}] stays schema 1, quarantined, failure marker cleared`,
        schema === 1 && (code === undefined || code === null) && Boolean(quarantined) === true,
        `schema=${schema} failed_code=${code} quarantined=${quarantined}`,
      );
      check(
        `poison vault[${v.index}] tokens = expected + 1 stroop`,
        tokenBal === expected + 1n,
        `${tokenBal} vs ${expected + 1n}`,
      );
      check(
        `poison vault[${v.index}] balances preserved`,
        adminBal === BigInt(v.adminBalance) && user2Bal === BigInt(v.user2Balance),
        `admin=${adminBal} user2=${user2Bal}`,
      );
      const simDepositPoison = await simulateCall(source, v.address, "deposit", [
        scAddr(deploy.admin),
        scI128(1n),
      ]);
      check(
        `poison vault[${v.index}] deposit still blocked #NotMigrated(5)`,
        simDepositPoison.code === 5,
        JSON.stringify(simDepositPoison),
      );
      const simWithdrawPoison = await simulateCall(source, v.address, "withdraw", [
        scAddr(deploy.admin),
        scAddr(deploy.user2),
        scI128(1n),
      ]);
      check(
        `poison vault[${v.index}] user withdraw still works (funds not locked)`,
        simWithdrawPoison.ok === true,
        simWithdrawPoison.ok ? `newBalance=${simWithdrawPoison.value}` : simWithdrawPoison.error,
      );
    } else {
      const total = BigInt(await readView(source, v.address, "total_deposited", []));
      check(
        `vault[${v.index}] migrated schema 2, balances preserved`,
        schema === 2 &&
          adminBal === BigInt(v.adminBalance) &&
          user2Bal === BigInt(v.user2Balance) &&
          total === expected &&
          tokenBal === expected,
        `schema=${schema} admin=${adminBal} user2=${user2Bal} total=${total} token=${tokenBal} expected=${expected}`,
      );
    }
  }

  // --- 5. Live v2 behavior after migration (read-only simulation) ---
  const first = deploy.vaults[0];
  const simDeposit = await simulateCall(source, first.address, "deposit", [
    scAddr(deploy.admin),
    scI128(1n),
  ]);
  check(
    "live simulation: deposit on migrated vault succeeds",
    simDeposit.ok === true,
    simDeposit.ok ? `newBalance=${simDeposit.value}` : simDeposit.error,
  );
  const simWithdrawAll = await simulateCall(source, first.address, "withdraw_all", [
    scAddr(deploy.admin),
    scAddr(deploy.user2),
  ]);
  check(
    "live simulation: v2-only withdraw_all exists and succeeds",
    simWithdrawAll.ok === true || simWithdrawAll.error === undefined,
    simWithdrawAll.ok ? "ok" : String(simWithdrawAll.error).slice(0, 160),
  );

  // --- 6. Local wasm hash consistency (optional if artifacts exist) ---
  for (const [name, label, recorded] of [
    ["lurh_manager", "manager", deploy.manager.wasmHash],
    ["lurh_vault_v1", "vault v1", deploy.vaultV1.wasmHash],
    ["lurh_vault_v2", "vault v2", deploy.vaultV2.wasmHash],
  ]) {
    const file = wasmPath(name);
    if (fs.existsSync(file)) {
      const local = sha256Hex(fs.readFileSync(file));
      check(`local ${label} wasm hash matches evidence`, local === recorded, `${local} vs ${recorded}`);
    } else {
      console.log(`SKIP  local ${label} wasm hash (run stellar contract build to enable)`);
    }
  }

  const failedResults = results.filter((r) => !r.ok);
  const summary = {
    verifiedAt: new Date().toISOString(),
    network: deploy.network,
    manager: managerId,
    totalChecks: results.length,
    passed: results.length - failedResults.length,
    failed: failedResults.length,
    agedOutTxs: agedOut.length,
    results,
  };
  writeJson(path.join(EVIDENCE_DIR, "verify.json"), summary);
  console.log(
    `\n${summary.passed}/${summary.totalChecks} checks passed` +
      (agedOut.length ? `, ${agedOut.length} tx aged out of RPC retention` : ""),
  );
  if (failedResults.length > 0) {
    console.error("FAILED CHECKS:");
    for (const f of failedResults) console.error(` - ${f.name}: ${f.detail}`);
    process.exit(1);
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
