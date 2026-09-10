#[test]
fn audio_options_preserve_values_and_relocate_borrowed_names() {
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
  acacia_audio_play(asset, options, outVoice) {
    if (asset !== 42n || allocations.get(options) !== 88) throw new Error('truncated options');
    if (view.getUint32(options + 4, true) !== 2) throw new Error('bus');
    if (Math.abs(view.getFloat32(options + 8, true) - 0.6) > 0.00001) throw new Error('volume');
    if (view.getFloat32(options + 12, true) !== 1.5) throw new Error('pitch');
    if (view.getBigUint64(options + 72, true) !== 0x100000003n) throw new Error('start sample');
    const pointer = view.getUint32(options + 80, true);
    const length = view.getUint32(options + 84, true);
    if (named) {
      if (pointer === 512 || allocations.get(pointer) !== length) throw new Error('foreign heap pointer');
      if (new TextDecoder().decode(native.subarray(pointer, pointer + length)) !== 'custom-hrtf') throw new Error('spatializer name');
    } else if (pointer !== 0 || length !== 0) throw new Error('absent name');
    if (fail) throw new Error('native failure');
    view.setUint32(outVoice, 123, true);
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const options = 64;
dot.setUint32(options, (1 << 0) | (1 << 1) | (1 << 2) | (1 << 11), true);
dot.setUint32(options + 4, 2, true);
dot.setFloat32(options + 8, 0.6, true);
dot.setFloat32(options + 12, 1.5, true);
dot.setBigUint64(options + 72, 0x100000003n, true);
const call = () => bridge.invoke('acacia_audio_play', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {}, [42n, options, 256]);
if (call() !== 0 || dot.getUint32(256, true) !== 123) throw new Error('voice result');
if (allocations.size !== 0) throw new Error('options leaked');
named = true;
const name = new TextEncoder().encode('custom-hrtf');
managed.set(name, 512);
dot.setUint32(options, dot.getUint32(options, true) | (1 << 12), true);
dot.setUint32(options + 80, 512, true);
dot.setUint32(options + 84, name.length, true);
call();
if (allocations.size !== 0) throw new Error('borrowed name leaked');
if (dot.getUint32(options + 80, true) !== 512) throw new Error('managed pointer changed');
fail = true;
try { call(); throw new Error('failure swallowed'); }
catch (error) { if (error.message !== 'native failure') throw error; }
if (allocations.size !== 0) throw new Error('failure leaked temporaries');
dot.setUint32(options + 80, 4095, true);
try { call(); throw new Error('invalid slice accepted'); }
catch (error) { if (!error.message.includes('Invalid borrowed byte slice')) throw error; }
if (allocations.size !== 0) throw new Error('invalid slice leaked temporaries');
"#);
    run_js_module(&script);
}
