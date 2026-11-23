// Observe actual Web Audio samples and worklet acknowledgements without adding
// test-only hooks to the runtime or invoking its unsafe callback export.
const NativeWorkletNode = globalThis.AudioWorkletNode;
const connect = AudioNode.prototype.connect;
const worklets = [];
const probes = new WeakMap();

globalThis.AudioWorkletNode = class extends NativeWorkletNode {
  constructor(context, name, options) {
    super(context, name, options);
    if (name === 'acacia-output') {
      const entry = { node: this, messages: [], portClosed: false };
      const close = this.port.close.bind(this.port);
      this.port.close = () => { entry.portClosed = true; close(); };
      worklets.push(entry);
      this.port.addEventListener('message', event => entry.messages.push(event.data));
      this.port.start();
    }
  }
};

AudioNode.prototype.connect = function(destination, ...ports) {
  if (destination === this.context.destination) {
    let probe = probes.get(this.context);
    if (!probe) {
      const splitter = this.context.createChannelSplitter(2);
      const analysers = [this.context.createAnalyser(), this.context.createAnalyser()];
      analysers.forEach((analyser, channel) => {
        analyser.fftSize = 2048;
        connect.call(splitter, analyser, channel);
      });
      probe = { splitter, analysers };
      probes.set(this.context, probe);
    }
    connect.call(this, probe.splitter);
  }
  return connect.call(this, destination, ...ports);
};

globalThis.outputAcceptance = {
  worklets,
  nextWindowFrame(context) {
    const probe = probes.get(context);
    if (!probe) throw new Error("output analyser is not connected");
    return Math.ceil(context.currentTime * context.sampleRate) +
      Math.max(...probe.analysers.map(analyser => analyser.fftSize));
  },
  levels(context) {
    return probes.get(context)?.analysers.map(analyser => {
      const samples = new Float32Array(analyser.fftSize);
      analyser.getFloatTimeDomainData(samples);
      return Math.sqrt(samples.reduce((energy, value) => energy + value * value, 0) / samples.length);
    }) ?? [];
  },
};
