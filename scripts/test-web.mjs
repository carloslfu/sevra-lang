// Smoke test the generated binding with a real WebAssembly instance in Node 22+.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { initSync, playground } from "../pkg/sevra.js";

const bytes = await readFile(new URL("../pkg/sevra_bg.wasm", import.meta.url));
const module = new WebAssembly.Module(bytes);
assert.deepEqual(WebAssembly.Module.imports(module), []);
initSync({ module });
const run = (mode, source) => JSON.parse(playground(mode, source));
const preview = run("schedule", 'simulate { set revenue.expected = time("2026-12-18T16:00:00-05:00") query finish }');
assert.equal(preview.outputs[0].outputs[0].reading.result.Ok.value, "2026-12-21T10:00:00-05:00");
assert.equal(run("schedule", "query finish").outputs[0].reading.result.Ok.value, "2026-12-17T12:00:00-05:00");
assert.equal(run("stale", "commit deliver").error.code, "R021");
assert.equal(run("approved", "commit send(mail, investor_email)").error.code, "E021");
assert.equal(run("renewed", "commit deliver").outbox, 1);
assert.match(playground("program", "query 9223372036854775807"), /9223372036854775807/);
assert.equal(run("program", "derive x = 6 * 7 query x").outputs[0].reading.result.Ok.value, 42);
assert.equal(run("program", "query x").error.code, "E005");
console.log("WebAssembly smoke test passed. No host imports.");
