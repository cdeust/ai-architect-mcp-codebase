// Opt-in development witness for PR #638. Run against trusted, built sibling
// workspaces. Only Architect OS creates a Plan. No release pins are written.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const [os, spec, binary, repo, sockets] = process.argv.slice(2).map(p => realpathSync(p));
const load = (root, path) => import(pathToFileURL(join(root, path)).href);
const { runPlan } = await load(os, 'tools/plan/src/main.ts');
const { driveHostedDefine } = await load(os, 'tools/define/src/application/drive-spec.ts');
const { hostedRequest } = await load(os, 'tools/define/src/infrastructure/hosted-request.ts');
const { withPlanningSpec } = await load(os, 'tools/define/src/infrastructure/prd-gen.ts');
const { SandboxCodeGraph } = await load(os, 'tools/plan/src/infrastructure/sandbox-code-graph.ts');
const { pinFor } = await load(os, 'tools/plan/src/infrastructure/codebase-pin.ts');
const { defineGrounding } = await load(os, 'packages/contracts/src/define-grounding.ts');
const { processRunnerOptions, SrtSandboxRunner } = await load(os, 'packages/sandbox/src/index.ts');
const { DefineGroundingSchema, groundingProof, groundingDraft } =
  await load(spec, 'packages/orchestration/src/impact-evidence.ts');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const git = (root, ...args) => execFileSync('git', ['--no-optional-locks', '-C', root, ...args],
  { encoding: 'utf8' }).trim();
const snapshot = { commit: git(repo, 'rev-parse', 'HEAD'), tree: git(repo, 'rev-parse', 'HEAD^{tree}') };
assert.equal(snapshot.commit, 'cd6f935f6733d51b7051d1f50d418263ebc0dcd2');
assert.equal(git(repo, 'status', '--porcelain'), '');
const graphParent = join(process.env.ARCHITECT_OS_RUN_DIR, 'tmp');
const before = readdirSync(graphParent);
const production = pinFor(readFileSync(join(os, 'tools/runtime/codebase-pins'), 'utf8'),
  process.platform + '-' + process.arch);
assert(production, 'no production pin for this host');
const digest = sha(readFileSync(binary));
const graph = pin => new SandboxCodeGraph({
  binary, graphParent, pin,
  runner: variables => new SrtSandboxRunner({
    ...processRunnerOptions(os, process.execPath, variables), tmpRoot: sockets,
  }),
});

// Prove the existing pin refuses this candidate before injecting its digest
// in this process only. The native adapter still checks the server version.
const refused = await graph(production).files(repo);
assert.equal(refused.status, 'failed');
assert.equal(refused.error.code, 'CODE_GRAPH_UNPINNED');
const candidate = graph({ ...production, binary_sha256: digest });
// Synthetic forge input, following Architect OS tools/define/features/steps/hosted-plan.ts.
// The decision is confined to this fixture. No account or dispatcher is connected.
const feature = [
  '# Intent: Explain label retrieval', '', 'Author: Test team', 'Status: ready', '',
  '## Problem', '', 'Readers cannot find getAllLabels.', '',
  '## Proposed outcome', '', 'Identify the getAllLabels declaration.', '',
  '## Affected users and systems', '', 'Label service maintainers.', '',
  '## Constraints', '', 'Low. Preserve routing.',
].join('\n');
const source = feature + '\n';
const accepted = { source_sha256: sha(source), feature_sha256: sha(feature) };
const decision = { step: 'audit', execution_sha: 'a'.repeat(40), accepted };
const reader = text => ({ async file(commit, path) {
  assert.equal(commit, decision.execution_sha);
  assert.equal(path, 'steps/_review/audit/intent.md');
  return Buffer.from(text);
} });
// Account shape and limits from Architect OS spec-host-recovery.ts fixture().
const account = (provider, model) => ({
  route: { provider, model }, account: provider, quota: 2, billing: 'subscription',
});
const settings = {
  bundle_sha256: sha(readFileSync(join(spec, 'mcp-server/index.js'))),
  prd_context: 'feature', session_limit_seconds: 600, verdict_cap: 30,
  drafter: account('openai', 'author'), reviewer: account('google', 'reviewer'),
  panel_reviewer: account('google', 'panel'),
};
await assert.rejects(hostedRequest(decision, reader(source + 'edit'), settings, graphParent),
  /SPEC_INTENT_CHANGED/);
