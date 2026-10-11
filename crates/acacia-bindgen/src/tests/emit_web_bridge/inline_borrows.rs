#[test]
fn inline_values_and_arrays_relocate_borrowed_payloads_and_release_on_failure() {
    let model = ApiModel::load_str(r#"
        [[types]]
        name = "u8"
        kind = "primitive"
        [[types]]
        name = "u32"
        kind = "primitive"
        [[types]]
        name = "Value"
        kind = "struct"
        web_borrows = [{pointer = "data", length = "length"}]
        fields = [{name = "data", type = "*const u8"}, {name = "length", type = "u32"}]
        [[types]]
        name = "Parameter"
        kind = "struct"
        fields = [{name = "index", type = "u32"}, {name = "value", type = "Value"}]
        [[types]]
        name = "Preset"
        kind = "struct"
        web_borrows = [{pointer = "parameters", length = "count"}]
        fields = [{name = "parameters", type = "*const Parameter"}, {name = "count", type = "u32"}, {name = "values", type = "[Value; 2]"}]
        [[functions]]
        name = "apply"
        returns = "u32"
        params = [{name = "preset", type = "*const Preset", web_single_value = true}]
    "#).unwrap();
    let mut script = emit_web_bridge_js(&model);
    script.push_str(r#"
const managed = new Uint8Array(1024);
const native = new Uint8Array(32768);
const source = new DataView(managed.buffer);
const target = new DataView(native.buffer);
source.setUint32(64, 128, true);
source.setUint32(68, 2, true);
for (const address of [72, 80, 132, 144]) {
  source.setUint32(address, 256, true);
  source.setUint32(address + 4, 3, true);
}
managed.set([2, 7, 9], 256);
const before = managed.slice();
const allocations = new Map();
let next = 2048;
let remaining = Infinity;
let fail = false;
function value(address) {
  const pointer = target.getUint32(address, true);
  if (allocations.get(pointer) !== 3 || target.getUint32(address + 4, true) !== 3) throw new Error('payload ownership');
  if (native[pointer] !== 2 || native[pointer + 1] !== 7 || native[pointer + 2] !== 9) throw new Error('payload bytes');
}
const bridge = installAcaciaWebBridge({
  memory: { buffer: native.buffer },
  acacia_web_bridge_alloc(size, align) {
    if (--remaining < 0) throw new Error('allocation failed');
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
  apply(pointer) {
    if (allocations.get(pointer) !== 24) throw new Error('preset ownership');
    const parameters = target.getUint32(pointer, true);
    if (allocations.get(parameters) !== 24 || target.getUint32(pointer + 4, true) !== 2) throw new Error('parameter ownership');
    value(parameters + 4);
    value(parameters + 16);
    value(pointer + 8);
    value(pointer + 16);
    if (fail) throw new Error('native failed');
    return 7;
  },
});
const call = () => bridge.invoke('apply', () => managed, () => 0, () => {}, [64]);
if (call() !== 7 || allocations.size !== 0) throw new Error('result or leak');
if (!before.every((byte, index) => managed[index] === byte)) throw new Error('input mutated');
fail = true;
try { call(); throw new Error('failure expected'); } catch (error) { if (error.message !== 'native failed') throw error; }
if (allocations.size !== 0) throw new Error('native failure leaked');
fail = false;
for (let allocation = 0; allocation < 6; allocation++) {
  remaining = allocation;
  try { call(); throw new Error('failure expected'); } catch (error) { if (error.message !== 'allocation failed') throw error; }
  if (allocations.size !== 0) throw new Error('allocation failure leaked');
}
remaining = Infinity;
source.setUint32(144, 1023, true);
try { call(); throw new Error('failure expected'); } catch (error) { if (!error.message.includes('Invalid borrowed memory')) throw error; }
if (allocations.size !== 0) throw new Error('invalid inline pointer leaked');
"#);
    run_js_module(&script);
}

#[test]
fn inline_borrow_validation_rejects_unowned_pointers_and_recursive_types() {
    for field_type in ["*const u8", "Outer"] {
        let source = format!(
            r#"
            [[types]]
            name = "u8"
            kind = "primitive"
            [[types]]
            name = "Inner"
            kind = "struct"
            web_borrows = [{{pointer = "data"}}]
            fields = [{{name = "data", type = "*const u8"}}]
            [[types]]
            name = "Outer"
            kind = "struct"
            fields = [{{name = "inner", type = "Inner"}}, {{name = "invalid", type = "{field_type}"}}]
        "#
        );
        assert!(ApiModel::load_str(&source).is_err());
    }
}
