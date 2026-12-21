// Development replay only. Run from a trusted checkout under the Architect OS
// launcher. No approval, model, GitHub token or candidate command is needed.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const [os, sockets] = process.argv.slice(2).map(p => realpathSync(p));
const load = path => import(pathToFileURL(join(os, path)).href);
const { runPlan } = await load('tools/plan/src/main.ts');
const { processRunnerOptions, SrtSandboxRunner } = await load('packages/sandbox/src/index.ts');
const { runCheck, sandboxCheck } = await load('packages/sandbox/src/step-tool.ts');
const { passed } = await load('packages/sandbox/src/step-checks.ts');
const { stepFileSchema } = await load('packages/sandbox/src/step-file.ts');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const tmp = join(realpathSync(process.env.ARCHITECT_OS_RUN_DIR), 'tmp');
const inputs = join(tmp, 'fresh', 'compiler-facts');
const source = name => readFileSync(new URL('./fixtures/jhipster-http/' + name, import.meta.url));
// Independent expected bytes from smoke_jhipster_http.py at Codebase 5b7a23d.
// The sandbox reads data only. Neither the fixture nor a model supplies code.
const pins = [
  ['angular.json', 'cce6ce559aa084e49331dc49d8b521085208e5b3e17d65dc87a7fbd049660316'],
  ['spring.jsonl', 'ed9fbefa3b99f8785568ca9f0ee538e89f8dbad77f1847b762f64041165fcf06'],
];
const verify = "const [path,expected]=process.argv.slice(1);" +
  "const bytes=require('node:fs').readFileSync(path);" +
  "if(require('node:crypto').createHash('sha256').update(bytes).digest('hex')!==expected)" +
  "{console.error('FACT_BYTES_CHANGED');process.exitCode=1}";
const policy = JSON.parse(readFileSync(join(os, 'docs/examples/first-plan/policy.json'), 'utf8'));
policy.step.checks = pins.map(([file, digest]) => ({
  name: file.split('.')[0],
  command: [process.execPath, '-e', verify, join(inputs, file), digest],
  limitSeconds: policy.step.build.limitSeconds,
}));
policy.step.acceptanceChecks = [{ id: 'AC-001', check: 'spring' }];
const criterion = 'The Angular and Spring facts match the published JHipster fixture byte for byte.';
const define = { handoff: {
  version: 1, run_id: 'run_compiler_facts',
  requirements: [{ id: 'FR-001', text: 'Preserve supplied compiler evidence.' }],
  acceptance: [{ id: 'AC-001', text: criterion, requirement_ids: ['FR-001'] }],
} };
const proposal = { step: 'compiler-facts', objective: criterion,
  verification: 'Check the SHA-256 of both supplied files.', acceptance_ids: ['AC-001'] };

async function prepare(folder) {
  const paths = [define, proposal, policy].map((data, i) => {
    const path = join(folder, ['define.json', 'proposal.json', 'policy.json'][i]);
    writeFileSync(path, JSON.stringify(data), { flag: 'wx' });
    return path;
  });
  let out = '', err = '';
  const exit = await runPlan({
    argv: [process.execPath, 'plan', 'prepare', ...paths],
    stdout: { write(s) { out += s; } }, stderr: { write(s) { err += s; } },
  });
  assert.equal(exit, 0, err);
  const plan = JSON.parse(out);
  assert.equal(plan.status, 'pending');
  assert.equal(plan.manifest.source_sha256.policy, sha(JSON.stringify(policy)));
  const text = plan.files['step.json'];
  assert.equal(sha(text), plan.manifest.files_sha256['step.json']);
  const step = stepFileSchema().parse(JSON.parse(text));
  assert.deepEqual(step.acceptanceChecks, policy.step.acceptanceChecks);
  assert.deepEqual(step.checks, policy.step.checks);
  return step;
}

const folder = join(tmp, 'plan-compiler-facts');
mkdirSync(folder);
try {
  const step = await prepare(folder);
  mkdirSync(join(tmp, 'fresh'), { recursive: true });
  mkdirSync(inputs);
  try {
    for (const [file] of pins) writeFileSync(join(inputs, file), source(file), { flag: 'wx' });
    const runner = new SrtSandboxRunner({
      ...processRunnerOptions(os, process.execPath, { inputs }), tmpRoot: sockets,
    });
    const check = sandboxCheck(runner, os);
    for (const config of step.checks) {
      const result = await runCheck(check, Date.now, config);
      assert(passed(result), result.output);
    }
    const changed = source('spring.jsonl');
    changed[0] ^= 1;
    writeFileSync(join(inputs, 'spring.jsonl'), changed);
    const rejected = await runCheck(check, Date.now, step.checks[1]);
    assert.equal(passed(rejected), false);
    assert.equal(rejected.exitCode, 1, rejected.output);
    assert.equal(rejected.stopped, false);
    assert.equal(rejected.output.trim(), 'FACT_BYTES_CHANGED');
    console.log(JSON.stringify({ plan: 'pending', checks: step.checks.map(c => c.name),
      changed: rejected.output.trim(), approval: 'none' }));
  } finally {
    rmSync(inputs, { recursive: true });
  }
} finally {
  rmSync(folder, { recursive: true });
}
