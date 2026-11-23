import { waitFor, nextTask } from "./wait.js";
import * as wasm from "./pkg/acacia_audio_web_input.js";
import { install, Port } from "./midi-mock.js";
import { runMidiBudgets } from "./midi-budget-tests.js";



function equal(actual, expected) {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    throw new Error(`expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
  }
}
function refuses(call, fragment) {
  try { call(); } catch (error) {
    if (String(error).includes(fragment)) return;
    throw error;
  }
  throw new Error(`expected rejection containing ${fragment}`);
}

const access = () => JSON.parse(wasm.midi_access());

export async function run() {
  Object.defineProperty(navigator, "requestMIDIAccess", { configurable: true, value: undefined });
  equal(access().state, "Unsupported");
  refuses(() => wasm.midi_request(false), "unavailable");
  const mock = install();
  equal(access().state, "Undetermined");
  refuses(() => wasm.midi_ports(true), "request_access");
  equal(mock.requests.length, 0);
  wasm.midi_request(false);
  wasm.midi_request(false);
  refuses(() => wasm.midi_request(true), "pending");
  equal(access().state, "Pending");
  equal(mock.requests.length, 1);
  mock.requests[0].reject(new DOMException("injected denial", "NotAllowedError"));
  await waitFor("MIDI callback did not complete", () => access().state === "Denied");
  refuses(() => wasm.midi_ports(true), "injected denial");
  wasm.midi_request(false);
  mock.requests[1].grant();
  await waitFor("MIDI callback did not complete", () => access().state === "Granted");
  equal(access().sysex, false);
  equal(JSON.parse(wasm.midi_ports(true)), ["in"]);
  equal(JSON.parse(wasm.midi_ports(false)), ["out"]);
  wasm.midi_request(true);
  mock.requests[2].reject(new DOMException("sysex denied", "NotAllowedError"));
  await waitFor("MIDI callback did not complete", () => access().state === "Granted");
  equal(access().sysex, false);
  equal(access().error.includes("sysex denied"), true);
  equal(JSON.parse(wasm.midi_ports(true)), ["in"]);
  wasm.midi_request(true);
  mock.requests[3].grant();
  await waitFor("MIDI callback did not complete", () => access().sysex);

  const probe = new wasm.MidiProbe();
  const input = index => JSON.parse(probe.input_status(index));
  const output = index => JSON.parse(probe.output_status(index));
  try {
    refuses(() => probe.input("missing"), "missing");
    const first = probe.input("in"), second = probe.input("in");
    equal(input(first).connected, false);
    await waitFor("MIDI callback did not complete", () => mock.input.openings.length === 1);
    mock.input.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => input(first).connected && input(second).connected);
    probe.pause(true);
    mock.input.receive([0x90, 60, 100]);
    mock.input.receive([0xf8]);
    mock.input.receive([0x80, 60, 0]);
    equal(input(first).dropped, 1);
    equal(input(second).buffered, 2);
    refuses(() => probe.read(first, 2), "too short");
    equal(JSON.parse(probe.read(first, 16)), { bytes: [0x90, 60, 100], sample: 100, timestamp: 12500, paused: true });
    probe.close_input(first);
    equal(mock.input.closings.length, 0);
    equal(JSON.parse(probe.read(first, 16)).bytes, [0xf8]);
    equal(probe.read(first, 16), "null");
    probe.read(second, 16); probe.read(second, 16);
    mock.input.receive([0xf0, 1, 2, 0xf7]);
    equal(JSON.parse(probe.read(second, 16)).bytes, [0xf0, 1, 2, 0xf7]);

    const out = probe.output("out"), other = probe.output("out");
    equal(output(out).connected, false);
    await waitFor("MIDI callback did not complete", () => mock.output.openings.length === 1);
    const cancelled = probe.schedule(out, 100n, [0x90, 1, 100]);
    probe.schedule(out, 100n, [0x90, 2, 100]);
    probe.schedule(out, 101n, [0x90, 3, 100]);
    equal(probe.cancel(out, cancelled), true);
    mock.output.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => output(out).connected);
    equal(mock.output.messages, []);
    probe.pause(false);
    await waitFor("MIDI callback did not complete", () => output(out).sent === 1);
    equal(mock.output.messages, [[0x90, 2, 100]]);
    probe.advance(1n);
    await waitFor("MIDI callback did not complete", () => output(out).sent === 2);
    equal(mock.output.messages, [[0x90, 2, 100], [0x90, 3, 100]]);
    probe.close_output(out);
    equal(mock.output.closings.length, 0);
    probe.schedule(other, 100n, [0xf8]);
    await waitFor("MIDI callback did not complete", () => output(other).sent === 1);
    equal(output(other).late, 1);

    // State-change listeners must retain a terminal failure even when the
    // device reconnects before the next status read or output timer tick.
    mock.input.disconnect(); mock.input.state = "connected";
    equal(input(second).closed, true);
    mock.input.receive([0xf8]);
    equal(probe.read(second, 16), "null");
    probe.close_input(second);
    equal(mock.input.listeners.get("midimessage").size, 0);
    await waitFor("MIDI callback did not complete", () => mock.input.closings.length === 1);

    mock.output.failSend = true;
    probe.schedule(other, 101n, [0x90, 4, 100]);
    probe.schedule(other, 101n, [0x90, 5, 100]);
    await waitFor("MIDI callback did not complete", () => output(other).closed);
    equal(output(other).failed, 1);
    equal(output(other).cancelled, 1);
    refuses(() => probe.schedule(other, 101n, [0xf8]), "closed");
    await waitFor("MIDI callback did not complete", () => mock.output.closings.length === 1);

    // Closing during open must release the eventual connection and callbacks.
    const pending = new Port("pending"); mock.inputs.set("pending", pending);
    const early = probe.input("pending");
    await waitFor("MIDI callback did not complete", () => pending.openings.length === 1);
    probe.close_input(early);
    equal(pending.listeners.get("midimessage").size, 0);
    pending.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => pending.closings.length === 1);
    equal(pending.listeners.get("statechange").size, 0);

    // A new handle waits for the previous close before opening the same port.
    pending.holdClose = true;
    const reopened = probe.input("pending");
    await waitFor("MIDI callback did not complete", () => pending.openings.length === 2);
    pending.openings[1].resolve();
    await waitFor("MIDI callback did not complete", () => input(reopened).connected);
    probe.close_input(reopened);
    equal(pending.closings.length, 2);
    const duringClose = probe.input("pending");
    await nextTask();
    equal(pending.openings.length, 2);
    pending.closings[1].resolve();
    await waitFor("MIDI callback did not complete", () => pending.openings.length === 3);
    pending.openings[2].reject(new DOMException("open failed", "InvalidStateError"));
    await waitFor("MIDI callback did not complete", () => input(duringClose).closed);
    equal(input(duringClose).error.includes("open failed"), true);
    pending.holdClose = false;
    probe.close_input(duringClose);
    await waitFor("MIDI callback did not complete", () => pending.closings.length === 3);

    const failed = new Port("failed"); mock.outputs.set("failed", failed);
    const failedOutput = probe.output("failed");
    probe.schedule(failedOutput, 101n, [0xf8]);
    await waitFor("MIDI callback did not complete", () => failed.openings.length === 1);
    failed.openings[0].reject(new DOMException("output open failed", "InvalidStateError"));
    await waitFor("MIDI callback did not complete", () => output(failedOutput).closed);
    equal(output(failedOutput).cancelled, 1);
    equal(output(failedOutput).failed, 1);
    equal(failed.messages, []);
    equal(failed.listeners.get("statechange").size, 0);
    const retired = new Port("retired"); mock.outputs.set("retired", retired);
    const retiredOutput = probe.output("retired");
    probe.schedule(retiredOutput, 101n, [0xf8]);
    await waitFor("MIDI callback did not complete", () => retired.openings.length === 1);
    equal(probe.retire(), true);
    await waitFor("MIDI callback did not complete", () => output(retiredOutput).closed);
    equal(output(retiredOutput).cancelled, 1);
    equal(output(retiredOutput).error.includes("retired"), true);
    retired.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => retired.closings.length === 1);
    equal(retired.messages, []);
    const ownedInput = new Port("world-input"), ownedOutput = new Port("world-output");
    mock.inputs.set(ownedInput.id, ownedInput); mock.outputs.set(ownedOutput.id, ownedOutput);
    const owned = new wasm.MidiProbe();
    owned.input(ownedInput.id); owned.output(ownedOutput.id);
    await waitFor("MIDI callback did not complete", () => ownedInput.openings.length === 1 && ownedOutput.openings.length === 1);
    owned.free();
    equal(ownedInput.listeners.get("midimessage").size, 0);
    ownedInput.openings[0].resolve(); ownedOutput.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => ownedInput.closings.length === 1 && ownedOutput.closings.length === 1);
    equal(ownedInput.listeners.get("statechange").size, 0);
    equal(ownedOutput.listeners.get("statechange").size, 0);
    const readyWorld = new wasm.MidiProbe();
    const readyInput = readyWorld.input(ownedInput.id), readyOutput = readyWorld.output(ownedOutput.id);
    await waitFor("MIDI callback did not complete", () => ownedInput.openings.length === 2 && ownedOutput.openings.length === 2);
    ownedInput.openings[1].resolve(); ownedOutput.openings[1].resolve();
    await waitFor("MIDI callback did not complete", () => JSON.parse(readyWorld.input_status(readyInput)).connected && JSON.parse(readyWorld.output_status(readyOutput)).connected);
    readyWorld.free();
    await waitFor("MIDI callback did not complete", () => ownedInput.closings.length === 2 && ownedOutput.closings.length === 2);
    equal(ownedInput.listeners.get("midimessage").size, 0);
    const budgets = await runMidiBudgets(mock);
    return { result: "passed", budgets, permissionRequests: mock.requests.length, sent: mock.output.messages, scenarios: ["permission", "shared input", "bounded reads", "clock scheduling", "shared output", "disconnect", "send failure", "close during open", "reopen during close", "open failures", "runtime retirement while opening", "world drop while opening", "world drop while connected"] };
  } finally { probe.free(); }
}
