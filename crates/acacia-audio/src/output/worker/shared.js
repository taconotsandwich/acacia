// Every render worker start, in creation order. A thread start may hold the
// shared temporary stack lock, which an AudioWorklet start cannot wait on.
let started = Promise.resolve();

/**
 * Settles once every render worker started by the end of the current task has
 * finished its thread start. A stream opens its worklet before the renderer it
 * goes with starts in the same task, so the chain is read after that task.
 * @returns {Promise<void>}
 */
export function render_workers_started() {
    return Promise.resolve().then(() => started);
}

/**
 * @typedef {{url: string, module: WebAssembly.Module,
 * memory: WebAssembly.Memory, slot: number, generation?: number, bridge?: string}} AudioThreadPayload
 * @typedef {{tls: number, stack: number}} AudioThreadAllocation
 */

/**
 * @param {AudioThreadPayload} data
 * @param {Record<string, unknown> | undefined} managed
 */
export async function run_audio_thread(data, managed) {
    const glue = await import(data.url);
    const instance = glue.initSync({ module: data.module, memory: data.memory });
    globalThis.postMessage({ acaciaAudio: "thread", generation: data.generation,
        tls: instance.__tls_base.value, stack: instance.__stack_alloc.value });
    let releaseHost;
    try {
        if (managed) {
            if (!data.bridge) throw new Error("Managed audio processor bridge URL is missing");
            const bridge = await import(data.bridge);
            releaseHost = bridge.installAcaciaAudioProcessorHost(data.memory, managed);
        }
        glue.run_audio_producer_thread(data.slot);
    } finally {
        try { if (managed) glue.release_audio_thread(instance); }
        finally { releaseHost?.(); }
    }
}

/**
 * Keep rendering independent of both the document and the device callback.
 * `ready` settles once this and every earlier worker finished its thread start;
 * `done` settles once the worker can no longer enter WASM and its stack was released.
 * @param {string} url
 * @param {WebAssembly.Module} module
 * @param {WebAssembly.Memory} memory
 * @param {{ __wbindgen_thread_destroy(tls: number, stack: number, size: number): void,
 *     audio_producer_failed(slot: number): void }} exports
 * @param {number} slot
 * @returns {{ ready: Promise<void>, done: Promise<void> }}
 */
export function run_audio_producer(url, module, memory, exports, slot) {
    let markStarted;
    let markFailed;
    const start = new Promise((resolve, reject) => {
        markStarted = resolve;
        markFailed = reject;
    });
    const ready = Promise.allSettled([started, start]).then(() => start);
    started = ready.catch(() => {});
    /** @type {AudioThreadAllocation | undefined} */
    let thread;
    const onThread = allocation => { thread = allocation; markStarted(); };
    const release = () => {
        // The borrower has finished. The document-side destroy hook does not
        // acquire the temporary stack lock used by AudioWorklet startup.
        if (thread) exports.__wbindgen_thread_destroy(thread.tls, thread.stack, 0);
        thread = undefined;
    };
    const lifecycle = completion => ({
        ready,
        done: completion.then(() => {
            if (!thread) markFailed(new Error("Audio worker stopped before thread startup"));
            release();
        }, error => {
            release();
            markFailed(error);
            throw error;
        }),
    });
    const reportFailure = error => {
        exports.audio_producer_failed(slot);
        markFailed(error);
        console.error("Audio render worker failed", error);
    };
    const payload = { url, module, memory, slot, runner: import.meta.url };
    if (typeof globalThis.__acaciaAudioProducerHost === "function") {
        return lifecycle(globalThis.__acaciaAudioProducerHost(payload, reportFailure, onThread));
    }
    const source = `
        self.onmessage = async ({ data }) => {
            let error = null;
            try {
                const runner = await import(data.runner);
                await runner.run_audio_thread(data);
            } catch (caught) {
                error = caught instanceof Error ? caught.message : String(caught);
            }
            self.postMessage({ released: true, error });
            self.close();
        };
    `;
    const workerUrl = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    let worker;
    try {
        worker = new Worker(workerUrl, { type: "module", name: "acacia-audio-render" });
    } catch (error) {
        return lifecycle(Promise.reject(error));
    } finally {
        URL.revokeObjectURL(workerUrl);
    }
    return lifecycle(new Promise((resolve, reject) => {
        const finish = () => {
            worker.terminate();
            worker.onmessage = null;
            worker.onerror = null;
            worker.onmessageerror = null;
        };
        worker.onmessage = ({ data }) => {
            if (data?.acaciaAudio === "thread") { onThread(data); return; }
            if (!data || data.released !== true) return;
            finish();
            if (data.error !== null) reject(new Error(data.error));
            else resolve();
        };
        // A fatal worker error is not proof its borrow has ended. Report the
        // failure but retain the producer until the worker acknowledges release.
        worker.onerror = event => reportFailure(new Error(event.message));
        worker.onmessageerror = () => reportFailure(new Error("Audio worker message failed"));
        try {
            worker.postMessage(payload);
        } catch (error) {
            // Nothing was transferred, so this worker cannot borrow the state.
            finish();
            reject(error);
        }
    }));
}
