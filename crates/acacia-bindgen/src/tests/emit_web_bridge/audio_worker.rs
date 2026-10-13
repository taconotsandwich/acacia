#[test]
fn managed_audio_worker_releases_only_after_matching_thread_cleanup() {
    let mut script = emit_web_bridge_js(&ApiModel::default());
    script.push_str(r#"
import assert from 'node:assert/strict';
let worker;
let generation;
let mode = 'normal';
class AudioWorker extends EventTarget {
  sent = [];
  postMessage(data) {
    if (data.acaciaAudio === 'start' && mode === 'clone-error') throw new Error('clone failed');
    this.sent.push(data);
    if (data.acaciaAudio === 'setup') queueMicrotask(() => this.send({ acaciaAudio: 'ready', generation }));
  }
  send(data) { this.dispatchEvent(new MessageEvent('message', { data })); }
}
installAcaciaAudioProducerHost({ _acacia_web_audio_start(current) {
  if (mode === 'refused') return 11;
  generation = current;
  worker = new AudioWorker();
  globalThis.__acaciaAudioAttach(worker, 123, current);
  if (mode === 'native-throw') throw new Error('native startup failed');
  return 0;
}});
const payload = { url: 'https://example.invalid/glue.js', runner: 'runner.js', slot: 2,
  module: {}, memory: new WebAssembly.Memory({ initial: 1, maximum: 1, shared: true }) };
const tick = async () => { await Promise.resolve(); await Promise.resolve(); };
let previousUrl;
for (mode of ['normal', 'clone-error', 'native-throw', 'normal']) {
  let settled = false;
  const failures = [];
  const threads = [];
  const promise = globalThis.__acaciaAudioProducerHost(payload, error => failures.push(error.message), allocation => threads.push(allocation));
  const observed = promise.then(() => { settled = true; }, error => { settled = true; return error; });
  await tick();
  const sent = worker.sent.find(item => item.acaciaAudio === 'start');
  if (mode === 'normal') {
    assert.equal(sent.slot, 2);
    assert.equal(sent.memory, payload.memory);
    assert.notEqual(sent.url, previousUrl);
    previousUrl = sent.url;
    worker.send({ acaciaAudio: 'failure', generation: generation - 1, message: 'stale' });
    assert.deepEqual(failures, []);
    worker.send({ acaciaAudio: 'thread', generation: generation - 1, tls: 9, stack: 99 });
    assert.deepEqual(threads, []);
    worker.send({ acaciaAudio: 'thread', generation, tls: 16, stack: 1024 });
    assert.equal(threads.length, 1);
    assert.equal(threads[0].tls, 16);
  } else {
    assert.equal(sent, undefined);
    assert(worker.sent.some(item => item.acaciaAudio === 'cancel'));
    assert.equal(failures.length, 1);
  }
  worker.send({ cmd: 'cleanupThread', thread: 999 });
  await tick();
  assert.equal(settled, false);
  worker.send({ cmd: 'cleanupThread', thread: 123 });
  const result = await observed;
  assert.equal(settled, true);
  if (mode === 'normal') assert.equal(result, undefined);
  else assert(result instanceof Error);
  const count = failures.length;
  worker.send({ acaciaAudio: 'failure', generation, message: 'late failure' });
  assert.equal(failures.length, count);
}
mode = 'refused';
await assert.rejects(globalThis.__acaciaAudioProducerHost(payload, () => {}), /could not start: 11/);
mode = 'normal';
let settled = false;
const failures = [];
const failed = globalThis.__acaciaAudioProducerHost(payload, error => failures.push(error.message))
  .catch(error => { settled = true; return error; });
await tick();
worker.send({ acaciaAudio: 'failure', generation, message: 'render failed' });
worker.send({ acaciaAudio: 'failure', generation, message: 'duplicate' });
await tick();
assert.deepEqual(failures, ['render failed']);
assert.equal(settled, false);
worker.send({ cmd: 'cleanupThread', thread: 123 });
assert.equal((await failed).message, 'render failed');
"#);
    run_js_module(&script);
}
