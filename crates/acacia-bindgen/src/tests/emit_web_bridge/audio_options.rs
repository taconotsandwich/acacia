#[test]
fn audio_options_preserve_values_and_relocate_the_spatializer_name() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const managed = new Uint8Array(4096);
const native = new Uint8Array(4096);
const dot = new DataView(managed.buffer);
const view = new DataView(native.buffer);
const allocations = new Map();
let next = 1024;
let named = false;
let fail = false;
let marked = false;
const rust = {
  memory: { buffer: native.buffer },
  acacia_web_bridge_alloc(size, align) {
    next = Math.ceil(next / align) * align;
    const pointer = next;
    next += size;
    allocations.set(pointer, size);
    return pointer;
  },
  acacia_web_bridge_free(pointer, size) {
    if (allocations.get(pointer) !== size) throw new Error('wrong allocation size');
    allocations.delete(pointer);
  },
  acacia_audio_play(asset, options, spatializer, spatializerLength, preset, markers, markerCount, concurrency, mixMatrix, ambisonic, outVoice) {
    if (asset !== 42n || allocations.get(options) !== 112) throw new Error('truncated options');
    if (view.getFloat32(options + 96, true) !== 0.75 || view.getFloat32(options + 100, true) !== 7 || view.getUint8(options + 104) !== 2) throw new Error('time stretch settings');
    if (view.getUint32(options + 4, true) !== 2) throw new Error('bus');
    if (Math.abs(view.getFloat32(options + 8, true) - 0.6) > 0.00001) throw new Error('volume');
    if (view.getFloat32(options + 12, true) !== 1.5) throw new Error('pitch');
    if (view.getBigUint64(options + 72, true) !== 0x100000003n) throw new Error('start sample');
    if (view.getBigUint64(options + 80, true) !== 0x100000005n || view.getBigUint64(options + 88, true) !== 0x100000009n) throw new Error('loop region');
    if (marked) {
      if (markers === 600 || allocations.get(markers) !== 8 || markerCount !== 2) throw new Error('marker allocation');
      if (view.getFloat32(markers, true) !== 0.25 || view.getFloat32(markers + 4, true) !== 0.5) throw new Error('marker data');
    } else if (markers !== 0 || markerCount !== 0) throw new Error('absent markers');
    if (named) {
      if (spatializer === 512 || allocations.get(spatializer) !== spatializerLength) throw new Error('foreign heap pointer');
      if (new TextDecoder().decode(native.subarray(spatializer, spatializer + spatializerLength)) !== 'custom-hrtf') throw new Error('spatializer name');
    } else if (spatializer !== 0 || spatializerLength !== 0) throw new Error('absent name');
    if (preset !== 0) throw new Error('absent preset');
    if (concurrency !== 0) throw new Error('absent concurrency');
    if (mixMatrix !== 0) throw new Error('absent mix matrix');
    if (ambisonic !== 0) throw new Error('absent ambisonic options');
    if (fail) throw new Error('native failure');
    view.setUint32(outVoice, 123, true);
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const options = 64;
dot.setUint32(options, (1 << 0) | (1 << 1) | (1 << 2) | (1 << 11) | (1 << 15), true);
dot.setFloat32(options + 96, 0.75, true);
dot.setFloat32(options + 100, 7, true);
dot.setUint8(options + 104, 2);
dot.setUint32(options + 4, 2, true);
dot.setFloat32(options + 8, 0.6, true);
dot.setFloat32(options + 12, 1.5, true);
dot.setBigUint64(options + 72, 0x100000003n, true);
dot.setBigUint64(options + 80, 0x100000005n, true);
dot.setBigUint64(options + 88, 0x100000009n, true);
let nameArgs = [0, 0];
let markerArgs = [0, 0];
const call = () => bridge.invoke('acacia_audio_play', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {}, [42n, options, ...nameArgs, 0, ...markerArgs, 0, 0, 0, 256]);
if (call() !== 0 || dot.getUint32(256, true) !== 123) throw new Error('voice result');
if (allocations.size !== 0) throw new Error('options leaked');
named = true;
const name = new TextEncoder().encode('custom-hrtf');
managed.set(name, 512);
dot.setUint32(options, dot.getUint32(options, true) | (1 << 12), true);
nameArgs = [512, name.length];
call();
if (allocations.size !== 0) throw new Error('spatializer name leaked');
marked = true;
dot.setFloat32(600, 0.25, true);
dot.setFloat32(604, 0.5, true);
markerArgs = [600, 2];
call();
if (allocations.size !== 0) throw new Error('markers leaked');
fail = true;
try { call(); throw new Error('failure swallowed'); }
catch (error) { if (error.message !== 'native failure') throw error; }
if (allocations.size !== 0) throw new Error('failure leaked temporaries');
nameArgs = [4095, name.length];
try { call(); throw new Error('invalid slice accepted'); }
catch (error) { if (!error.message.includes('Invalid pointer memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid slice leaked temporaries');
"#);
    run_js_module(&script);
}