const { config } = await hostedRequest(decision, reader(source), settings, graphParent);
assert.equal(config.feature_description, feature);
const packet = await candidate.grounding(repo, snapshot, config.feature_description);
// A resume may build a fresh index. Never sort or trim the packet here:
// Architect OS binds the exact serialized projection in its journal.
const replay = await candidate.grounding(repo, snapshot, config.feature_description);
assert.equal(JSON.stringify(replay), JSON.stringify(packet));
assert(packet.matched_symbols.some(s =>
  s.file_path === 'src/main/java/io/github/jhipster/sample/web/rest/LabelResource.java'
  && s.qualified_name.includes('getAllLabels')));
const parsed = DefineGroundingSchema.parse(defineGrounding.parse(packet));
assert.deepEqual(parsed, packet);
assert.equal(groundingProof(parsed).define_grounding_sha256, sha(JSON.stringify(packet)));
assert(groundingDraft(parsed).includes('getAllLabels'));
assert.equal(groundingDraft(undefined), '');
for (const extra of [{ compiler_http: {} }, { approval_binding: 'approved' }]) {
  const invalid = { ...packet, ...extra };
  assert(!defineGrounding.safeParse(invalid).success);
  assert(!DefineGroundingSchema.safeParse(invalid).success);
}

// Stop at the first request for work, after the host has verified the Spec
// acknowledgement. This probe cannot authorize, invoke or submit a model turn.
async function negotiate(observations) {
  const home = mkdtempSync(join(graphParent, 'define-'));
  const stop = new Error('verified startup');
  let journal;
  try {
    await withPlanningSpec(process.execPath, spec, home, home, config, async (call, checkStartup) => {
      const host = {
        checkStartup, verifyIntent: async () => accepted,
        load: () => structuredClone(journal), save: value => { journal = structuredClone(value); },
        async call(name, args) {
          if (name === 'get_pipeline_state') {
            assert.equal(args.run_id, journal.run_id);
            const page = JSON.parse(await call(name, args));
            assert.equal(page.run_id, journal.run_id);
            assert.equal(page.action.kind, 'spawn_subagents');
            throw stop;
          }
          assert.equal(name, 'start_pipeline');
          assert.equal(args.feature_description, feature);
          assert.deepEqual(args.accepted_intent_v1, accepted);
          assert.deepEqual(args.define_grounding_v1, observations);
          return call(name, args);
        },
      };
      if (observations) host.readGrounding = async () => observations;
      await assert.rejects(driveHostedDefine(host, config), error => error === stop);
      assert(journal.run_id);
      assert.deepEqual(journal.accepted_intent_v1, accepted);
      assert.equal(journal.define_grounding_sha256, groundingProof(observations)?.define_grounding_sha256);
      if (observations) host.readGrounding = async () => replay;
      await assert.rejects(driveHostedDefine(host, config, true), error => error === stop);
      if (observations) {
        host.readGrounding = async () => ({
          ...replay, matched_symbols: replay.matched_symbols.slice(1),
        });
        await assert.rejects(driveHostedDefine(host, config, true), /SPEC_GROUNDING_JOURNAL_MISMATCH/);
        delete host.readGrounding;
      } else host.readGrounding = async () => parsed;
      await assert.rejects(driveHostedDefine(host, config, true), /SPEC_GROUNDING_JOURNAL_MISMATCH/);
    }, 'define');
  } finally {
    rmSync(home, { recursive: true });
  }
}
await negotiate(undefined);
await negotiate(parsed);

const policyFixture = join(os, 'docs/examples/first-plan/policy.json');
async function prepare(action, extra = [], expectedExit = 0, policy = policyFixture) {
  const inputs = ['define', 'proposal'].map(name =>
    join(os, 'docs/examples/first-plan', name + '.json'));
  let out = '', err = '';
  const proc = {
    argv: [process.execPath, 'plan', action, ...inputs, policy, ...extra],
    stdout: { write(s) { out += s; } }, stderr: { write(s) { err += s; } },
  };
  const exit = await runPlan(proc, undefined, undefined, async path => {
    assert.equal(path, binary);
    return candidate;
  });
  assert.equal(exit, expectedExit, err);
  if (exit && action === 'prepare') {
    assert.equal(out, '');
    assert.match(err, /PLAN_BEHAVIOR_CONTRACT_INCOMPLETE: INDEPENDENT_VALIDATION_PLAN_MISSING/);
    return;
  }
  assert.equal(err, '');
  return JSON.parse(out);
}

