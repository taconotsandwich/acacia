// Times the frames of the game on the page. A frame is every animation
// callback of one display refresh, each with the microtasks it queues: the
// game's event loop runs its frame in either.
(() => {
  const WARM_UP_FRAMES = 240;
  const MEASURED_FRAMES = 240;

  const state = {
    costs: [],
    intervals: [],
    idleFrames: 0,
    submitsOutsideFrames: 0,
    covered: null,
    error: null,
  };
  globalThis.webFrame = state;

  let frame = null;
  let running = null;
  let drawnFrames = 0;

  // The canvas is copied by the game's own device. Only after the last timed
  // frame is it given the usage that needs, so no measured frame pays for it.
  let surface = null;
  let readable = false;
  let read = false;
  const configure = GPUCanvasContext.prototype.configure;
  GPUCanvasContext.prototype.configure = function (configuration) {
    surface = { context: this, configuration };
    return configure.call(this, configuration);
  };
  const submit = GPUQueue.prototype.submit;

  const makeReadable = () => {
    const { context, configuration } = surface;
    const usage = configuration.usage ?? GPUTextureUsage.RENDER_ATTACHMENT;
    configure.call(context, { ...configuration, usage: usage | GPUTextureUsage.COPY_SRC });
    readable = true;
  };

  // The part of the picture that differs from its first pixel, the background.
  const covered = async () => {
    const { device, format } = surface.configuration;
    if (!["bgra8unorm", "rgba8unorm"].includes(format)) {
      throw new Error(`the canvas has the format ${format}`);
    }
    const texture = surface.context.getCurrentTexture();
    const { width, height } = texture;
    const bytesPerRow = Math.ceil((width * 4) / 256) * 256;
    const buffer = device.createBuffer({
      size: bytesPerRow * height,
      usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
    });
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer({ texture }, { buffer, bytesPerRow }, [width, height]);
    submit.call(device.queue, [encoder.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);
    const pixels = new Uint8Array(buffer.getMappedRange());
    let different = 0;
    for (let y = 0; y < height; y += 1) {
      for (let x = 0; x < width; x += 1) {
        const at = y * bytesPerRow + x * 4;
        if ([0, 1, 2].some((channel) => Math.abs(pixels[at + channel] - pixels[channel]) > 16)) {
          different += 1;
        }
      }
    }
    return different / (width * height);
  };

  // Runs in the task that drew a frame, while its picture is on the canvas.
  const drawn = () => {
    if (state.costs.length < MEASURED_FRAMES || read) {
      return;
    }
    if (!readable) {
      makeReadable();
      return;
    }
    read = true;
    covered().then(
      (part) => {
        state.covered = part;
      },
      (error) => {
        state.error = String(error);
      },
    );
  };

  const finish = (ended, next) => {
    if (ended.submits > 0) {
      drawnFrames += 1;
    }
    if (drawnFrames <= WARM_UP_FRAMES || state.costs.length === MEASURED_FRAMES) {
      return;
    }
    if (ended.submits === 0) {
      state.idleFrames += 1;
    }
    state.costs.push(ended.cost);
    state.intervals.push(next - ended.time);
  };

  const request = globalThis.requestAnimationFrame.bind(globalThis);
  globalThis.requestAnimationFrame = (callback) =>
    request((time) => {
      if (frame?.time !== time) {
        if (frame) {
          finish(frame, time);
        }
        frame = { time, cost: 0, submits: 0 };
      }
      const current = frame;
      running = current;
      const start = performance.now();
      try {
        callback(time);
      } finally {
        queueMicrotask(() => {
          current.cost += performance.now() - start;
          running = null;
          if (current.submits > 0) {
            drawn();
          }
        });
      }
    });

  GPUQueue.prototype.submit = function (commands) {
    if (running) {
      running.submits += 1;
    } else if (state.costs.length > 0 && state.costs.length < MEASURED_FRAMES) {
      state.submitsOutsideFrames += 1;
    }
    return submit.call(this, commands);
  };
})();
