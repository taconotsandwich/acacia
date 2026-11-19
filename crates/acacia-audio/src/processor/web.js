// Explicit forwarding avoids catch glue that could create argument arrays or
// closures on every render callback. The managed SDK thunks report failures as
// status bytes; an unexpected host exception follows the same fault path.
export function context_bytes() {
    return globalThis.__acaciaAudioProcessors._acacia_web_processor_context_bytes();
}
export function context_copy(descriptor, direction, capacity, role) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_context_copy(descriptor, direction, capacity, role); }
    catch { return 0; }
}
export function context_free(context, accepted) {
    try {
        globalThis.__acaciaAudioProcessors._acacia_web_processor_context_free(context, accepted);
        return true;
    } catch { return false; }
}
export function instance_bytes(frames, channels, capacity) {
    return globalThis.__acaciaAudioProcessors._acacia_web_processor_instance_bytes(frames, channels, capacity);
}
export function create(context, frames, channels, rate) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_create(context, frames, channels, rate); }
    catch { return 0; }
}
export function destroy(instance) {
    try {
        globalThis.__acaciaAudioProcessors._acacia_web_processor_destroy(instance);
        return true;
    } catch { return false; }
}
export function process(instance, samples, frames) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_process(instance, samples, frames); }
    catch { return 0; }
}
export function reset(instance) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_reset(instance); }
    catch { return 0; }
}
export function frames(instance, tail, output) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_frames(instance, tail, output); }
    catch { return 0; }
}
export function parameter(instance, index, value) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_parameter(instance, index, value); }
    catch { return 0; }
}
export function direction(instance, azimuth, elevation) {
    try { return globalThis.__acaciaAudioProcessors._acacia_web_processor_direction(instance, azimuth, elevation); }
    catch { return 0; }
}
