/**
 * @typedef {{wasmMemory: WebAssembly.Memory} & Record<string, unknown>} AudioProcessorModule
 * @param {WebAssembly.Memory} rustMemory
 * @param {AudioProcessorModule} module
 */
export function installAcaciaAudioProcessorHost(rustMemory, module) {
    for (const name of ["context_bytes", "context_copy", "context_free", "instance_bytes", "create", "destroy", "process", "reset", "frames", "parameter", "direction"]) {
        if (typeof module[`_acacia_web_processor_${name}`] !== "function") {
            throw new Error(`Managed audio processor entry is missing: ${name}`);
        }
    }
    const memory = createAcaciaAudioMemoryBridge(rustMemory, module.wasmMemory);
    globalThis.__acaciaAudioMemory = memory;
    globalThis.__acaciaAudioProcessors = module;
    return () => {
        if (globalThis.__acaciaAudioProcessors === module) delete globalThis.__acaciaAudioProcessors;
        if (globalThis.__acaciaAudioMemory === memory) delete globalThis.__acaciaAudioMemory;
    };
}

function registerAudioProcessor(bridge, spec, getHeap, args) {
    const heap = getHeap();
    const view = new DataView(heap.buffer, heap.byteOffset, heap.byteLength);
    const [name, length, descriptor, output] = args.map(Number);
    const copies = globalThis.__acaciaAudioMemory;
    if (!copies) throw new Error("Managed audio processor host is not installed");
    const range = (pointer, bytes) => {
        if (!Number.isSafeInteger(pointer) || pointer <= 0 || !Number.isSafeInteger(bytes) || bytes < 0 || pointer > heap.length || bytes > heap.length - pointer) {
            throw new Error("Invalid managed audio processor memory");
        }
    };
    if (!Number.isInteger(length) || length < 1 || length > 256) throw new Error("Invalid audio processor name length");
    range(name, length);
    range(descriptor, spec.size);
    range(output, 8);
    const entry = bridge.rust[spec.kind === "effect" ? "register_web_audio_effect" : "register_web_audio_spatializer"];
    if (typeof entry !== "function") throw new Error("Rust audio processor adapter is missing");
    const allocations = [];
    const allocate = (bytes, align) => {
        const pointer = bridge.rustMalloc(bytes, align);
        allocations.push({ ptr: pointer, size: bytes, align });
        return pointer;
    };
    try {
        const rustName = allocate(length, 1);
        bridge.rustHeap().set(heap.subarray(name, name + length), rustName);
        const rustOutput = allocate(8, 8);
        let result;
        if (spec.kind === "effect") {
            const count = view.getUint32(descriptor + spec.count, true);
            if (count > 64) throw new Error("Too many audio processor parameters");
            const parameters = view.getUint32(descriptor + spec.parameters, true);
            let copied = 0;
            if (count !== 0) {
                const bytes = count * spec.parameterSize;
                range(parameters, bytes);
                for (let index = 0; index < count; index++) {
                    const current = parameters + index * spec.parameterSize;
                    if (view.getUint32(current + spec.nameLength, true) > 256 || view.getUint32(current + spec.dataLength, true) > 65536) {
                        throw new Error("Audio processor metadata exceeds its limits");
                    }
                }
                copied = allocate(bytes, spec.parameterAlign);
                bridge.rustHeap().set(heap.subarray(parameters, parameters + bytes), copied);
                copyBorrowedTree(bridge, "audio processor parameters", spec.borrows, parameters, copied, count, spec.parameterSize, heap, allocations);
            }
            result = entry(rustName, length, copied, count, descriptor + spec.common, rustOutput);
        } else {
            const direction = view.getUint32(descriptor + spec.direction, true);
            result = entry(rustName, length, descriptor + spec.common, direction, rustOutput);
        }
        // Registration has transferred context ownership on success. Copy its
        // result without allocating a view or retaining a detached heap buffer.
        if (result === 0) copies.toManaged(output, rustOutput, 8);
        return result;
    } finally {
        for (const item of allocations.reverse()) bridge.rustFree(item.ptr, item.size, item.align);
    }
}
