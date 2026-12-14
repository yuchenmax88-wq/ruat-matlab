// Run from repository root after building the offline page. No npm packages.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = path => readFileSync(path, 'utf8');
const page = read('target/RUAT.html');
const source = page.match(/<script>([\s\S]+)<\/script>/)[1];
new Function(source); // Parse the UI script without executing it.
const bytes = Buffer.from(source.match(/atob\('([^']+)'\)/)[1], 'base64');
const {instance:{exports:engine}} = await WebAssembly.instantiate(bytes);
function compute(script, file = '') {
  const input = Buffer.from(script + '\0' + file);
  const offset = engine.ruat_input(input.length);
  assert.ok(offset);
  new Uint8Array(engine.memory.buffer, offset, input.length).set(input);
  const output = engine.ruat_compute();
  return JSON.parse(Buffer.from(engine.memory.buffer, output, engine.ruat_size()).toString());
}
const fit = compute(read('examples/fit.m'));
assert.equal(fit.simulation.status,'pass');
const csv = compute('x=data(:,1)', '1,2\n3,4');
assert.deepEqual(csv.workspace.variables.x.data,[1,3]);
const filter = compute('',read('projects/filter.ruat'));
assert.equal(filter.error,undefined);
assert.equal(filter.simulation.status,'pass');
assert.equal(filter.waveform.trim().split('\n').length,502);
assert.equal(filter.workspace.variables.tau.rows,3);
assert.ok(filter.snapshot.startsWith('ruat-workspace 1'));
const changed = compute('x=tau(1,1)',filter.project);
assert.equal(changed.workspace.variables.x.data[0],0.0005);
assert.deepEqual(compute('',changed.project).workspace,changed.workspace);
assert.deepEqual(compute('',changed.snapshot).workspace,changed.workspace);
assert.equal(compute('',changed.snapshot).simulation,null);
assert.equal(compute('',read('projects/rc-locked.ruat')).simulation.status,'pass');
assert.match(compute('','ruat 2\ninvalid').error,/database/);
assert.equal(compute('','ruat-workspace 1\nvar\tRfit\t1\t1\t1\nhistory\tx=1/0').simulation,null);
assert.ok(page.includes('data-preset="filter"'));
assert.ok(page.includes('Filter@1'));
console.log('Offline WASM passed: examples, CSV, project, workspace, history and error handling.');
