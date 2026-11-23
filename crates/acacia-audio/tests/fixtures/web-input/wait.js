export const PATIENCE_MS = 20_000;

export async function waitFor(what, condition, patience = PATIENCE_MS) {
  const deadline = performance.now() + patience;
  for (;;) {
    const value = await condition();
    if (value) return value;
    if (performance.now() >= deadline) throw new Error(what);
    await new Promise(resolve => setTimeout(resolve, 1));
  }
}

export function nextTask(patience = PATIENCE_MS) {
  return new Promise((resolve, reject) => {
    const channel = new MessageChannel();
    const timer = setTimeout(() => {
      channel.port1.close(); channel.port2.close();
      reject(new Error("completion task did not run"));
    }, patience);
    channel.port1.onmessage = () => {
      clearTimeout(timer);
      channel.port1.close(); channel.port2.close(); resolve();
    };
    channel.port2.postMessage(null);
  });
}
