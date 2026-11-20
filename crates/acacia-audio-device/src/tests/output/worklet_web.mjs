import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
const { open_audio_worklet } = await import(pathToFileURL(process.argv[2]).href);
const events = [];
let deliverStop = true;
let onStop;
globalThis.AudioWorkletNode = class {
    port = {
        onmessage: null,
        postMessage: () => {
            events.push("last callback");
            onStop?.();
            if (deliverStop) queueMicrotask(() => this.port.onmessage({ data: "stopped" }));
        },
        close: () => events.push("port closed"),
    };
    constructor() {
        events.push("node constructed");
        queueMicrotask(() => this.port.onmessage({ data: { ready: true, tls: 16, stack: 1024 } }));
    }
    connect() { events.push("connected"); }
    disconnect() { events.push("disconnected"); }
};
const context = () => Object.assign(new EventTarget(), {
    state: "suspended", destination: {},
    audioWorklet: { addModule: async () => { events.push("module loaded"); } },
    async close() {
        this.state = "closed";
        events.push("context closed");
        this.dispatchEvent(new Event("statechange"));
    },
});
const exports = { __wbindgen_thread_destroy(tls, stack, size) {
    assert.deepEqual([tls, stack, size], [16, 1024, 0]);
    assert(events.includes("context closed"));
    events.push("thread freed");
} };
let ready;
const startup = new Promise(resolve => { ready = resolve; });
let bridge = open_audio_worklet(context(), "file:///glue.js", {}, {}, 123, 2, startup, exports);
await Promise.resolve();
assert.deepEqual(events, []);
ready();
await bridge.ready;
assert.deepEqual(events, ["module loaded", "node constructed", "connected"]);
bridge.close();
await bridge.completed;
assert.deepEqual(events.slice(3), ["last callback", "disconnected", "port closed", "context closed", "thread freed"]);
bridge.close();
assert.equal(events.filter(event => event === "thread freed").length, 1);

events.length = 0;
const cancelled = new Promise(resolve => { ready = resolve; });
bridge = open_audio_worklet(context(), "file:///glue.js", {}, {}, 124, 2, cancelled, exports);
bridge.close();
ready();
await bridge.completed;
assert.deepEqual(events, ["context closed"]);

for (const alreadyClosed of [true, false]) {
    events.length = 0;
    deliverStop = false;
    const closedContext = context();
    bridge = open_audio_worklet(closedContext, "file:///glue.js", {}, {}, 126, 2,
        Promise.resolve(), exports);
    await bridge.ready;
    if (alreadyClosed) await closedContext.close();
    const stopRequested = new Promise(resolve => { onStop = resolve; });
    bridge.close();
    if (!alreadyClosed) {
        await stopRequested;
        await closedContext.close();
    }
    await bridge.completed;
    assert.equal(events.filter(event => event === "thread freed").length, 1);
    assert(events.indexOf("thread freed") > events.indexOf("context closed"));
    assert(events.includes("port closed"));
    bridge.close();
}

events.length = 0;
bridge = open_audio_worklet(context(), "file:///glue.js", {}, {}, 125, 2,
    Promise.reject(new Error("producer refused")), exports);
await Promise.all([
    assert.rejects(bridge.ready, /producer refused/),
    assert.rejects(bridge.completed, /producer refused/),
]);
assert.deepEqual(events, ["context closed"]);
