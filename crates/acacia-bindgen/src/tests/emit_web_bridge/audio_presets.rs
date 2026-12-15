#[test]
fn audio_presets_relocate_nested_arrays_and_release_every_temporary_on_failure() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const managed = new Uint8Array(8192);
const native = new Uint8Array(65536);
const dot = new DataView(managed.buffer);
const view = new DataView(native.buffer);
const allocations = new Map();
let next = 1024;
let fail = false;
let allocationsBeforeFailure = Infinity;
function allocation(pointer, size) {
  if (pointer < 1024 || allocations.get(pointer) !== size) throw new Error('foreign pointer or wrong size');
}
function checkPreset(pointer) {
  allocation(pointer, 24);
  const effects = view.getUint32(pointer, true);
  const sends = view.getUint32(pointer + 4, true);
  if (view.getUint32(pointer + 8, true) !== 2 || view.getUint32(pointer + 12, true) !== 1) throw new Error('preset counts');
  allocation(effects, 64);
  allocation(sends, 12);
  const modulators = view.getUint32(pointer + 16, true);
  if (view.getUint32(pointer + 20, true) !== 1) throw new Error('modulator count');
  allocation(modulators, 80);
  if (view.getBigUint64(modulators, true) !== 0xfedcba9876543210n || view.getUint8(modulators + 8) !== 3) throw new Error('modulator seed or kind');
  if (view.getFloat32(modulators + 12, true) !== 0.25 || view.getFloat32(modulators + 16, true) !== 0.75) throw new Error('modulator range');
  if (view.getUint32(modulators + 60, true) !== 9 || view.getFloat32(modulators + 64, true) !== -60 || view.getFloat32(modulators + 68, true) !== -6 || view.getUint8(modulators + 72) !== 1) throw new Error('modulator sidechain');
  if (view.getUint32(sends, true) !== 7 || view.getFloat32(sends + 4, true) !== 0.5) throw new Error('send values');
  const parameters = view.getUint32(effects, true);
  const impulse = view.getUint32(effects + 4, true);
  allocation(parameters, 56);
  allocation(impulse, 4);
  if (view.getUint32(parameters + 28, true) !== 3 || view.getFloat32(parameters + 36, true) !== -6) throw new Error('effect parameters');
  const data = view.getUint32(parameters + 20, true);
  allocation(data, 3);
  if (view.getUint32(parameters + 4, true) !== 3 || view.getUint32(parameters + 24, true) !== 3 || native[data] !== 2 || native[data + 1] !== 7 || native[data + 2] !== 9) throw new Error('typed parameter payload');
  if (new TextDecoder().decode(native.subarray(impulse, impulse + 4)) !== 'hall') throw new Error('impulse key');
  if (view.getUint8(effects + 26) !== 1 || view.getUint32(effects + 28, true) !== 9) throw new Error('effect sidechain');
  if (view.getUint32(effects + 32, true) !== 0 || view.getUint32(effects + 36, true) !== 0) throw new Error('empty arrays');
  if (view.getUint8(effects + 58) !== 0 || view.getUint32(effects + 60, true) !== 0) throw new Error('absent effect sidechain');
  const processor = view.getUint32(effects + 40, true);
  allocation(processor, 10);
  if (new TextDecoder().decode(native.subarray(processor, processor + 10)) !== 'registered') throw new Error('processor name');
}
const rust = {
  memory: { buffer: native.buffer },
  acacia_web_bridge_alloc(size, align) {
    if (--allocationsBeforeFailure < 0) throw new Error('allocation failed');
    next = Math.ceil(next / align) * align;
    const pointer = next;
    next += size;
    allocations.set(pointer, size);
    return pointer;
  },
  acacia_web_bridge_free(pointer, size) {
    if (allocations.get(pointer) !== size) throw new Error('wrong free');
    allocations.delete(pointer);
  },
  acacia_audio_play(asset, options, spatializer, spatializerLength, preset, markers, markerCount, concurrency, mixMatrix, ambisonic, curve, curveCount, out) {
    allocation(options, 136);
    if (
      view.getBigUint64(options + 112, true) !== 0x102030405060708n ||
      view.getUint16(options + 134, true) !== 0x5678
    ) throw new Error('options placement');
    if (spatializer !== 0 || spatializerLength !== 0) throw new Error('absent name');
    if (markers !== 0 || markerCount !== 0) throw new Error('absent markers');
    if (concurrency !== 0) throw new Error('absent concurrency');
    if (mixMatrix !== 0) throw new Error('absent mix matrix');
    if (ambisonic !== 0) throw new Error('absent ambisonic options');
    if (curve !== 0 || curveCount !== 0) throw new Error('absent attenuation curve');
    checkPreset(preset);
    if (fail) throw new Error('native failed');
    view.setUint32(out, 42, true);
    return 0;
  },
  acacia_audio_voice_apply_preset(voice, preset) {
    if (voice !== 42) throw new Error('voice');
    checkPreset(preset);
    return 0;
  },
};
dot.setUint32(256, 320, true);
dot.setUint32(260, 384, true);
dot.setUint32(264, 2, true);
dot.setUint32(268, 1, true);
dot.setUint32(272, 600, true);
dot.setUint32(276, 1, true);
dot.setBigUint64(600, 0xfedcba9876543210n, true);
dot.setUint8(608, 3);
dot.setFloat32(612, 0.25, true);
dot.setFloat32(616, 0.75, true);
dot.setUint32(660, 9, true);
dot.setFloat32(664, -60, true);
dot.setFloat32(668, -6, true);
dot.setUint8(672, 1);
dot.setUint32(320, 416, true);
dot.setUint32(324, 512, true);
dot.setUint32(336, 2, true);
dot.setUint32(340, 4, true);
dot.setUint8(344, 17);
dot.setUint8(346, 1);
dot.setUint32(348, 9, true);
dot.setUint32(360, 700, true);
dot.setUint32(364, 10, true);
dot.setUint8(376, 24);
dot.setUint32(384, 7, true);
dot.setFloat32(388, 0.5, true);
dot.setUint32(420, 3, true);
dot.setUint32(436, 736, true);
dot.setUint32(440, 3, true);
dot.setUint32(444, 3, true);
dot.setFloat32(452, -6, true);
managed.set(new TextEncoder().encode('hall'), 512);
managed.set(new TextEncoder().encode('registered'), 700);
managed.set([2, 7, 9], 736);
dot.setBigUint64(64 + 112, 0x102030405060708n, true);
dot.setUint16(64 + 134, 0x5678, true);
const before = managed.slice(64, 740);
const bridge = installAcaciaWebBridge(rust);
const call = (preset = 256) => bridge.invoke('acacia_audio_play', () => managed, () => 0, () => {}, [7n, 64, 0, 0, preset, 0, 0, 0, 0, 0, 0, 0, 768]);
call();
bridge.invoke('acacia_audio_voice_apply_preset', () => managed, () => 0, () => {}, [42, 256]);
if (dot.getUint32(768, true) !== 42 || allocations.size !== 0) throw new Error('call result or leaked memory');
if (!before.every((value, index) => value === managed[64 + index])) throw new Error('managed input changed');
fail = true;
try { call(); throw new Error('expected failure'); } catch (error) { if (error.message !== 'native failed') throw error; }
if (allocations.size !== 0) throw new Error('native failure leaked');
fail = false;
allocationsBeforeFailure = 3;
try { call(); throw new Error('expected allocation failure'); } catch (error) { if (error.message !== 'allocation failed') throw error; }
if (allocations.size !== 0) throw new Error('allocation failure leaked');
allocationsBeforeFailure = Infinity;
dot.setUint32(320, 8190, true);
try { call(); throw new Error('expected invalid borrow'); } catch (error) { if (!error.message.includes('Invalid borrowed memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid nested pointer leaked');
try { call(8190); throw new Error('expected invalid preset'); } catch (error) { if (!error.message.includes('Invalid pointer memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid preset leaked');
"#);
    run_js_module(&script);
}
