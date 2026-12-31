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

#[test]
fn tilemap3d_used_cells_copies_three_ints_per_cell_between_wasm_heaps() {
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
  acacia_tilemap3d_get_used_cells(_entity, outCells, capacity, outCount) {
    const expectedBytes = capacity * 3 * 4;
    if (allocations.get(outCells) !== expectedBytes) {
      throw new Error(`out_cells buffer too short: got ${allocations.get(outCells)} bytes, expected ${expectedBytes}`);
    }
    const coords = [1, -2, 3, 4, 5, -6];
    for (let i = 0; i < coords.length; i++) {
      nativeView.setInt32(outCells + i * 4, coords[i], true);
    }
    nativeView.setInt32(outCount, 2, true);
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const outCells = 128, outCount = 256;
managed.fill(0xaa, outCells, outCells + 32);
const result = bridge.invoke('acacia_tilemap3d_get_used_cells', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {},
  [1n, outCells, 2, outCount]);
if (result !== 0) throw new Error('get_used_cells failed');
if (managedView.getInt32(outCount, true) !== 2) throw new Error('count not copied');
const expected = [1, -2, 3, 4, 5, -6];
for (let i = 0; i < expected.length; i++) {
  const got = managedView.getInt32(outCells + i * 4, true);
  if (got !== expected[i]) throw new Error(`coord[${i}] mismatch: got ${got}, expected ${expected[i]}`);
}
if (managedView.getUint32(outCells + 24, true) !== 0xaaaaaaaa) throw new Error('copy exceeded cell capacity');
if (allocations.size !== 0) throw new Error('temporary buffers leaked');

let overflowThrew = false;
try {
  bridge.invoke('acacia_tilemap3d_get_used_cells', () => managed,
    () => { throw new Error('unexpected managed allocation'); }, () => {},
    [1n, outCells, Number.MAX_SAFE_INTEGER, outCount]);
} catch (error) {
  overflowThrew = String(error).includes('Invalid web bridge buffer length');
}
if (!overflowThrew) throw new Error('overflowing packed cell count did not throw');
"#);
    run_js_module(&script);
}

#[test]
fn tilemap2d_neighbors_and_line_renderer_copy_full_packed_buffers() {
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
  acacia_tilemap2d_neighbors(_entity, _cx, _cy, outCells, capacity, outCount) {
    if (allocations.get(outCells) !== capacity * 2 * 4) throw new Error('2d neighbors buffer too short');
    const pairs = [1, 0, 0, 1, -1, 0, 0, -1];
    for (let i = 0; i < pairs.length; i++) nativeView.setInt32(outCells + i * 4, pairs[i], true);
    nativeView.setInt32(outCount, 4, true);
    return 0;
  },
  acacia_line_renderer_set_positions(_entity, positions, count) {
    if (allocations.get(positions) !== count * 3 * 4) throw new Error('line positions buffer too short');
    const got = [];
    for (let i = 0; i < count * 3; i++) got.push(nativeView.getFloat32(positions + i * 4, true));
    if (got.join(',') !== '1,2,3,4,5,6') throw new Error('line positions mismatch: ' + got.join(','));
    return 0;
  },
};
const bridge = installAcaciaWebBridge(rust);
const outCells = 128, outCount = 256, points = 320;
const r1 = bridge.invoke('acacia_tilemap2d_neighbors', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {},
  [1n, 0, 0, outCells, 4, outCount]);
if (r1 !== 0) throw new Error('neighbors failed');
if (managedView.getInt32(outCells + 7 * 4, true) !== -1) throw new Error('last neighbor coord missing');
for (let i = 0; i < 6; i++) managedView.setFloat32(points + i * 4, i + 1, true);
const r2 = bridge.invoke('acacia_line_renderer_set_positions', () => managed,
  () => { throw new Error('unexpected managed allocation'); }, () => {},
  [1n, points, 2]);
if (r2 !== 0) throw new Error('set_positions failed');
if (allocations.size !== 0) throw new Error('temporary buffers leaked');
"#);
    run_js_module(&script);
}
