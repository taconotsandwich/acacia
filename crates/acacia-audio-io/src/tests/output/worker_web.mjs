import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";

const { render_workers_started, run_audio_producer, run_audio_thread } =
    await import(pathToFileURL(process.argv[2]).href);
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
const destroyed = [];
const exports = {
    __wbindgen_thread_destroy: (...args) => destroyed.push(args),
    audio_producer_failed: slot => failures.push(slot),
};
const start = slot => run_audio_producer("file:///glue.js", {}, memory, exports, slot);
const thread = (tls, stack) => ({ data: { acaciaAudio: "thread", tls, stack } });
const released = error => ({ data: { released: true, error } });
const errors = [];
console.error = (...args) => errors.push(args);

let settled = false;
let producer = start(0);
let done = producer.done.catch(error => { settled = true; return error; });
const failedStart = assert.rejects(producer.ready, /worker failed/);
assert.equal(worker.payload.slot, 0);
worker.onerror({ message: "worker failed" });
await failedStart;
assert.deepEqual(failures, [0]);
assert.equal(settled, false);
assert.equal(worker.terminated, false);
worker.onmessage(thread(16, 1024));
assert.deepEqual(destroyed, []);
worker.onmessage(released("worker failed"));
assert.equal((await done).message, "worker failed");
assert.equal(worker.terminated, true);
assert.deepEqual(destroyed, [[16, 1024, 0]]);
assert.equal(worker.onerror, null);

// A stream opens its worklet before its renderer starts in the same task.
const opened = render_workers_started();
let openedReady = false;
opened.then(() => { openedReady = true; });
producer = start(1);
const firstWorker = worker;
const second = start(2);
let secondReady = false;
second.ready.then(() => { secondReady = true; });
worker.onmessage(thread(32, 2048));
await Promise.resolve();
await Promise.resolve();
assert.equal(secondReady, false, "later worklets must wait for every earlier thread start");
assert.equal(openedReady, false, "a worklet waits for renderers started later in its task");
firstWorker.onmessage(thread(48, 3072));
await Promise.all([producer.ready, second.ready, opened]);
firstWorker.onmessage(released(null));
worker.onmessage(released(null));
await Promise.all([producer.done, second.done]);
assert.deepEqual(destroyed.slice(1), [[48, 3072, 0], [32, 2048, 0]]);

producer = start(3);
worker.onmessage(released(null));
await Promise.all([
    assert.rejects(producer.ready, /stopped before thread startup/),
    producer.done,
]);
await render_workers_started();

cloneFails = true;
producer = start(3);
await Promise.all([
    assert.rejects(producer.ready, /uncloneable/),
    assert.rejects(producer.done, /uncloneable/),
]);
assert.equal(worker.terminated, true);

let release;
let report;
globalThis.__acaciaAudioProducerHost = (payload, failure, onThread) => {
    assert.equal(payload.slot, 1);
    assert.equal(payload.memory, memory);
    report = failure;
    onThread({ tls: 64, stack: 4096 });
    return new Promise(resolve => { release = resolve; });
};
settled = false;
producer = start(1);
await producer.ready;
done = producer.done.then(() => { settled = true; });
report(new Error("managed failure"));
await Promise.resolve();
assert.deepEqual(failures, [0, 1]);
assert.equal(settled, false);
assert.equal(destroyed.length, 3);
release();
await done;
assert.equal(settled, true);
assert.deepEqual(destroyed.at(-1), [64, 4096, 0]);
assert.equal(errors.length, 2);

const messages = [];
globalThis.postMessage = data => messages.push(data);
globalThis.referencesReleased = 0;
await assert.rejects(run_audio_thread({
    url: new URL("./glue.mjs", import.meta.url).href, module: {}, memory, slot: 0,
}), /pump failed/);
assert.deepEqual(messages[0], { acaciaAudio: "thread", generation: undefined, tls: 16, stack: 1024 });
assert.equal(globalThis.referencesReleased, 0);
await assert.rejects(run_audio_thread({
    url: new URL("./glue.mjs", import.meta.url).href, module: {}, memory, slot: 1,
    bridge: new URL("./bridge.mjs", import.meta.url).href, generation: 7,
}, { token: 321 }), /pump failed/);
assert.equal(globalThis.hostInstalled, true);
assert.equal(globalThis.hostReleased, true);
assert.equal(globalThis.referencesReleased, 1);
assert.equal(messages[1].generation, 7);
