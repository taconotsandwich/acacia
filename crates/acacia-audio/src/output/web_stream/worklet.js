/**
 * @param {AudioContext} context
 * @param {string} url
 * @param {WebAssembly.Module} module
 * @param {WebAssembly.Memory} memory
 * @param {number} address
 * @param {number} channels
 * @param {Promise<void>} startupReady
 * @param {{__wbindgen_thread_destroy(tls: number, stack: number, size: number): void}} exports
 */
export function open_audio_worklet(context, url, module, memory, address, channels, startupReady, exports) {
    const source = `
        import { initSync, render_audio_device } from ${JSON.stringify(url)};
        registerProcessor("acacia-output", class extends AudioWorkletProcessor {
            constructor(options) {
                super();
                const data = options.processorOptions;
                this.instance = initSync({ module: data.module, memory: data.memory });
                this.memory = data.memory;
                this.samples = new Float32Array(this.memory.buffer);
                this.address = data.address;
                this.port.onmessage = () => {
                    if (this.address === 0) return;
                    this.address = 0;
                    this.port.postMessage("stopped");
                };
                this.port.postMessage({ ready: true, tls: this.instance.__tls_base.value,
                    stack: this.instance.__stack_alloc.value });
            }
            process(_inputs, outputs) {
                if (this.address === 0) return false;
                const output = outputs[0];
                if (!output || output.length === 0) return true;
                const frames = output[0].length;
                const pointer = render_audio_device(this.address, frames);
                if (pointer === 0) {
                    this.port.postMessage("capacity");
                    return false;
                }
                if (this.samples.buffer !== this.memory.buffer) this.samples = new Float32Array(this.memory.buffer);
                for (let channel = 0; channel < output.length; channel++) {
                    for (let frame = 0; frame < frames; frame++) {
                        output[channel][frame] = this.samples[pointer / 4 + frame * output.length + channel];
                    }
                }
                return true;
            }
        });
    `;
    const workletUrl = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    /** @type {AudioWorkletNode | undefined} */
    let node;
    let closing = false;
    let initialized = false;
    let constructorFailed = false;
    /** @type {{tls: number, stack: number} | undefined} */
    let thread;
    /** @type {() => void} */
    let acknowledgeStop;
    const stopped = new Promise(resolve => { acknowledgeStop = resolve; });
    /** @type {() => void} */
    let announceReady;
    /** @type {(reason: unknown) => void} */
    let rejectReady;
    const processorReady = new Promise((resolve, reject) => { announceReady = resolve; rejectReady = reject; });
    // Closing during addModule can cancel readiness before setup awaits it.
    processorReady.catch(() => undefined);
    /** @type {() => void} */
    let complete;
    /** @type {(reason: unknown) => void} */
    let fail;
    const completed = new Promise((resolve, reject) => { complete = resolve; fail = reject; });
    const setup = (async () => {
        try {
            // initSync may take the shared temporary stack lock. Worklets
            // cannot block on it, so finish render-worker startup first.
            await startupReady;
            if (closing) return;
            await context.audioWorklet.addModule(workletUrl);
            if (closing) return;
            node = new AudioWorkletNode(context, "acacia-output", {
                numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [channels],
                processorOptions: { module, memory, address },
            });
            node.port.onmessage = ({ data }) => {
                if (data?.ready === true) { thread = data; initialized = true; announceReady(); }
                else if (data === "stopped") acknowledgeStop();
                else if (data === "capacity") finish(new Error("audio callback exceeded prepared capacity"));
            };
            node.onprocessorerror = () => {
                constructorFailed = !initialized;
                if (constructorFailed) acknowledgeStop();
                finish(new Error("audio worklet processor failed"));
            };
            await processorReady;
            if (!closing) node.connect(context.destination);
        } finally {
            URL.revokeObjectURL(workletUrl);
        }
    })();
    async function waitForStop() {
        // A closed context has already stopped its rendering thread. It may
        // discard worklet messages, including our stop acknowledgement.
        if (context.state === "closed") return;
        /** @type {() => void} */
        let acknowledgeClose;
        const closed = new Promise(resolve => { acknowledgeClose = resolve; });
        const onStateChange = () => {
            if (context.state === "closed") acknowledgeClose();
        };
        context.addEventListener("statechange", onStateChange);
        try {
            await Promise.race([stopped, closed]);
        } finally {
            context.removeEventListener("statechange", onStateChange);
        }
    }
    /** @param {unknown} [error] */
    function finish(error) {
        if (closing) return;
        closing = true;
        rejectReady(error ?? new Error("audio worklet closed"));
        (async () => {
            await setup.catch(() => undefined);
            if (node) {
                node.port.postMessage("stop");
                // Once initialized, the port remains usable even after a
                // process exception. Wait for its last callback in that case
                // too. A failed constructor never borrowed the PCM callback.
                if (!constructorFailed) await waitForStop();
                node.disconnect();
                node.port.close();
                node.onprocessorerror = null;
            }
            if (context.state !== "closed") await context.close();
            if (thread) {
                exports.__wbindgen_thread_destroy(thread.tls, thread.stack, 0);
                thread = undefined;
            }
        })().then(() => error === undefined ? complete() : fail(error), fail);
    }
    setup.catch(finish);
    return { ready: setup, completed, close: () => finish() };
}
