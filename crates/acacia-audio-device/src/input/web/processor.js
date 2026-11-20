class AcaciaCapture extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const { channels, chunkFrames, bufferCount, sourceChannel = null } = options.processorOptions;
    this.channels = channels;
    this.sourceChannel = sourceChannel;
    this.chunkFrames = chunkFrames;
    this.bufferCount = bufferCount;
    this.free = Array.from({ length: bufferCount }, () => new Float32Array(chunkFrames * channels));
    this.block = null;
    this.filled = 0;
    this.droppedFrames = 0;
    this.running = true;
    this.epoch = 0;
    this.port.onmessage = (event) => {
      if (event.data === 'stop') {
        this.running = false;
        this.block = null;
        this.free.length = 0;
        this.port.onmessage = null;
        this.port.close();
      }
      else if (event.data instanceof Float32Array) {
        if (event.data.length === chunkFrames * channels && this.free.length < bufferCount) {
          this.free.push(event.data);
        }
      } else if (typeof event.data === 'number') {
        this.epoch = event.data;
        this.filled = 0;
        this.droppedFrames = 0;
      }
    };
  }

  process(inputs) {
    if (!this.running) return false;
    const input = inputs[0];
    if (!input || input.length === 0) return true;
    if (this.sourceChannel !== null && this.sourceChannel >= input.length) {
      throw new Error('Selected capture channel is unavailable');
    }
    const channels = this.channels;
    const frames = input[0].length;
    for (let frame = 0; frame < frames; frame++) {
      if (this.block === null) this.block = this.free.pop() ?? null;
      if (this.block === null) {
        this.droppedFrames += frames - frame;
        break;
      }
      if (this.filled === 0) this.startFrame = currentFrame + frame;
      const base = this.filled * channels;
      for (let channel = 0; channel < channels; channel++) {
        this.block[base + channel] = input[this.sourceChannel ?? Math.min(channel, input.length - 1)][frame];
      }
      if (++this.filled === this.chunkFrames) {
        this.port.postMessage({
          block: this.block,
          time: this.startFrame / sampleRate,
          epoch: this.epoch,
          droppedFrames: this.droppedFrames,
        }, [this.block.buffer]);
        this.block = null;
        this.filled = 0;
        this.droppedFrames = 0;
      }
    }
    return true;
  }
}

registerProcessor('acacia-capture', AcaciaCapture);
