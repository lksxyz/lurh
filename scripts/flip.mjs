// Proposal → timelock → CAP-85 flip → rejection captures → batched migration →
// rollback lock → renounce. Writes evidence/flip.json.
// Permissionless steps are sent by whichever key we have (admin); the contract
// does not require admin for execute / migrate_batch / retry.

import path from "node:path";
import {
  EVIDENCE_DIR,
  jsonReplacer,
  loadKeys,
  readJson,
  readView,
  scAddr,
  scBytes32,
  scI128,
  scStr,
  scU32,
  simulateCall,
  invoke,
  writeJson,
} from "./lib.mjs";
import { buildPreflight } from "./preflight.mjs";

const BATCH_LIMIT = 4;
const TAG = "vault";
const POLICY_FULL = 1;
const TARGET_SCHEMA = 2;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitUntilEta(admin, managerId, etaSec) {
  for (let i = 0; i < 60; i++) {
    const nowSec = Date.now() / 1000;
    if (nowSec >= etaSec + 3) {
      const sim = await simulateCall(admin, managerId, "execute", [scStr(TAG)]);
      if (sim.ok) return { ready: true, etaSec, waitedSec: (nowSec - etaSec).toFixed(1) };
      if (sim.code !== 2) {
        throw new Error(`unexpected execute simulation failure: ${JSON.stringify(sim)}`);
      }
    }
    await sleep(2_000);
  }
  throw new Error("timelock never expired");
}

