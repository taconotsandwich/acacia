    use crate::loader::ApiModel;

    #[test]
    fn full_api_rust_bridge_exports_script_control_entry_points() {
        let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
        let bridge = emit_web_bridge_rust(&model);

        for symbol in [
            "acacia_script_report_engine_access_fatal",
            "acacia_script_overlay_begin",
            "acacia_script_overlay_end",
            "acacia_script_collect_handles",
        ] {
            assert!(
                bridge.rust_source.contains(&format!("fn {symbol}(")),
                "browser Rust bridge is missing {symbol}"
            );
            assert!(
                bridge.js_library.contains(&format!("__acacia_web_{symbol}:")),
                "browser JS library is missing __acacia_web_{symbol}"
            );
        }

        let js = emit_web_bridge_js(&model);
        let start = js.find("\"acacia_script_collect_handles\"").unwrap();
        let spec = &js[start..];
        let end = spec.find("\n  },").unwrap();
        let spec = &spec[..end];
        assert!(spec.contains(
            "{ kind: \"ptr\", inner: \"u64\", size: 8, align: 8, mutable: true, pointerDepth: 1, lengthParam: 2 },"
        ));
        assert!(spec.contains(
            "{ kind: \"ptr\", inner: \"i32\", size: 4, align: 4, mutable: true, pointerDepth: 1, lengthParam: null },"
        ));
    }

    #[test]
    fn full_api_bridge_marshals_provider_user_size_during_the_zero_capacity_probe() {
        let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
        let js = emit_web_bridge_js(&model);
        let start = js.find("\"acacia_input_provider_take_maps\"").unwrap();
        let spec = &js[start..];
        let end = spec.find("\n  },").unwrap();
        assert!(spec[..end].contains(
            "{ kind: \"ptr\", inner: \"i32\", size: 4, align: 4, mutable: true, pointerDepth: 1, lengthParam: null },"
        ));
    }

    #[test]
    fn full_api_bridge_exports_browser_replication_network_entry_points() {
        let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
        let bridge = emit_web_bridge_rust(&model);
        let js = emit_web_bridge_js(&model);

        for symbol in [
            "acacia_net_session_status",
            "acacia_net_session_stats",
            "acacia_net_replication_message_type_id",
            "acacia_net_replication_set_session",
            "acacia_net_replication_peer_connected",
            "acacia_net_replication_peer_disconnected",
            "acacia_net_replication_disconnect_lease",
            "acacia_net_replication_disconnect_complete",
            "acacia_net_replication_push_inbound",
            "acacia_net_replication_outbound_next_len",
            "acacia_net_replication_outbound_lease",
            "acacia_net_replication_outbound_complete",
        ] {
            assert!(
                bridge.rust_source.contains(&format!("fn {symbol}(")),
                "browser Rust bridge is missing {symbol}"
            );
            assert!(
                bridge.js_library.contains(&format!("__acacia_web_{symbol}:")),
                "browser JS library is missing __acacia_web_{symbol}"
            );
            assert!(
                js.contains(&format!("\"{symbol}\"")),
                "browser JS bridge is missing {symbol}"
            );
        }

        for (symbol, pointer_spec) in [
            (
                "acacia_net_session_status",
                "{ kind: \"ptr\", inner: \"FfiSessionStatus\", size: 24, align: 8, mutable: true, pointerDepth: 1, lengthParam: null },",
            ),
            (
                "acacia_net_session_stats",
                "{ kind: \"ptr\", inner: \"FfiNetStats\", size: 224, align: 8, mutable: true, pointerDepth: 1, lengthParam: null },",
            ),
            (
                "acacia_net_replication_disconnect_lease",
                "{ kind: \"ptr\", inner: \"FfiReplicationBridgeDisconnectLease\", size: 16, align: 8, mutable: true, pointerDepth: 1, lengthParam: null },",
            ),
            (
                "acacia_net_replication_outbound_lease",
                "{ kind: \"ptr\", inner: \"FfiReplicationBridgeLease\", size: 24, align: 8, mutable: true, pointerDepth: 1, lengthParam: null },",
            ),
            (
                "acacia_net_replication_push_inbound",
                "{ kind: \"ptr\", inner: \"u8\", size: 1, align: 1, mutable: false, pointerDepth: 1, lengthParam: 2 },",
            ),
            (
                "acacia_net_replication_outbound_lease",
                "{ kind: \"ptr\", inner: \"u8\", size: 1, align: 1, mutable: true, pointerDepth: 1, lengthParam: 2 },",
            ),
        ] {
            let spec = js_function_spec(&js, symbol);
            assert!(
                spec.contains(pointer_spec),
                "browser JS bridge descriptor for {symbol} is missing pointer spec {pointer_spec}"
            );
        }
    }

    #[test]
    fn js_bridge_executes_browser_replication_payload_contract() {
        let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
        let mut script = emit_web_bridge_js(&model);
        script.push_str(
            r#"

const assert = (condition, message) => { if (!condition) throw new Error(message); };
const dotBuffer = new ArrayBuffer(4096);
const dotHeap = new Uint8Array(dotBuffer);
const dotView = new DataView(dotBuffer);
let dotNext = 1024;
function dotMalloc(size) {
  const ptr = dotNext;
  dotNext += Math.max(1, Number(size)) + 8;
  return ptr;
}
function dotFree(_ptr) {}

const rustMemory = new WebAssembly.Memory({ initial: 1 });
const rustHeap = new Uint8Array(rustMemory.buffer);
const rustView = new DataView(rustMemory.buffer);
let rustNext = 2048;
function rustAlloc(size, align) {
  const alignment = Number(align);
  rustNext = Math.ceil(rustNext / alignment) * alignment;
  const ptr = rustNext;
  rustNext += Math.max(1, Number(size)) + alignment;
  rustHeap.fill(0xcc, ptr, ptr + Number(size));
  return ptr;
}

const rust = {
  memory: rustMemory,
  acacia_web_bridge_alloc(size, align) {
    return rustAlloc(size, align);
  },
  acacia_web_bridge_free(_ptr, _size, _align) {},
  acacia_net_replication_push_inbound(peer, payloadPtr, payloadLen) {
    assert(peer === 42n, `inbound peer ${peer}`);
    assert(payloadLen === 5, `inbound length ${payloadLen}`);
    const bytes = Array.from(rustHeap.subarray(Number(payloadPtr), Number(payloadPtr) + payloadLen));
    assert(bytes.join(",") === "3,1,4,1,5", `inbound bytes ${bytes}`);
    return 19;
  },
  acacia_net_replication_outbound_lease(outLease, payloadPtr, payloadCapacity) {
    assert(payloadCapacity === 8, `outbound capacity ${payloadCapacity}`);
    rustView.setBigUint64(Number(outLease), 0x1020304050607080n, true);
    rustView.setBigUint64(Number(outLease) + 8, 77n, true);
    rustView.setInt32(Number(outLease) + 16, 5, true);
    rustView.setUint32(Number(outLease) + 20, 0, true);
    rustHeap.set([9, 2, 6, 5, 3], Number(payloadPtr));
    return 0;
  },
};

const bridge = installAcaciaWebBridge(rust);
const inboundPtr = 128;
dotHeap.set([3, 1, 4, 1, 5], inboundPtr);
let status = bridge.invoke(
  "acacia_net_replication_push_inbound",
  () => dotHeap,
  dotMalloc,
  dotFree,
  [42n, inboundPtr, 5],
);
assert(status === 19, `inbound status ${status}`);

const leasePtr = 256;
const payloadPtr = 320;
dotHeap.fill(0xaa, leasePtr, leasePtr + 24);
dotHeap.fill(0xbb, payloadPtr, payloadPtr + 8);
status = bridge.invoke(
  "acacia_net_replication_outbound_lease",
  () => dotHeap,
  dotMalloc,
  dotFree,
  [leasePtr, payloadPtr, 8],
);
assert(status === 0, `outbound status ${status}`);
assert(dotView.getBigUint64(leasePtr, true) === 0x1020304050607080n, "outbound lease id");
assert(dotView.getBigUint64(leasePtr + 8, true) === 77n, "outbound peer");
assert(dotView.getInt32(leasePtr + 16, true) === 5, "outbound payload length");
assert(dotView.getUint32(leasePtr + 20, true) === 0, "outbound reserved field");
const outbound = Array.from(dotHeap.subarray(payloadPtr, payloadPtr + 5));
assert(outbound.join(",") === "9,2,6,5,3", `outbound bytes ${outbound}`);
"#,
        );

        run_js_module(&script);
    }

    #[test]
    fn js_bridge_keeps_explicit_single_value_outputs_when_buffer_length_is_zero() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "InvalidArgument"]

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "u32"
            kind = "primitive"

            [[functions]]
            name = "acacia_save_list_slots"
            returns = "StatusCode"
            params = [
                { name = "out_buf", type = "*mut u8" },
                { name = "buf_len", type = "u32" },
                { name = "out_written", type = "*mut u32", web_single_value = true },
            ]
        "#,
        )
        .unwrap();

        let content = emit_web_bridge_js(&model);
        assert!(content.contains(
            "{ kind: \"ptr\", inner: \"u32\", size: 4, align: 4, mutable: true, pointerDepth: 1, lengthParam: null },"
        ));
    }

    #[test]
    fn rust_bridge_maps_i64_to_rust_type() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "i64"
            kind = "primitive"

            [[functions]]
            name = "acacia_test_i64"
            params = [
                { name = "value", type = "i64" },
                { name = "out_value", type = "*mut i64" },
            ]
            returns = "i64"
        "#,
        )
        .unwrap();

        let bridge = emit_web_bridge_rust(&model);
        assert!(bridge.rust_source.contains("value: i64"));
        assert!(bridge.rust_source.contains("out_value: *mut i64"));
        assert!(
            bridge
                .rust_source
                .contains("fn __acacia_web_acacia_test_i64(value: i64, out_value: *mut i64) -> i64;")
        );
        assert!(bridge.js_library.contains("__acacia_web_acacia_test_i64: function(value, out_value)"));
        assert!(!bridge.rust_source.contains("Acaciai64"));
    }

    #[test]
    fn rust_bridge_exports_wrappers_for_pinvoke_and_limits_emcc_exports_to_js_entries() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "i32"
            kind = "primitive"

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "u32"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "VideoEvent"
            kind = "struct"
            fields = [
                { name = "entity", type = "u64" },
                { name = "dom_index", type = "u32" },
                { name = "event_type", type = "u8" },
            ]

            [[functions]]
            name = "acacia_video_events_read"
            returns = "i32"
            params = [
                { name = "out_events", type = "*mut VideoEvent" },
                { name = "out_capacity", type = "i32" },
            ]

            [[functions]]
            name = "acacia_ui_free_string"
            returns = "i32"
            params = [
                { name = "ptr", type = "*const u8" },
                { name = "len", type = "i32" },
            ]
        "#,
        )
        .unwrap();

        let bridge = emit_web_bridge_rust(&model);
        assert!(bridge.rust_source.contains(concat!(
            "#[unsafe(no_mangle)]\n",
            "pub extern \"C\" fn acacia_video_events_read(",
            "out_events: *mut AcaciaVideoEvent, out_capacity: i32) -> i32 {",
        )));
        assert!(bridge.rust_source.contains(
            "fn __acacia_web_acacia_video_events_read(out_events: *mut AcaciaVideoEvent, out_capacity: i32) -> i32;"
        ));
        assert!(bridge.rust_source.contains(
            "#[unsafe(no_mangle)]\npub extern \"C\" fn acacia_ui_free_string(ptr: *const u8, len: i32) -> i32 {"
        ));
        assert!(
            bridge
                .js_library
                .contains("__acacia_web_acacia_video_events_read: function(out_events, out_capacity)")
        );

        let unthreaded = bridge.emcc_exported_functions(false);
        assert_eq!(
            unthreaded,
            [
                "_acacia_web_managed_call_0",
                "_acacia_web_managed_call_2",
                "_acacia_web_managed_call_4",
                "_acacia_web_managed_data_load",
                "_acacia_web_managed_free",
                "_acacia_web_audio_start",
            ]
        );
        let threaded = bridge.emcc_exported_functions(true);
        assert!(threaded.contains(&"_acacia_web_audio_finish".to_string()));
        assert!(!unthreaded.contains(&"_acacia_video_events_read".to_string()));
        assert!(!unthreaded.contains(&"_acacia_ui_free_string".to_string()));
    }

    #[test]
    fn js_bridge_pairs_string_output_with_mutable_length_pointer() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "ComponentNotFound"]

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[functions]]
            name = "acacia_ui_element_get_style"
            returns = "StatusCode"
            params = [
                { name = "element_handle", type = "u64" },
                { name = "property_ptr", type = "*const u8" },
                { name = "property_len", type = "i32" },
                { name = "out_ptr", type = "*mut *const u8" },
                { name = "out_len", type = "*mut i32" },
            ]
        "#,
        )
        .unwrap();

        let content = emit_web_bridge_js(&model);
        assert!(content.contains(
            "{ kind: \"ptr\", inner: \"u8\", size: 1, align: 1, mutable: true, pointerDepth: 2, lengthParam: 4, stringOut: true },"
        ));
    }

    #[test]
    fn js_bridge_prefers_explicit_lengths_over_fixed_id_heuristic() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "InvalidArgument"]

            [[types]]
            name = "u64"
            kind = "primitive"

            [[types]]
            name = "u8"
            kind = "primitive"

            [[types]]
            name = "i32"
            kind = "primitive"

            [[functions]]
            name = "acacia_ui_presentation_set_text"
            returns = "StatusCode"
            params = [
                { name = "canvas_entity", type = "u64" },
                { name = "element_id_ptr", type = "*const u8" },
                { name = "element_id_len", type = "i32" },
                { name = "value_ptr", type = "*const u8" },
                { name = "value_len", type = "i32" },
            ]
        "#,
        )
        .unwrap();

        let content = emit_web_bridge_js(&model);
        assert!(content.contains(
            "{ kind: \"ptr\", inner: \"u8\", size: 1, align: 1, mutable: false, pointerDepth: 1, lengthParam: 2 },"
        ));
        assert!(content.contains(
            "{ kind: \"ptr\", inner: \"u8\", size: 1, align: 1, mutable: false, pointerDepth: 1, lengthParam: 4 },"
        ));
        assert!(!content.contains("fixedBytes: 16"));
    }

    #[test]
    fn bridge_passes_enums_as_scalars_and_multi_field_structs_by_value_pointer() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "Mode"
            kind = "enum"
            repr = "u8"
            variants = ["Fast", "Exact"]

            [[types]]
            name = "Pair"
            kind = "struct"
            fields = [
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
            ]

            [[functions]]
            name = "acacia_apply_pair"
            returns = "void"
            params = [
                { name = "mode", type = "Mode" },
                { name = "pair", type = "Pair" },
            ]
        "#,
        )
        .unwrap();

        let bridge = emit_web_bridge_rust(&model);
        assert!(
            bridge
                .rust_source
                .contains("fn __acacia_web_acacia_apply_pair(mode: AcaciaMode, pair: *const AcaciaPair);"),
            "{}",
            bridge.rust_source
        );
        assert!(
            bridge
                .rust_source
                .contains("unsafe { __acacia_web_acacia_apply_pair(mode, &pair); }"),
            "{}",
            bridge.rust_source
        );
        assert!(
            bridge
                .js_library
                .contains("__acacia_web_acacia_apply_pair: function(mode, pair)"),
            "{}",
            bridge.js_library
        );

        let js = emit_web_bridge_js(&model);
        let spec = js_function_spec(&js, "acacia_apply_pair");
        assert!(spec.contains("{ kind: \"scalar\", type: \"i32\" },"), "{spec}");
        assert!(spec.contains("{ kind: \"valuePtr\", size: 8, align: 4 },"), "{spec}");
    }

    #[test]
    fn full_api_rust_bridge_compiles_for_wasm32_and_js_library_parses() {
        let model = ApiModel::load_workspace(&crate::checkout::workspace_root()).unwrap();
        let bridge = emit_web_bridge_rust(&model);
        let dir = tempfile::tempdir().unwrap();
        let rs_path = dir.path().join("acacia_web_bridge.rs");
        let js_lib_path = dir.path().join("acacia_web_bridge.lib.js");
        std::fs::write(&rs_path, &bridge.rust_source).unwrap();
        std::fs::write(&js_lib_path, &bridge.js_library).unwrap();

        for (label, threaded) in [("unthreaded", false), ("threaded", true)] {
            let obj_path = dir.path().join(format!("acacia_web_bridge_{label}.o"));
            let mut command = std::process::Command::new("rustc");
            command
                .args([
                    "--crate-type=lib",
                    "--crate-name",
                    "acacia_web_bridge",
                    "--edition=2024",
                    "--target",
                    "wasm32-unknown-unknown",
                    "-C",
                    "opt-level=z",
                    "-C",
                    "panic=abort",
                    "-C",
                    "target-cpu=mvp",
                    "--emit=obj",
                    "--check-cfg",
                    "cfg(acacia_web_threads)",
                    "-D",
                    "warnings",
                ])
                .arg("-o")
                .arg(&obj_path)
                .arg(&rs_path);
            if threaded {
                command.args(["--cfg", "acacia_web_threads"]);
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{label} rustc failed:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let bytes = std::fs::read(&obj_path).unwrap();
            assert!(bytes.starts_with(b"\0asm"), "{label} output is not a Wasm object");
        }

        let node = std::process::Command::new("node")
            .arg("--check")
            .arg(&js_lib_path)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "JS library syntax check failed:\n{}",
            String::from_utf8_lossy(&node.stderr)
        );

        let unthreaded = bridge.emcc_exported_functions(false);
        let threaded = bridge.emcc_exported_functions(true);
        assert_eq!(unthreaded.len(), 17);
        assert_eq!(threaded.len(), 18);
        assert!(threaded.contains(&"_acacia_web_audio_finish".to_string()));
        assert!(!unthreaded.contains(&"_acacia_web_audio_finish".to_string()));
        assert!(unthreaded.contains(&"_acacia_web_processor_direction".to_string()));
    }
