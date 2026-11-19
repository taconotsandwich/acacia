import assert from "node:assert/strict";
import { Browser, number } from "./browser.ts";

export async function retiredWorkerFailure(browser: Browser): Promise<void> {
  const api = "globalThis.audioAcceptance";
  await browser.evaluate(`(() => {
    const NativeWorker = globalThis.Worker;
    globalThis.retiredProducerFinished = false;
    globalThis.retiredProducerFailure = null;
    globalThis.releaseRetiredProducer = null;
    globalThis.Worker = class extends NativeWorker {
      constructor(url, options) {
        super(url, options);
        globalThis.Worker = NativeWorker;
      }
      // Defer the bridge's settlement until its borrower has really finished
      // and a new runtime owns the output. Never free a running producer.
      set onmessage(callback) {
        super.onmessage = callback && (event => {
          if (event.data?.released === true) {
            globalThis.retiredProducerFinished = true;
            globalThis.releaseRetiredProducer = () => callback.call(this, event);
          } else callback.call(this, event);
        });
      }
      set onerror(callback) { if (callback) globalThis.retiredProducerFailure = callback; }
    };
    ${api}.start(); ${api}.resumeOutput();
  })()`);
  await browser.waitFor(`${api}.read().clockSamples > 2048`);
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor("globalThis.retiredProducerFinished");
  await browser.evaluate(`${api}.start(); ${api}.resumeOutput()`);
  await browser.waitFor(`${api}.read().clockSamples > 2048`);
  const before = await browser.read();
  await browser.evaluate("globalThis.retiredProducerFailure(new ErrorEvent('error', { message: 'injected late producer failure' }))");
  await browser.waitFor(`${api}.read().clockSamples > ${number(before.clockSamples)}`);
  const after = await browser.read();
  assert.equal(after.outputHasError, false);
  assert.equal(after.outputFailed, 0);
  assert.equal(after.outputError, null);
  assert.equal(after.sessionState, 0);
  await browser.evaluate("globalThis.releaseRetiredProducer()");
  await browser.evaluate(`${api}.end()`);
  await browser.waitFor(`${api}.contexts().every(context => context.state === 'closed')`);
}