async function main() {
  const deploy = readJson(path.join(EVIDENCE_DIR, "deploy.json"));
  if (!deploy) throw new Error("missing evidence/deploy.json; run deploy first");
  const keys = loadKeys();
  const admin = keys.admin;
  const keysAdmin = admin.publicKey();
  const managerId = deploy.manager.id;

  // Preflight report + hash anchored in the proposal.
  const preflight = await buildPreflight(deploy, keys);
  writeJson(path.join(EVIDENCE_DIR, "preflight.json"), preflight);
  console.log(
    `preflight: ${preflight.summary.predictedMigrate}/${preflight.summary.total} migrate, ` +
      `${preflight.summary.predictedFailures} predicted failure(s)`,
  );

  // 1. Propose (before timelock wait so we can capture TooEarly).
  const propose = await invoke(admin, managerId, "propose", [
    scAddr(keysAdmin),
    scStr(TAG),
    scBytes32(deploy.vaultV2.wasmHash),
    scU32(TARGET_SCHEMA),
    scU32(POLICY_FULL),
    scBytes32(preflight.reportHash),
  ]);
  const pending = await readView(admin, managerId, "pending", [scStr(TAG)]);
  const minTimelock = Number(await readView(admin, managerId, "min_timelock", []));
  const proposedAt = Number(pending.proposed_at);
  const eta = proposedAt + minTimelock;
  console.log(`propose tx ${propose.hash}, eta ${eta}`);

  const earlyExecute = await simulateCall(admin, managerId, "execute", [scStr(TAG)]);
  const tooEarlyCapture = {
    ok: earlyExecute.ok,
    code: earlyExecute.code,
    error: earlyExecute.error?.slice(0, 300),
  };
  console.log("early execute simulation:", tooEarlyCapture);

  // 2. Wait timelock, then flip (single ref write).
  const waited = await waitUntilEta(admin, managerId, eta);
  const execute = await invoke(admin, managerId, "execute", [scStr(TAG)]);
  console.log("execute tx", execute.hash);

  // 3. Post-flip: business call rejected until migrated.
  const gatedDeposit = await simulateCall(admin, deploy.vaults[0].address, "deposit", [
    scAddr(keysAdmin),
    scI128(1n),
  ]);
  const notMigratedCapture = {
    ok: gatedDeposit.ok,
    code: gatedDeposit.code,
    error: gatedDeposit.error?.slice(0, 300),
  };
  console.log("post-flip deposit simulation:", notMigratedCapture);

  // Users can still exit an unmigrated vault (withdraw is not gated).
  const lastVault = deploy.vaults[deploy.vaults.length - 1];
  const unmigratedWithdraw = await simulateCall(admin, lastVault.address, "withdraw", [
    scAddr(keysAdmin),
    scAddr(deploy.user2),
    scI128(1_000_000n),
  ]);
  const unmigratedWithdrawCapture = {
    ok: unmigratedWithdraw.ok,
    value: unmigratedWithdraw.ok ? String(unmigratedWithdraw.value) : undefined,
    error: unmigratedWithdraw.ok ? undefined : unmigratedWithdraw.error?.slice(0, 300),
  };
  console.log("post-flip withdraw simulation:", unmigratedWithdrawCapture);

  // 4. Permissionless batches.
  const batches = [];
  let progress = await readView(admin, managerId, "progress", [scStr(TAG)]);
  for (let i = 0; i < 8; i++) {
    if (Number(progress.current_schema) >= Number(progress.target_schema)) break;
    if (
      Number(progress.migrated) + Number(progress.failed) + Number(progress.quarantined) >=
      Number(progress.total)
    ) {
      break;
    }
    const before = { migrated: Number(progress.migrated), failed: Number(progress.failed) };
    const tx = await invoke(admin, managerId, "migrate_batch", [scStr(TAG), scU32(BATCH_LIMIT)]);
    const report = tx.value;
    batches.push({
      txHash: tx.hash,
      ledger: tx.ledger,
      processed: Number(report.processed),
      migrated: Number(report.migrated),
      failed: Number(report.failed),
      quarantined: Number(report.quarantined),
      total: Number(report.total),
      cursor: Number(report.cursor),
    });
    progress = await readView(admin, managerId, "progress", [scStr(TAG)]);
    console.log(
      `batch ${batches.length}: tx ${tx.hash} processed=${Number(report.processed)} ` +
        `migrated=${Number(report.migrated)} failed=${Number(report.failed)}`,
    );
    const after = { migrated: Number(progress.migrated), failed: Number(progress.failed) };
    if (after.migrated === before.migrated && after.failed === before.failed) break;
  }

  const poisoned = deploy.vaults[deploy.vaults.length - 1];
  const poisonFailedCode = await readView(admin, managerId, "failed_code", [
    scStr(TAG),
    scAddr(poisoned.address),
  ]);

  // 5. Rollback must be rejected once any instance migrated.
  const rollbackRejected = await simulateCall(admin, managerId, "rollback", [
    scAddr(keysAdmin),
    scStr(TAG),
  ]);
  const rollbackCapture = {
    ok: rollbackRejected.ok,
    code: rollbackRejected.code,
    error: rollbackRejected.error?.slice(0, 300),
  };
  console.log("rollback simulation:", rollbackCapture);

  // 6. Admin quarantines the broken instance: clears its failure marker and
  // promotes the fleet schema once every other instance migrated.
  const quarantine = await invoke(admin, managerId, "quarantine_instance", [
    scAddr(keysAdmin),
    scStr(TAG),
    scAddr(poisoned.address),
  ]);
  const postQuarantine = await readView(admin, managerId, "progress", [scStr(TAG)]);
  const isQuarantined = await readView(admin, managerId, "is_quarantined", [
    scStr(TAG),
    scAddr(poisoned.address),
  ]);
  const depositAfterQuarantine = await simulateCall(admin, poisoned.address, "deposit", [
    scAddr(keysAdmin),
    scI128(1n),
  ]);
  const depositAfterQuarantineCapture = {
    ok: depositAfterQuarantine.ok,
    code: depositAfterQuarantine.code,
    error: depositAfterQuarantine.error?.slice(0, 300),
  };
  console.log("quarantine tx:", quarantine.hash, "progress:", postQuarantine);

  // 7. Renounce: tag becomes permanently immutable.
  const renounce = await invoke(admin, managerId, "renounce_upgrade", [scAddr(keysAdmin), scStr(TAG)]);
  const proposeAfterRenounce = await simulateCall(admin, managerId, "propose", [
    scAddr(keysAdmin),
    scStr(TAG),
    scBytes32(deploy.vaultV1.wasmHash),
    scU32(3),
    scU32(POLICY_FULL),
    scBytes32(preflight.reportHash),
  ]);
  const immutableCapture = {
    ok: proposeAfterRenounce.ok,
    code: proposeAfterRenounce.code,
    error: proposeAfterRenounce.error?.slice(0, 300),
  };
  console.log("propose after renounce simulation:", immutableCapture);

  const finalState = await readView(admin, managerId, "tag_state", [scStr(TAG)]);
  const finalProgress = await readView(admin, managerId, "progress", [scStr(TAG)]);

  const evidence = {
    network: deploy.network,
    completedAt: new Date().toISOString(),
    tag: TAG,
    timelockSecs: minTimelock,
    preflightHash: preflight.reportHash,
    preflightSummary: preflight.summary,
    proposeTx: propose.hash,
    proposedAt,
    eta,
    waited,
    tooEarlyCapture,
    executeTx: execute.hash,
    notMigratedCapture,
    unmigratedWithdrawCapture,
    batches,
    poisonFailedCode: poisonFailedCode === undefined ? null : Number(poisonFailedCode),
    poisonVault: poisoned.address,
    rollbackCapture,
    quarantineTx: quarantine.hash,
    isQuarantined: Boolean(isQuarantined),
    postQuarantineProgress: {
      total: Number(postQuarantine.total),
      migrated: Number(postQuarantine.migrated),
      failed: Number(postQuarantine.failed),
      quarantined: Number(postQuarantine.quarantined),
      cursor: Number(postQuarantine.cursor),
      current_schema: Number(postQuarantine.current_schema),
      target_schema: Number(postQuarantine.target_schema),
      immutable: Boolean(postQuarantine.immutable),
    },
    depositAfterQuarantineCapture,
    renounceTx: renounce.hash,
    immutableCapture,
    final: {
      progress: {
        total: Number(finalProgress.total),
        migrated: Number(finalProgress.migrated),
        failed: Number(finalProgress.failed),
        quarantined: Number(finalProgress.quarantined),
        cursor: Number(finalProgress.cursor),
        current_schema: Number(finalProgress.current_schema),
        target_schema: Number(finalProgress.target_schema),
        immutable: Boolean(finalProgress.immutable),
      },
      tagStateCurrentWasm: finalState.current_wasm,
      tagStateTargetSchema: Number(finalState.target_schema),
      tagStateImmutable: Boolean(finalState.immutable),
    },
  };
  writeJson(path.join(EVIDENCE_DIR, "flip.json"), evidence);
  console.log("wrote evidence/flip.json");
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
