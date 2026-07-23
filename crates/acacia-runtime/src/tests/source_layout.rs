#[test]
fn web_managed_dispatch_is_split_from_web_boot() {
    let web_src = include_str!("../web.rs");
    let managed_src = include_str!("../web/managed.rs");

    assert!(
        web_src.contains("mod managed;"),
        "web boot module must register a focused managed interop module"
    );
    for token in [
        "init_web_managed_scripts",
        "install_web_script_metadata",
        "web_managed_dispatch_packet",
        "__acaciaManagedDispatchPacket",
        "__acaciaManagedInit",
    ] {
        assert!(
            managed_src.contains(token),
            "web managed module must own `{token}`"
        );
    }
    let metadata_install = web_src
        .rfind("install_web_script_metadata(app")
        .expect("web boot must install fetched script metadata");
    let managed_init = web_src
        .rfind("init_web_managed_scripts(app")
        .expect("web boot must initialize managed scripts");
    assert!(
        metadata_install < managed_init,
        "web boot must install script metadata before managed registration commits"
    );
    assert!(
        !web_src.contains("fn web_managed_dispatch_packet"),
        "web boot module must not own browser managed callback adapters"
    );
    for removed in [
        "web_managed_on_awake",
        "web_managed_dispatch_batch",
        "web_dispatch_batch_passes",
        "__acaciaManagedOnAwake",
        "__acaciaManagedOnUpdate",
        "__acaciaManagedOnReferencesCollected",
        "web_managed_on_collision_3d",
        "web_managed_on_trigger_3d",
        "web_managed_on_collision_2d",
        "web_managed_on_trigger_2d",
        "__acaciaManagedOnCollision3D",
        "__acaciaManagedOnTrigger3D",
        "__acaciaManagedOnCollision2D",
        "__acaciaManagedOnTrigger2D",
    ] {
        assert!(!managed_src.contains(removed));
    }
}

#[test]
fn web_boot_reconciles_lifecycle_after_startup_script_attachment() {
    let web_src = include_str!("../web.rs");
    let attach = web_src
        .find("route_pending_scripts(&mut app.world)")
        .expect("web boot must route startup script fields");
    let reconcile = web_src
        .find("acacia_script_cs::reconcile_managed_lifecycle_graph(app);")
        .expect("web boot must reconcile the managed lifecycle graph");
    let dynamic_attach = web_src
        .find("install_pending_script_attach_pass(app);")
        .expect("web boot must install the shared dynamic script router");

    assert!(
        attach < reconcile,
        "web boot must reconcile after startup scripts and metadata are installed"
    );
    assert!(
        reconcile < dynamic_attach,
        "web boot must reconcile before the runtime frame schedule starts"
    );
}

#[test]
fn web_boot_data_and_fetch_are_split_from_web_entrypoint() {
    let web_src = include_str!("../web.rs");
    let boot_data_src = include_str!("../web/boot_data.rs");
    let fetch_src = include_str!("../web/fetch.rs");
    let settings_src = include_str!("../web_settings.rs");

    for module in ["mod boot_data;", "mod fetch;"] {
        assert!(
            web_src.contains(module),
            "web entrypoint must register focused `{module}`"
        );
    }
    for token in [
        "load_web_boot_data",
        "catalog_groups",
        "behavior_manifest.json",
    ] {
        assert!(
            boot_data_src.contains(token),
            "web boot-data module must own `{token}`"
        );
        assert!(
            !web_src.contains(&format!("fn {token}")),
            "web entrypoint must not own `{token}`"
        );
    }
    assert!(boot_data_src.contains("project_setting_identity"));
    assert!(settings_src.contains("fn project_setting_identity"));
    for token in ["fetch_text", "fetch_optional_bytes", "fetch_response"] {
        assert!(
            fetch_src.contains(token),
            "web fetch module must own `{token}`"
        );
        assert!(
            !web_src.contains(&format!("fn {token}")),
            "web entrypoint must not own `{token}`"
        );
    }
}

#[test]
fn coreclr_managed_hosting_is_split_from_managed_scripts_root() {
    let managed_scripts_src = include_str!("../managed_scripts.rs");
    let coreclr_src = include_str!("../managed_scripts/coreclr.rs");

    assert!(
        managed_scripts_src.contains("mod coreclr;"),
        "managed scripts root must register the focused CoreCLR host module"
    );
    for token in [
        "load_coreclr_scripts",
        "ManagedCoreClrRuntimeResource",
        "first_coreclr_runtime_config",
        "shared_coreclr_host",
    ] {
        assert!(
            coreclr_src.contains(token),
            "coreclr module must own `{token}`"
        );
    }
    assert!(
        !managed_scripts_src.contains("fn load_coreclr_scripts"),
        "managed scripts root must not own CoreCLR hosting"
    );
}

#[test]
fn nativeaot_managed_hosting_is_split_from_managed_scripts_root() {
    let managed_scripts_src = include_str!("../managed_scripts.rs");
    let nativeaot_src = include_str!("../managed_scripts/nativeaot.rs");

    assert!(
        managed_scripts_src.contains("mod nativeaot;"),
        "managed scripts root must register the focused NativeAOT host module"
    );
    for token in [
        "load_native_scripts",
        "ManagedNativeRuntimeResource",
        "open_native_runtime",
        "first_native_script_library",
        "behavior_manifest.json",
    ] {
        assert!(
            nativeaot_src.contains(token),
            "nativeaot module must own `{token}`"
        );
    }
    assert!(
        !managed_scripts_src.contains("fn load_native_scripts"),
        "managed scripts root must not own NativeAOT hosting"
    );
}
