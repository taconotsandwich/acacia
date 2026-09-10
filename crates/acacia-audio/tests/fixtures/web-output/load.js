export function startLoad(count = 4) {
  const source = `
    self.onmessage = () => {
      const end = performance.now() + 12000;
      while (performance.now() < end) {
        let value = 1;
        for (let i = 0; i < 10000; i++) value = Math.sqrt(value + i);
      }
      self.close();
    };
  `;
  const url = URL.createObjectURL(new Blob([source], {type:'text/javascript'}));
  const workers = [];
  try {
    for (let index = 0; index < count; index++) {
      const worker = new Worker(url, {name:'acacia-audio-load'});
      workers.push(worker);
      worker.postMessage(null);
    }
  } catch (error) {
    workers.forEach(worker => worker.terminate());
    throw error;
  } finally { URL.revokeObjectURL(url); }
  return () => workers.forEach(worker => worker.terminate());
}
