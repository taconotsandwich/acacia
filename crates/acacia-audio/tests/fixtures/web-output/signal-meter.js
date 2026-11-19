class SignalMeter extends AudioWorkletProcessor {
  constructor() {
    super();
    this.frames = 0;
    this.silentFrames = 0;
    this.longestSilence = 0;
    this.silentRun = 0;
    this.discontinuities = 0;
    this.previous = 0;
    this.started = false;
    this.peak = 0;
    this.reportFrames = 0;
    this.crossings = 0;
    this.energy = 0;
  }

  process(inputs, outputs) {
    const samples = inputs[0]?.[0];
    const frames = outputs[0][0].length;
    for (let index = 0; index < frames; index++) {
      const sample = samples?.[index] ?? 0;
      if (this.previous <= 0 && sample > 0) this.crossings++;
      this.energy += sample * sample;
      this.peak = Math.max(this.peak, Math.abs(sample));
      if (Math.abs(sample) > 0.000001) this.started = true;
      if (this.started) {
        this.frames++;
        if (Math.abs(sample) < 0.000001) {
          this.silentRun++;
          if (this.silentRun === 16) this.silentFrames += 16;
          else if (this.silentRun > 16) this.silentFrames++;
          this.longestSilence = Math.max(this.longestSilence, this.silentRun);
        } else this.silentRun = 0;
        // The fixture's 440 Hz sine changes by less than .003 per frame.
        if (Math.abs(sample - this.previous) > 0.015) this.discontinuities++;
      }
      this.previous = sample;
    }
    this.reportFrames += frames;
    if (this.reportFrames >= sampleRate / 10) {
      this.port.postMessage({frames:this.frames, silentFrames:this.silentFrames,
        longestSilence:this.longestSilence, discontinuities:this.discontinuities, peak:this.peak,
        frequency:this.crossings * sampleRate / this.reportFrames,
        rms:Math.sqrt(this.energy / this.reportFrames)});
      this.reportFrames = 0;
      this.crossings = 0;
      this.energy = 0;
      this.peak = 0;
    }
    // Observe real output PCM while keeping the test destination silent.
    return true;
  }
}
registerProcessor('acacia-signal-meter', SignalMeter);
