// Every render worker start, in creation order. A thread start may hold the
// shared temporary stack lock, which an AudioWorklet start cannot wait on.
let started = Promise.resolve();

// The worker's state word: inside WASM, sleeping between pumps, or stopped.
const RUNNING = 0;
const SLEEPING = 1;
const STOPPED = 2;

/**
 * Keep rendering independent of both the document and the device callback.
 * `ready` settles once this and every earlier worker finished its thread start;
 * `done` settles after the worker stopped and its stack was released.
 * `stop` releases a sleeping worker's stack before it returns.
 * @param {string} url
 * @param {WebAssembly.Module} module
 * @param {WebAssembly.Memory} memory
 * @param {{ __wbindgen_thread_destroy(tls: number, stack: number, size: number): void }} exports
 * @param {number} address
 * @returns {{ ready: Promise<void>, done: Promise<void>, stop(): void }}
 */
export function run_audio_producer(url, module, memory, exports, address) {
    const source = `
        import { initSync, pump_audio_producer } from ${JSON.stringify(url)};
        self.onmessage = ({ data }) => {
            const instance = initSync({ module: data.module, memory: data.memory });
            self.postMessage({ tls: instance.__tls_base.value, stack: instance.__stack_alloc.value });
            // Nested browser timers are clamped. This dedicated worker may
            // block, so use the same bounded 1 ms sleep as the native producer.
            // It leaves and reenters WASM only through the state word.
            const state = data.state;
            do {
                pump_audio_producer(data.address);
                if (Atomics.compareExchange(state, 0, ${RUNNING}, ${SLEEPING}) !== ${RUNNING}) break;
                Atomics.wait(state, 0, ${SLEEPING}, 1);
            } while (Atomics.compareExchange(state, 0, ${SLEEPING}, ${RUNNING}) === ${SLEEPING});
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
    const state = new Int32Array(new SharedArrayBuffer(4));
    let thread = null;
    let stop;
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
            thread = null;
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
            worker.postMessage({ module, memory, address, state });
        } catch (error) {
            fail(error);
        }
        stop = () => {
            // A sleeping worker never reenters WASM once stopped, so release
            // its stack now. Released only after the next output's first
            // allocations took the free space beside it, the stack alone is too
            // small for the next aligned stack allocation, and memory grows by
            // a stack instead.
            if (thread && Atomics.compareExchange(state, 0, SLEEPING, STOPPED) === SLEEPING) {
                finish();
                resolve();
                return;
            }
            // A starting or pumping worker stops after its current WASM call.
            Atomics.store(state, 0, STOPPED);
            Atomics.notify(state, 0);
        };
    });
    const ready = Promise.allSettled([started, start]).then(() => start);
    started = ready.catch(() => {});
    return { ready, done, stop };
}
