import { startLoad } from "./load.js";


/** @type {AudioContext[]} */
const contexts = [];
/** @type {AudioWorkletNode[]} */
const worklets = [];
/** @type {Set<Worker>} */
const renderWorkers = new Set();
/** The newest render worker; it messages once its wasm thread has started. */
let newestRenderWorker = { started: false };
/** AudioWorklet nodes created before the newest render worker started. */
let workletsBeforeWorkerStart = 0;
const NativeWorker = globalThis.Worker;
const nativeConnect = AudioNode.prototype.connect;
const muteGains = new WeakMap();
AudioNode.prototype.connect = function(destination, ...ports) {
  if (destination instanceof AudioDestinationNode) {
    let gain = muteGains.get(destination);
    if (!gain) {
      gain = destination.context.createGain();
      gain.gain.value = 0;
      nativeConnect.call(gain, destination);
      muteGains.set(destination, gain);
    }
    nativeConnect.call(this, gain, ...ports);
    return destination;
  }
  return nativeConnect.call(this, destination, ...ports);
};
globalThis.Worker = class extends NativeWorker {
  /** @param {string | URL} url @param {WorkerOptions} [options] */
  constructor(url, options) {
    super(url, options);
    if (options?.name !== 'acacia-audio-render') return;
    renderWorkers.add(this);
    const worker = { started: false };
    newestRenderWorker = worker;
    this.addEventListener('message', event => {
      if (event.data?.acaciaAudio === 'thread') worker.started = true;
    });
  }
  terminate() { super.terminate(); renderWorkers.delete(this); }
};
/** @type {Map<BaseAudioContext, {analyser: AnalyserNode, samples: Float32Array}>} */
const meters = new Map();
const signals = new Map();
const pendingNodes = new Map();
let stopLoad = () => {};
let stopTimer;
let measuring = false;
const measurements = [];
/** @param {AudioNode} node */
function meterOutput(node) {
  let meter = meters.get(node.context);
  if (!meter) {
    const analyser = node.context.createAnalyser();
    analyser.fftSize = 2048;
    meter = { analyser, samples: new Float32Array(analyser.fftSize) };
    meters.set(node.context, meter);
  }
  node.connect(meter.analyser);
  const signal = signals.get(node.context);
  if (signal) node.connect(signal.node);
  else {
    const pending = pendingNodes.get(node.context) ?? [];
    pending.push(node);
    pendingNodes.set(node.context, pending);
  }
}
function devicePeak() {
  let peak = 0;
  for (const [context, meter] of meters) {
    if (context.state !== 'running') continue;
    meter.analyser.getFloatTimeDomainData(meter.samples);
    for (const sample of meter.samples) peak = Math.max(peak, Math.abs(sample));
  }
  return peak;
}
const NativeAudioContext = globalThis.AudioContext;
const NativeAudioWorkletNode = globalThis.AudioWorkletNode;
globalThis.AudioContext = class extends NativeAudioContext {
  constructor(options) {
    super(options);
    contexts.push(this);
    this.audioWorklet.addModule('./signal-meter.js').then(() => {
      if (this.state === 'closed') return;
      const node = new NativeAudioWorkletNode(this, 'acacia-signal-meter');
      const signal = {node, stats:null};
      node.port.onmessage = event => { signal.stats = event.data; };
      signals.set(this, signal);
      for (const source of pendingNodes.get(this) ?? []) source.connect(node);
      pendingNodes.delete(this);
      node.connect(this.destination);
    }).catch(error => { if (this.state !== 'closed') console.error(error); });
  }
  createBufferSource() {
    const source = super.createBufferSource();
    meterOutput(source);
    return source;
  }
};
globalThis.AudioWorkletNode = class extends NativeAudioWorkletNode {
  constructor(context, name, options) {
    super(context, name, options);
    if (!newestRenderWorker.started) workletsBeforeWorkerStart += 1;
    worklets.push(this);
    meterOutput(this);
  }
};

