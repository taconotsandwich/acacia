/**
 * Keep rendering independent of both the document and the device callback.
 * @param {string} url
 * @param {WebAssembly.Module} module
 * @param {WebAssembly.Memory} memory
 * @param {number} address
 * @returns {Promise<void>}
 */
export function run_audio_producer(url, module, memory, address) {
    const source = `
        import { initSync, pump_audio_producer } from ${JSON.stringify(url)};
        self.onmessage = ({ data }) => {
            const instance = initSync({ module: data.module, memory: data.memory });
            const finish = () => {
                // This is the final WASM call on this worker. Release its stack
                // and TLS before notifying the document that borrowing ended.
                instance.__wbindgen_thread_destroy();
            };
            // Nested browser timers are clamped. This dedicated worker may
            // block, so use the same bounded 1 ms sleep as the native producer.
            const sleep = new Int32Array(new SharedArrayBuffer(4));
            try {
                while (pump_audio_producer(data.address)) Atomics.wait(sleep, 0, 0, 1);
            } finally {
                finish();
            }
            self.postMessage(null);
            self.close();
        };
    `;
    const workerUrl = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    let worker;
    try {
        worker = new Worker(workerUrl, { type: "module", name: "acacia-audio-render" });
    } finally {
        URL.revokeObjectURL(workerUrl);
    }
    return new Promise((resolve, reject) => {
        const finish = () => {
            worker.terminate();
            worker.onmessage = null;
            worker.onerror = null;
            worker.onmessageerror = null;
        };
        worker.onmessage = () => { finish(); resolve(); };
        worker.onerror = event => { finish(); reject(new Error(event.message)); };
        worker.onmessageerror = () => { finish(); reject(new Error("audio worker message failed")); };
        try {
            worker.postMessage({ module, memory, address });
        } catch (error) {
            finish();
            reject(error);
        }
    });
}