const baseline = await prepare('prepare');
const preview = await prepare('prepare-graph', [repo, binary]);
assert.deepEqual(preview.plan, baseline);
assert.equal(preview.plan.status, 'pending');
assert.equal(preview.code_graph.approval_binding, 'none');
assert(preview.code_graph.graph_files > 0);
assert(!('compiler_http' in preview.code_graph));

// A proposed validation can be complete before a single check has run.
// Exercise the real preview command on both sides of that boundary.
async function behaviorPreview(independent) {
  const path = 'src/main/java/io/github/jhipster/sample/web/rest/LabelResource.java';
  const contract = {
    version: 'modernization_behavior_contract_v1', source_commit: snapshot.commit,
    phase: { id: 'labels', mode: 'transform', modules: [path],
      entry_conditions: ['Pinned LabelResource'], exit_conditions: ['Preserve the GET mapping'] },
    basis: { kind: 'p0_rules', rules: [{
      id: 'LABELS', rule: 'Map GET /api/labels to getAllLabels',
      inputs: ['GET /api/labels'], expected_outputs: ['getAllLabels'],
      confidence: 'high', review: 'unreviewed',
      sources: [{ path, sha256: sha(readFileSync(join(repo, path))) }],
    }] },
    validation: [{ method: 'contract', independent, expected_evidence: 'Exact mapping and source range' }],
    unresolved_questions: [],
  };
  const folder = mkdtempSync(join(graphParent, 'behavior-'));
  try {
    const file = join(folder, 'contract.json');
    writeFileSync(file, JSON.stringify(contract), { flag: 'wx' });
    const result = await prepare('prepare-behavior-contract', [file], independent ? 0 : 1);
    assert.deepEqual(result.plan, baseline);
    const report = result.behavior_contract;
    assert.equal(report.status, independent ? 'contract_inputs_present' : 'incomplete');
    assert.deepEqual(report.blockers.map(b => b.code),
      independent ? [] : ['INDEPENDENT_VALIDATION_PLAN_MISSING']);
    assert.equal(report.validation_status, 'not_executed');
    assert.equal(report.approval_binding, 'none');
    assert.equal(report.plan_association, 'not_checked');
    // The policy path, unlike a preview, binds the written obligation to the Plan.
    const policy = join(folder, 'policy.json');
    const settings = JSON.parse(readFileSync(policyFixture, 'utf8'));
    writeFileSync(policy, JSON.stringify({ ...settings, modernization_behavior_contract: contract }),
      { flag: 'wx' });
    const bound = await prepare('prepare', [], independent ? 0 : 2, policy);
    if (independent) {
      assert.equal(bound.status, 'pending');
      assert.notEqual(bound.approval_sha256, baseline.approval_sha256);
      assert.equal(bound.manifest.source_sha256.policy, sha(readFileSync(policy)));
      assert.deepEqual(bound.modernization.contract, contract);
      assert.equal(bound.modernization.approval_scope, 'plan_inputs_only');
      assert.equal(bound.modernization.validation_status, 'not_executed');
    }
    return report.status;
  } finally {
    rmSync(folder, { recursive: true });
  }
}
const behavior = [await behaviorPreview(false), await behaviorPreview(true)];
assert.deepEqual(readdirSync(graphParent).sort(), before.sort());
assert.equal(git(repo, 'status', '--porcelain'), '');
console.log(JSON.stringify({
  bundle_sha256: settings.bundle_sha256, accepted, define_start: ['without_graph', 'with_graph'],
  snapshot, producer: packet.producer, grounding: groundingProof(parsed), behavior,
  symbols: packet.matched_symbols.length, files: preview.code_graph.graph_files,
  plan: preview.plan.status, plan_sha256: sha(JSON.stringify(baseline)),
  approval_binding: preview.code_graph.approval_binding, production: refused.error.code,
}));