const { default: init, boot, tick, status, end_session, delay_producer, observe_producer_drop, start_processing, change_processing } = await import(new URLSearchParams(location.search).has('worklet') ? './pkg-worklet/acacia_audio_web_output.js' : './pkg/acacia_audio_web_output.js');
await init();
function start() {
  boot();
  clearTimeout(stopTimer);
  stopTimer = setTimeout(end, 90000);
}
function end() {
  stopLoad();
  clearTimeout(stopTimer);
  end_session();
}
start();
const read = () => ({
  ...JSON.parse(status()), isolated: crossOriginIsolated,
  contexts: contexts.map(context => ({ state: context.state, time: context.currentTime })),
  worklets: worklets.filter(node => node.context.state !== 'closed').length,
  renderWorkers: renderWorkers.size,
  workletsBeforeWorkerStart,
  devicePeak: devicePeak(),
  visibility: document.visibilityState,
  focused: document.hasFocus(),
  signal: signals.get(contexts.at(-1))?.stats ?? null,
});
const render = () => { document.querySelector('#status').textContent = JSON.stringify(read()); };
setInterval(() => { tick(); render(); }, 16);
let stallResult = null;
document.querySelector('#enable').addEventListener('click', render);
document.querySelector('#overrun').addEventListener('click', delay_producer);
document.querySelector('#suspend').addEventListener('click', async () => {
  await Promise.all(contexts.filter(context => context.state !== 'closed').map(context => context.suspend()));
});
document.querySelector('#resume').addEventListener('click', async () => {
  await Promise.all(contexts.filter(context => context.state !== 'closed').map(context => context.resume()));
});
document.querySelector('#stall').addEventListener('click', () => {
  const before = read();
  const start = performance.now();
  while (performance.now() - start < 500) { /* Deliberately stall only the main thread. */ }
  stallResult = { before, after: read() };
  document.querySelector('#stall-result').textContent = JSON.stringify(stallResult);
});
document.querySelector('#end').addEventListener('click', () => {
  end();
  render();
});
document.querySelector('#restart').addEventListener('click', () => {
  start();
  render();
});
window.addEventListener('pagehide', end);
const wait = milliseconds => new Promise(resolve => setTimeout(resolve, milliseconds));
async function phase(name, milliseconds, stall = false) {
  const before = read();
  const changes = [];
  const changed = () => changes.push({time:performance.now(), visibility:document.visibilityState});
  document.addEventListener('visibilitychange', changed);
  try {
    if (stall) {
      const until = performance.now() + milliseconds;
      while (performance.now() < until) { /* Controlled main-thread stall. */ }
      await wait(250);
    } else await wait(milliseconds);
  } finally { document.removeEventListener('visibilitychange', changed); }
  const after = read();
  measurements.push({name, before, after, visibilityChanges:changes});
  document.querySelector('#measurement').textContent = JSON.stringify({state:'running',measurements});
}
document.querySelector('#measure').addEventListener('click', async () => {
  if (measuring || contexts.at(-1)?.state !== 'running') return;
  measuring = true;
  measurements.length = 0;
  try {
    await wait(250);
    await phase('baseline', 5000);
    stopLoad = startLoad(4);
    await phase('four-workers', 10000);
    await stopLoad();
    await phase('main-thread-stall', 500, true);
    await phase('recovery', 3000);
    document.querySelector('#measurement').textContent = JSON.stringify({state:'complete',measurements});
  } catch(error) {
    document.querySelector('#measurement').textContent = JSON.stringify({state:'error',error:String(error),measurements});
  } finally {
    stopLoad();
    measuring = false;
  }
});
Object.defineProperty(globalThis, 'audioAcceptance', {
  value: { read, observeProducerDrop: observe_producer_drop, getStall: () => stallResult, startProcessing: start_processing, changeProcessing: change_processing },
});
render();
