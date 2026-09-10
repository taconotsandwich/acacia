#[test]
fn child_batches_copy_every_stride_between_wasm_heaps() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const managed = new Uint8Array(4096);
const native = new Uint8Array(4096);
const managedView = new DataView(managed.buffer);
const nativeView = new DataView(native.buffer);
const allocations = new Map();
let next = 512;
const rust = {
  memory: { buffer: native.buffer },
  acacia_web_bridge_alloc(size, align) {
    next = Math.ceil(next / align) * align;
    const ptr = next;
    next += size;
    allocations.set(ptr, size);
    return ptr;
  },
  acacia_web_bridge_free(ptr, size) {
    if (allocations.get(ptr) !== size) throw new Error('allocation size changed');
    allocations.delete(ptr);
  },
  acacia_entity_get_children_batch(parents, children, counts, stride, count) {
    if (allocations.get(children) !== count * stride * 8) throw new Error('child buffer too short');
    if (allocations.get(parents) !== count * 8) throw new Error('parent buffer size');
    if (allocations.get(counts) !== count * 4) throw new Error('count buffer size');
    for (let row = 0; row < count; row++) {
      if (nativeView.getBigUint64(parents + row * 8, true) !== BigInt(row + 10)) throw new Error('parent copy');
      nativeView.setInt32(counts + row * 4, stride, true);
      for (let col = 0; col < stride; col++) {
        nativeView.setBigUint64(children + (row * stride + col) * 8, BigInt(100 + row * stride + col), true);
      }
    }
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const parents = 64, children = 128, counts = 256;
managedView.setBigUint64(parents, 10n, true);
managedView.setBigUint64(parents + 8, 11n, true);
managed.fill(0xaa, children, children + 56);
const result = bridge.invoke('acacia_entity_get_children_batch', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {},
  [parents, children, counts, 3, 2]);
if (result !== 0) throw new Error('batch failed');
for (let i = 0; i < 6; i++) {
  if (managedView.getBigUint64(children + i * 8, true) !== BigInt(100 + i)) throw new Error('missing child ' + i);
}
if (managedView.getInt32(counts, true) !== 3 || managedView.getInt32(counts + 4, true) !== 3) throw new Error('counts not copied');
if (managedView.getBigUint64(children + 48, true) !== 0xaaaaaaaaaaaaaaaan) throw new Error('copy exceeded stride');
if (allocations.size !== 0) throw new Error('temporary buffers leaked');
"#);
    run_js_module(&script);
}
