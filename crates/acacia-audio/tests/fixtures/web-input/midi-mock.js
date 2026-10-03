// Deterministic browser boundary: actual compiled Rust receives these events
// and promises. No physical MIDI devices or permission prompts are accessed.
export function deferred() {
  /** @type {(value: unknown) => void} */
  let resolve = () => {};
  /** @type {(reason: unknown) => void} */
  let reject = () => {};
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

export class Port extends EventTarget {
  constructor(id) {
    super();
    this.id = id;
    this.name = id;
    this.state = "connected";
    this.connection = "closed";
    this.openings = [];
    this.closings = [];
    this.messages = [];
    this.holdClose = false;
    this.failSend = false;
    this.listeners = new Map();
  }
  addEventListener(type, listener, options) {
    super.addEventListener(type, listener, options);
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(listener);
  }
  removeEventListener(type, listener, options) {
    super.removeEventListener(type, listener, options);
    this.listeners.get(type)?.delete(listener);
  }
  open() {
    const operation = deferred();
    this.openings.push(operation);
    return operation.promise.then(() => { this.connection = "open"; return this; });
  }
  close() {
    const operation = deferred();
    this.closings.push(operation);
    if (!this.holdClose) operation.resolve(this);
    return operation.promise.then(() => { this.connection = "closed"; return this; });
  }
  send(bytes) {
    if (this.failSend || this.state !== "connected" || this.connection !== "open") {
      throw new DOMException("injected send failure", "InvalidStateError");
    }
    this.messages.push(Array.from(bytes));
  }
  receive(bytes, timestamp = 12.5) {
    const event = new Event("midimessage");
    Object.defineProperties(event, {
      data: { value: new Uint8Array(bytes) }, timeStamp: { value: timestamp },
    });
    this.dispatchEvent(event);
  }
  disconnect() {
    this.state = "disconnected";
    this.connection = "pending";
    this.dispatchEvent(new Event("statechange"));
  }
}

class Access {
  constructor(inputs, outputs, sysex) {
    this.inputs = inputs;
    this.outputs = outputs;
    this.sysexEnabled = sysex;
  }
}

export function install() {
  const input = new Port("in");
  const output = new Port("out");
  const gone = new Port("gone");
  gone.state = "disconnected";
  const inputs = new Map([["in", input], ["gone", gone]]);
  const outputs = new Map([["out", output]]);
  const requests = [];
  globalThis.MIDIPort = Port;
  globalThis.MIDIAccess = Access;
  Object.defineProperty(navigator, "requestMIDIAccess", {
    configurable: true,
    value(options) {
      const request = deferred();
      requests.push({ ...request, sysex: options.sysex,
        grant: () => request.resolve(new Access(inputs, outputs, options.sysex)) });
      return request.promise;
    },
  });
  return { input, output, inputs, outputs, requests };
}
