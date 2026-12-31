// Read-only preflight: checks every registered vault before the flip.
// Flags conservation mismatches (e.g. the poisoned vault) without sending
// any transaction. Writes evidence/preflight.json.

import { sha256Hex } from "./lib.mjs";
import {
  EVIDENCE_DIR,
  ROOT,
  jsonReplacer,
  loadKeys,
  readJson,
  readView,
  scAddr,
  scStr,
  writeJson,
} from "./lib.mjs";
import path from "node:path";

export async function buildPreflight(deploy, keys) {
  const admin = keys.admin;
  const managerId = deploy.manager.id;
  const tag = deploy.tag;

  const tagState = await readView(admin, managerId, "tag_state", [scStr(tag)]);

  const instances = [];
  for (const vault of deploy.vaults) {
    const schema = Number(await readView(admin, vault.address, "schema_version", []));
    const adminBalance = BigInt(
      await readView(admin, vault.address, "balance", [scAddr(deploy.admin)]),
    );
    const user2Balance = BigInt(
      await readView(admin, vault.address, "balance", [scAddr(deploy.user2)]),
    );
    const tokenBalance = BigInt(
      await readView(admin, deploy.xlmSac, "balance", [scAddr(vault.address)]),
    );
    const expectedTotal = BigInt(vault.adminBalance) + BigInt(vault.user2Balance);
    const conservationOk = tokenBalance === expectedTotal;
    instances.push({
      index: vault.index,
      address: vault.address,
      schema,
      adminBalance: adminBalance.toString(),
      user2Balance: user2Balance.toString(),
      expectedTotal: expectedTotal.toString(),
      tokenBalance: tokenBalance.toString(),
      conservationOk,
      predictedOutcome: !conservationOk
        ? "fail:ConservationMismatch(#13)"
        : schema >= 2
          ? "already-migrated"
          : "migrate",
      note: vault.poisoned ? "direct SAC transfer of 1 stroop breaks conservation" : undefined,
    });
  }

  const core = {
    network: deploy.network,
    rpc: deploy.rpc,
    manager: managerId,
    tag,
    target: {
      wasmHash: deploy.vaultV2.wasmHash,
      targetSchema: Number(tagState.target_schema) + 1,
    },
    tagState: {
      current_wasm: tagState.current_wasm,
      current_schema: Number(tagState.current_schema),
      target_schema: Number(tagState.target_schema),
      immutable: Boolean(tagState.immutable),
    },
    instances,
    summary: {
      total: instances.length,
      predictedMigrate: instances.filter((i) => i.predictedOutcome === "migrate").length,
      predictedFailures: instances.filter((i) => i.predictedOutcome.startsWith("fail:")).length,
    },
  };
  const reportHash = sha256Hex(Buffer.from(JSON.stringify(core, jsonReplacer)));
  return { generatedAt: new Date().toISOString(), ...core, reportHash };
}

async function main() {
  const deploy = readJson(path.join(EVIDENCE_DIR, "deploy.json"));
  if (!deploy) throw new Error("missing evidence/deploy.json; run deploy first");
  const keys = loadKeys();
  const report = await buildPreflight(deploy, keys);
  writeJson(path.join(EVIDENCE_DIR, "preflight.json"), report);
  console.log(
    `preflight: ${report.summary.predictedMigrate}/${report.summary.total} migrate, ` +
      `${report.summary.predictedFailures} predicted failure(s), hash ${report.reportHash}`,
  );
  for (const inst of report.instances) {
    if (!inst.conservationOk) {
      console.log(`  flagged vault[${inst.index}] ${inst.address}: ${inst.predictedOutcome}`);
    }
  }
}

if (import.meta.main) {
  main().catch((err) => {
    console.error(err);
    process.exit(1);
  });
}
