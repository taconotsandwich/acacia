const { default: init, boot, tick, status, start_capture, stop_capture, end_session } = await import('./pkg/acacia_audio_web_input.js');
await init();
const params = new URLSearchParams(location.search);
const channels = Number(params.get('channels') ?? 1);
const sampleRate = Number(params.get('rate') ?? 0);
const latencyMs = Number(params.get('latency') ?? 500);
const bufferSize = Number(params.get('buffer') ?? 0);
let stopTimer;
let startError = null;
function start() {
  boot();
  clearTimeout(stopTimer);
  stopTimer = setTimeout(end, 90000);
}
function end() {
  clearTimeout(stopTimer);
  end_session();
}
start();
const read = () => ({ ...JSON.parse(status()), startError });
const render = () => { document.querySelector('#status').textContent = JSON.stringify(read()); };
setInterval(() => { tick(); render(); }, 16);
document.querySelector('#start').addEventListener('click', () => {
  startError = null;
  try { start_capture(channels, sampleRate, latencyMs, bufferSize); }
  catch (error) { startError = String(error); }
  render();
});
document.querySelector('#stop').addEventListener('click', () => { stop_capture(); render(); });
document.querySelector('#end').addEventListener('click', () => { end(); render(); });
document.querySelector('#restart').addEventListener('click', () => { start(); render(); });
globalThis.audioAcceptance = { read };
