import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const { run_audio_producer, run_audio_thread } = await import(pathToFileURL(process.argv[2]).href);

let worker;
let cloneFails = false;
globalThis.Worker = class {
    terminated = false;
    constructor() { worker = this; }
    postMessage(data) {
        if (cloneFails) throw new Error("uncloneable payload");
        this.payload = data;
    }
    terminate() { this.terminated = true; }
};
const memory = new WebAssembly.Memory({ initial: 1, maximum: 2, shared: true });
const failures = [];
const exports = { audio_producer_failed: slot => failures.push(slot) };
let settled = false;
const errors = [];
console.error = (...args) => errors.push(args);
let done = run_audio_producer("file:///glue.js", {}, memory, exports, 0)
    .catch(error => { settled = true; return error; });
assert.equal(worker.payload.slot, 0);
worker.onerror({ message: "worker failed" });
await Promise.resolve();
assert.deepEqual(failures, [0]);
assert.equal(settled, false);
assert.equal(worker.terminated, false);
worker.onmessage({ data: { progress: true } });
await Promise.resolve();
assert.equal(settled, false);
worker.onmessage({ data: { released: true, error: "worker failed" } });
assert.equal((await done).message, "worker failed");
assert.equal(worker.terminated, true);
assert.equal(worker.onerror, null);

done = run_audio_producer("file:///glue.js", {}, memory, exports, 1);
worker.onmessage({ data: { released: true, error: null } });
await done;
assert.equal(worker.terminated, true);
assert.deepEqual(failures, [0]);
cloneFails = true;
await assert.rejects(run_audio_producer("file:///glue.js", {}, memory, exports, 2), /uncloneable/);
assert.equal(worker.terminated, true);

let release;
let report;
globalThis.__acaciaAudioProducerHost = (payload, failure) => {
    assert.equal(payload.slot, 3);
    assert.equal(payload.memory, memory);
    report = failure;
    return new Promise(resolve => { release = resolve; });
};
settled = false;
done = run_audio_producer("file:///glue.js", {}, memory, exports, 3).then(() => { settled = true; });
report(new Error("managed failure"));
await Promise.resolve();
assert.deepEqual(failures, [0, 3]);
assert.equal(settled, false);
release();
await done;
assert.equal(settled, true);
assert.equal(errors.length, 2);

globalThis.destroyed = 0;
await assert.rejects(run_audio_thread({
    url: new URL("./glue.mjs", import.meta.url).href, module: {}, memory, slot: 0,
}), /pump failed/);
assert.equal(globalThis.destroyed, 1);
await assert.rejects(run_audio_thread({
    url: new URL("./glue.mjs", import.meta.url).href, module: {}, memory, slot: 1,
    bridge: new URL("./bridge.mjs", import.meta.url).href,
}, { token: 321 }), /pump failed/);
assert.equal(globalThis.hostInstalled, true);
assert.equal(globalThis.hostReleased, true);
assert.equal(globalThis.destroyed, 2);
