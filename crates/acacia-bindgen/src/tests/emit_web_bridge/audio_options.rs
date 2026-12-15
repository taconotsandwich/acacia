#[test]
fn audio_options_preserve_values_and_relocate_borrowed_data() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const managed = new Uint8Array(8192);
const native = new Uint8Array(8192);
const dot = new DataView(managed.buffer);
const view = new DataView(native.buffer);
const allocations = new Map();
let next = 1024;
let named = false;
let fail = false;
let marked = false;
let extended = false;
let curved = false;
let spatial = 'none';
function allocation(pointer, size) {
  if (pointer < 1024 || allocations.get(pointer) !== size) throw new Error('foreign pointer or wrong size');
}
function textAt(pointer, length) {
  allocation(pointer, length);
  return new TextDecoder().decode(native.subarray(pointer, pointer + length));
}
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
  acacia_audio_play(asset, options, spatializer, spatializerLength, preset, markers, markerCount, concurrency, mixMatrix, ambisonic, curve, curveCount, outVoice) {
    if (asset !== 42n || allocations.get(options) !== 136) throw new Error('truncated options');
    if (view.getFloat32(options + 96, true) !== 0.75 || view.getFloat32(options + 100, true) !== 7 || view.getUint8(options + 104) !== 2) throw new Error('time stretch settings');
    if (view.getUint8(options + 105) !== 5 || view.getUint8(options + 106) !== 1) throw new Error('listener settings');
    if (view.getBigUint64(options + 112, true) !== 0x200000007n) throw new Error('placement entity');
    if (
      view.getFloat32(options + 120, true) !== 1.25 ||
      view.getFloat32(options + 124, true) !== -2.5 ||
      view.getFloat32(options + 128, true) !== 3.75
    ) throw new Error('placement position');
    if (
      view.getUint8(options + 132) !== 3 ||
      view.getUint8(options + 133) !== 4 ||
      view.getUint16(options + 134, true) !== 0x1234
    ) throw new Error('placement metadata');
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
    if (extended) {
      allocation(concurrency, 24);
      if (view.getBigUint64(concurrency + 8, true) !== 0x10000000bn || view.getUint32(concurrency + 16, true) !== 2 || view.getUint8(concurrency + 20) !== 1) throw new Error('concurrency settings');
      const groups = view.getUint32(concurrency, true);
      allocation(groups, 16);
      for (let index = 0; index < 2; index++) {
        const group = groups + index * 8;
        if (textAt(view.getUint32(group, true), view.getUint32(group + 4, true)) !== ['music', 'vocals'][index]) throw new Error('concurrency group name');
      }
    } else if (concurrency !== 0) throw new Error('absent concurrency');
    if (spatial === 'matrix') {
      allocation(mixMatrix, 12);
      if (view.getUint16(mixMatrix, true) !== 2 || view.getUint16(mixMatrix + 2, true) !== 2 || view.getUint32(mixMatrix + 8, true) !== 4) throw new Error('matrix dimensions');
      const gains = view.getUint32(mixMatrix + 4, true);
      allocation(gains, 16);
      for (let index = 0; index < 4; index++) {
        if (view.getFloat32(gains + index * 4, true) !== [1, 0.25, 0.5, 1][index]) throw new Error('matrix gains');
      }
    } else if (mixMatrix !== 0) throw new Error('absent mix matrix');
    if (spatial === 'ambisonic') {
      allocation(ambisonic, 20);
      if (view.getUint8(ambisonic) !== 1 || view.getUint8(ambisonic + 1) !== 1) throw new Error('ambisonic format');
      for (let index = 0; index < 4; index++) {
        if (view.getFloat32(ambisonic + 4 + index * 4, true) !== [0, 0.5, 0, 0.75][index]) throw new Error('ambisonic rotation');
      }
    } else if (ambisonic !== 0) throw new Error('absent ambisonic options');
    if (curved) {
      allocation(curve, 16);
      if (curveCount !== 2) throw new Error('attenuation curve count');
      for (let index = 0; index < 4; index++) {
        if (view.getFloat32(curve + index * 4, true) !== [0, 1, 10, 0.25][index]) throw new Error('attenuation curve values');
      }
    } else if (curve !== 0 || curveCount !== 0) throw new Error('absent attenuation curve');
    if (fail) throw new Error('native failure');
    view.setUint32(outVoice, 123, true);
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const options = 64;
dot.setUint32(options, (1 << 0) | (1 << 1) | (1 << 2) | (1 << 11) | (1 << 15) | (1 << 18), true);
dot.setFloat32(options + 96, 0.75, true);
dot.setFloat32(options + 100, 7, true);
dot.setUint8(options + 104, 2);
dot.setUint8(options + 105, 5);
dot.setUint8(options + 106, 1);
dot.setBigUint64(options + 112, 0x200000007n, true);
dot.setFloat32(options + 120, 1.25, true);
dot.setFloat32(options + 124, -2.5, true);
dot.setFloat32(options + 128, 3.75, true);
dot.setUint8(options + 132, 3);
dot.setUint8(options + 133, 4);
dot.setUint16(options + 134, 0x1234, true);
dot.setUint32(options + 4, 2, true);
dot.setFloat32(options + 8, 0.6, true);
dot.setFloat32(options + 12, 1.5, true);
dot.setBigUint64(options + 72, 0x100000003n, true);
dot.setBigUint64(options + 80, 0x100000005n, true);
dot.setBigUint64(options + 88, 0x100000009n, true);
let nameArgs = [0, 0];
let markerArgs = [0, 0];
let spatialArgs = [0, 0, 0];
let curveArgs = [0, 0];
const call = () => bridge.invoke('acacia_audio_play', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {}, [42n, options, ...nameArgs, 0, ...markerArgs, ...spatialArgs, ...curveArgs, 256]);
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
extended = true;
dot.setUint32(640, 704, true);
dot.setBigUint64(648, 0x10000000bn, true);
dot.setUint32(656, 2, true);
dot.setUint8(660, 1);
for (let index = 0; index < 2; index++) {
  const bytes = new TextEncoder().encode(['music', 'vocals'][index]);
  const pointer = 832 + index * 16;
  managed.set(bytes, pointer);
  dot.setUint32(704 + index * 8, pointer, true);
  dot.setUint32(708 + index * 8, bytes.length, true);
}
spatial = 'matrix';
dot.setUint16(736, 2, true);
dot.setUint16(738, 2, true);
dot.setUint32(740, 768, true);
dot.setUint32(744, 4, true);
for (let index = 0; index < 4; index++) dot.setFloat32(768 + index * 4, [1, 0.25, 0.5, 1][index], true);
spatialArgs = [640, 736, 0];
call();
if (allocations.size !== 0 || dot.getUint32(640, true) !== 704 || dot.getUint32(704, true) !== 832 || dot.getUint32(740, true) !== 768) throw new Error('nested ownership');
spatial = 'ambisonic';
dot.setUint8(800, 1);
dot.setUint8(801, 1);
for (let index = 0; index < 4; index++) dot.setFloat32(804 + index * 4, [0, 0.5, 0, 0.75][index], true);
spatialArgs = [640, 0, 800];
call();
if (allocations.size !== 0) throw new Error('ambisonic ownership');
curved = true;
for (let index = 0; index < 4; index++) dot.setFloat32(880 + index * 4, [0, 1, 10, 0.25][index], true);
curveArgs = [880, 2];
call();
if (allocations.size !== 0 || dot.getFloat32(884, true) !== 1) throw new Error('attenuation curve ownership');
fail = true;
try { call(); throw new Error('failure swallowed'); }
catch (error) { if (error.message !== 'native failure') throw error; }
if (allocations.size !== 0) throw new Error('failure leaked temporaries');
fail = false;
dot.setUint32(712, 8191, true);
try { call(); throw new Error('invalid nested slice accepted'); }
catch (error) { if (!error.message.includes('Invalid borrowed memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid nested slice leaked temporaries');
dot.setUint32(712, 848, true);
nameArgs = [8191, name.length];
try { call(); throw new Error('invalid slice accepted'); }
catch (error) { if (!error.message.includes('Invalid pointer memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid slice leaked temporaries');
"#);
    run_js_module(&script);
}
