/**
 * @typedef {{url: string, runner: string, module: WebAssembly.Module,
 * memory: WebAssembly.Memory, slot: number}} AudioProducerPayload
 * @typedef {{_acacia_web_audio_start: (generation: number) => number}} ManagedAudioModule
 */

/** @param {ManagedAudioModule} module */
export function installAcaciaAudioProducerHost(module) {
    if (typeof module._acacia_web_audio_start !== "function") {
        throw new Error("Managed audio worker entry is missing");
    }
    let generation = 0;
    /** @type {Map<number, (worker: Worker, thread: number) => void>} */
    const pending = new Map();
    globalThis.__acaciaAudioAttach = (worker, thread, current) => {
        const attach = pending.get(current);
        if (!attach) throw new Error("Unexpected managed audio worker");
        attach(worker, thread);
    };

    /**
     * @param {AudioProducerPayload} payload
     * @param {(error: Error) => void} reportFailure
     * @param {(allocation: {tls: number, stack: number}) => void} onThread
     * @returns {Promise<void>}
     */
    globalThis.__acaciaAudioProducerHost = (payload, reportFailure, onThread) => {
        if (generation === 0xffffffff) {
            return Promise.reject(new Error("Managed audio worker generation exhausted"));
        }
        const current = ++generation;
        const url = new URL(payload.url);
        url.searchParams.set("acacia_audio_worker", String(current));
        return new Promise((resolve, reject) => {
            /** @type {Error | undefined} */
            let failure;
            const failed = error => {
                if (!failure) {
                    failure = error;
                    reportFailure(error);
                }
            };
            pending.set(current, (worker, thread) => {
                let started = false;
                if (!worker) {
                    failed(new Error("Managed audio worker was not published"));
                    return;
                }
                const request = () => {
                    try {
                        worker.postMessage({ acaciaAudio: "setup", generation: current });
                    } catch (error) {
                        failed(error instanceof Error ? error : new Error(String(error)));
                    }
                };
                const retry = setInterval(request, 10);
                const workerError = event => failed(new Error(event.message || "Managed audio worker failed"));
                const messageError = () => failed(new Error("Managed audio worker message failed"));
                const receive = event => {
                    const data = event.data;
                    if (!data) return;
                    if (data.cmd === "cleanupThread" && data.thread === thread) {
                        clearInterval(retry);
                        worker.removeEventListener("message", receive);
                        worker.removeEventListener("error", workerError);
                        worker.removeEventListener("messageerror", messageError);
                        pending.delete(current);
                        if (failure) reject(failure);
                        else resolve();
                        return;
                    }
                    if (data.generation !== current) return;
                    if (data.acaciaAudio === "thread") {
                        onThread(data);
                    } else if (data.acaciaAudio === "failure") {
                        failed(new Error(String(data.message)));
                    } else if (data.acaciaAudio === "ready" && !started) {
                        started = true;
                        clearInterval(retry);
                        try {
                            if (failure) {
                                worker.postMessage({ acaciaAudio: "cancel", generation: current });
                                return;
                            }
                            worker.postMessage({
                                ...payload, url: url.href,
                                bridge: import.meta.url,
                                acaciaAudio: "start", generation: current,
                            });
                        } catch (error) {
                            failed(error instanceof Error ? error : new Error(String(error)));
                            try {
                                worker.postMessage({ acaciaAudio: "cancel", generation: current });
                            } catch {
                                // Without cleanup acknowledgment the Rust borrower stays retained.
                            }
                        }
                    }
                };
                worker.addEventListener("message", receive);
                worker.addEventListener("error", workerError);
                worker.addEventListener("messageerror", messageError);
                request();
            });
            try {
                const status = module._acacia_web_audio_start(current);
                if (status !== 0) {
                    pending.delete(current);
                    reject(new Error(`Managed audio worker could not start: ${status}`));
                }
            } catch (error) {
                // A thrown native startup call may already have created a
                // worker. Only its cleanup acknowledgment permits reclamation.
                failed(error instanceof Error ? error : new Error(String(error)));
            }
        });
    };
}
