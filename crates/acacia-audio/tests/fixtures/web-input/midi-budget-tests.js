import { waitFor } from "./wait.js";
import * as wasm from "./pkg/acacia_audio_web_input.js";
import { Port } from "./midi-mock.js";



function equal(actual, expected) {
  if (actual !== expected) throw new Error(`expected ${expected}, got ${actual}`);
}
function check(condition, message) {
  if (!condition) throw new Error(message);
}

export async function runMidiBudgets(mock) {
  const first = new wasm.MidiProbe();
  const second = new wasm.MidiProbe();
  try {
    const firstBase = first.reserved_bytes();
    const secondBase = second.reserved_bytes();
    const port = new Port("budget-shared");
    port.holdClose = true;
    mock.inputs.set(port.id, port);
    const one = first.input(port.id);
    const two = second.input(port.id);
    await waitFor("MIDI callback did not complete", () => port.openings.length === 1);
    port.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => JSON.parse(first.input_status(one)).connected);
    port.receive([0xf8]);
    first.read(one, 16); second.read(two, 16);
    const message = [0xf0, ...new Array(4096).fill(1), 0xf7, 0x90, 60, 100];
    first.limit_bytes(first.reserved_bytes());
    second.limit_bytes(second.reserved_bytes());
    wasm.begin_midi_allocations();
    port.receive(message);
    equal(wasm.end_midi_allocations(), 0n);
    equal(JSON.parse(first.input_status(one)).oversized, 1);
    equal(JSON.parse(second.input_status(two)).oversized, 1);
    equal(JSON.stringify(JSON.parse(first.read(one, 16)).bytes), "[144,60,100]");
    equal(JSON.stringify(JSON.parse(second.read(two, 16)).bytes), "[144,60,100]");
    first.release_input(one);
    equal(port.closings.length, 0);
    check(first.reserved_bytes() > firstBase, "first owner must retain the shared port budget");
    second.release_input(two);
    await waitFor("MIDI callback did not complete", () => port.closings.length === 1);
    equal(second.reserved_bytes(), secondBase);
    check(first.reserved_bytes() > firstBase, "close promise must retain its owner budget");
    port.closings[0].resolve();
    await waitFor("MIDI callback did not complete", () => first.reserved_bytes() === firstBase);
    first.limit_bytes(0xffffffffffffffffn);

    const pending = new Port("budget-pending");
    pending.holdClose = true;
    mock.inputs.set(pending.id, pending);
    const early = first.input(pending.id);
    await waitFor("MIDI callback did not complete", () => pending.openings.length === 1);
    first.release_input(early);
    check(first.reserved_bytes() > firstBase, "open promise must retain its owner budget");
    first.limit_bytes(first.reserved_bytes());
    pending.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => pending.closings.length === 1);
    check(first.reserved_bytes() > firstBase, "pending cleanup storage must survive open completion");
    pending.closings[0].resolve();
    await waitFor("MIDI callback did not complete", () => first.reserved_bytes() === firstBase);
    first.limit_bytes(0xffffffffffffffffn);

    const output = new Port("budget-output");
    output.holdClose = true;
    mock.outputs.set(output.id, output);
    const handle = first.output(output.id);
    first.pause(true);
    await waitFor("MIDI callback did not complete", () => output.openings.length === 1);
    output.openings[0].resolve();
    await waitFor("MIDI callback did not complete", () => JSON.parse(first.output_status(handle)).connected);
    first.schedule(handle, 100n, [0x90, 60, 100]);
    first.limit_bytes(first.reserved_bytes());
    first.pause(false);
    await waitFor("MIDI callback did not complete", () => JSON.parse(first.output_status(handle)).closed);
    const failure = JSON.parse(first.output_status(handle));
    equal(failure.failed, 1);
    check(failure.error.includes("budget"), "output must report transfer admission failure");
    equal(output.messages.length, 0);
    first.release_output(handle);
    await waitFor("MIDI callback did not complete", () => output.closings.length === 1);
    check(first.reserved_bytes() > firstBase, "failed output close still owns its pending storage");
    output.closings[0].resolve();
    await waitFor("MIDI callback did not complete", () => first.reserved_bytes() === firstBase);
    return ["allocation-free chunked input", "shared budget owner", "budget during pending open/close", "output transfer rejection"];
  } finally {
    wasm.end_midi_allocations();
    first.free();
    second.free();
  }
}
