export function startLoad(count = 4) {
  // Worker.terminate() only interrupts a running script after a delay, so
  // the workers poll a shared flag and report back once they have stopped.
  const source = `
    self.onmessage = ({data}) => {
      const stop = new Int32Array(data);
      while (Atomics.load(stop, 0) === 0) {
        let value = 1;
        for (let i = 0; i < 10000; i++) value = Math.sqrt(value + i);
      }
      self.postMessage(null);
      self.close();
    };
  `;
  const stop = new Int32Array(new SharedArrayBuffer(4));
  const url = URL.createObjectURL(new Blob([source], {type:'text/javascript'}));
  const workers = [];
  const stopped = [];
  try {
    for (let index = 0; index < count; index++) {
      const worker = new Worker(url, {name:'acacia-audio-load'});
      workers.push(worker);
      stopped.push(new Promise(resolve => { worker.onmessage = resolve; }));
      worker.postMessage(stop.buffer);
    }
  } catch (error) {
    workers.forEach(worker => worker.terminate());
    throw error;
  } finally { URL.revokeObjectURL(url); }
  return async () => {
    Atomics.store(stop, 0, 1);
    await Promise.all(stopped);
    workers.forEach(worker => worker.terminate());
  };
}
