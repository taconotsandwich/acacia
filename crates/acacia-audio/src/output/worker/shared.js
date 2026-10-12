// Every render worker start, in creation order. A thread start may hold the
// shared temporary stack lock, which an AudioWorklet start cannot wait on.
let started = Promise.resolve();

/**
 * Keep rendering independent of both the document and the device callback.
 * `ready` settles once this and every earlier worker finished its thread start;
 * `done` settles after the worker stopped and its stack was released.
 * @param {string} url
 * @param {WebAssembly.Module} module
 * @param {WebAssembly.Memory} memory
 * @param {{ __wbindgen_thread_destroy(tls: number, stack: number, size: number): void }} exports
 * @param {number} address
 * @returns {{ ready: Promise<void>, done: Promise<void> }}
 */
export function run_audio_producer(url, module, memory, exports, address) {
    const source = `
        import { initSync, pump_audio_producer } from ${JSON.stringify(url)};
        self.onmessage = ({ data }) => {
            const instance = initSync({ module: data.module, memory: data.memory });
            self.postMessage({ tls: instance.__tls_base.value, stack: instance.__stack_alloc.value });
            // Nested browser timers are clamped. This dedicated worker may
            // block, so use the same bounded 1 ms sleep as the native producer.
            const sleep = new Int32Array(new SharedArrayBuffer(4));
            while (pump_audio_producer(data.address)) Atomics.wait(sleep, 0, 0, 1);
            self.postMessage(null);
        };
    `;
    const workerUrl = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    let worker;
    try {
        worker = new Worker(workerUrl, { type: "module", name: "acacia-audio-render" });
    } finally {
        URL.revokeObjectURL(workerUrl);
    }
    let thread = null;
    let markStarted;
    let markFailed;
    const start = new Promise((resolve, reject) => {
        markStarted = resolve;
        markFailed = reject;
    });
    const done = new Promise((resolve, reject) => {
        const finish = () => {
            worker.terminate();
            worker.onmessage = null;
            worker.onerror = null;
            worker.onmessageerror = null;
            // The worker made its last WASM call before it stopped. Release its
            // TLS and stack from here with the leader form of the destroy hook,
            // which never takes the temporary stack lock.
            if (thread) exports.__wbindgen_thread_destroy(thread.tls, thread.stack, 0);
        };
        const fail = error => {
            finish();
            markFailed(error);
            reject(error);
        };
        worker.onmessage = ({ data }) => {
            if (data === null) {
                finish();
                resolve();
            } else {
                thread = data;
                markStarted();
            }
        };
        worker.onerror = event => fail(new Error(event.message));
        worker.onmessageerror = () => fail(new Error("audio worker message failed"));
        try {
            worker.postMessage({ module, memory, address });
        } catch (error) {
            fail(error);
        }
    });
    const ready = Promise.allSettled([started, start]).then(() => start);
    started = ready.catch(() => {});
    return { ready, done };
}
