
import { waitFor } from "./wait.js";
const NativeContext = globalThis.AudioContext;
if (new URLSearchParams(location.search).has('observeOutput')) await import('./output-observer.js');
if (new URLSearchParams(location.search).has('mainThread')) delete globalThis.AudioWorkletNode;
const contexts = [];
let failContextCreation = false;
globalThis.AudioContext = class extends NativeContext {
  constructor(options) {
    if (failContextCreation) throw new Error('injected recovery constructor failure');
    super(options);
    contexts.push(this);
  }
};
let outputContext;
const { default: init, boot, tick: tickNative, status, start_capture, stop_capture, end_session, request_permission, resume_audio, pause_mixer, watch_devices, refresh_devices, start_output_tone, set_master_volume, switch_output_device, replace_runtime, output_mode, output_mode_pending, set_output_mode, render_manual, input_suspended, check_manual_encoded_stream, capture_reserved_bytes, set_capture_budget } = await import('./pkg/acacia_audio_web_input.js');
await init();
const params = new URLSearchParams(location.search);
const channels = Number(params.get('channels') ?? 1);
const sampleRate = Number(params.get('rate') ?? 0);
const latencyMs = Number(params.get('latency') ?? 500);
const bufferSize = Number(params.get('buffer') ?? 0);
const echo = Number(params.get('echo') ?? 0);
const noise = Number(params.get('noise') ?? 0);
const gain = Number(params.get('gain') ?? 0);
let stopTimer;
let startError = null;
function start(device, manual = false) {
  boot(device, manual);
  outputContext = contexts.at(-1);
  clearTimeout(stopTimer);
  stopTimer = setTimeout(end, 90000);
}
function end() {
  clearTimeout(stopTimer);
  end_session();
}
function resume() {
  const count = contexts.length;
  try { resume_audio(); }
  finally { if (contexts.length > count) outputContext = contexts.at(-1); }
}
start();
const read = () => ({ ...JSON.parse(status()), startError, outputMode: output_mode(), outputModePending: output_mode_pending(), inputSuspended: input_suspended() });
function tick() {
  const count = contexts.length;
  tickNative();
  if (contexts.length > count) outputContext = contexts.at(-1);
}
const render = () => { document.querySelector('#status').textContent = JSON.stringify(read()); };
setInterval(() => { tick(); render(); }, 16);
document.querySelector('#start').addEventListener('click', async () => {
  startError = null;
  try {
    request_permission();
    await waitFor("microphone permission did not complete", () => {
      if (read().permissionError !== null) throw new Error(read().permissionError);
      return read().permission >= 2;
    });
    if (read().permission !== 2) throw new Error('microphone permission denied');
    start_capture(channels, sampleRate, latencyMs, bufferSize, new Uint8Array([echo, noise, gain]),
      params.has('sourceChannel') ? Number(params.get('sourceChannel')) : undefined);
  }
  catch (error) { startError = String(error); }
  render();
});
document.querySelector('#stop').addEventListener('click', () => { stop_capture(); render(); });
document.querySelector('#end').addEventListener('click', () => { end(); render(); });
document.querySelector('#restart').addEventListener('click', () => { start(); render(); });
globalThis.audioAcceptance = {
  read, watchDevices: watch_devices, refreshDevices: refresh_devices,
  suspendOutput: () => outputContext.suspend(), resumeOutput: resume,
  pauseMixer: pause_mixer, startOutputTone: start_output_tone, setMasterVolume: set_master_volume,
  switchOutput: switch_output_device, replaceRuntime: replace_runtime, tick,
  setOutputMode: set_output_mode, renderManual: render_manual,
  checkManualEncodedStream: check_manual_encoded_stream,
  captureReservedBytes: capture_reserved_bytes, setCaptureBudget: set_capture_budget,
  outputContext: () => outputContext, contexts: () => contexts,
  failContextCreation: value => { failContextCreation = value; },
  start, end,
};
