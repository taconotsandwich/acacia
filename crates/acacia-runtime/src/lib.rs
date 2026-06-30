use acacia_app::{App, MinimalPlugins};

// Generated FFI-export retention: defines `retain_generated_ffi_exports()`,
// which references every API-described `#[no_mangle]` export so the linker
// keeps it available for managed P/Invoke resolution. Regenerate with
// acacia-bindgen (see emit_rust_ffi_retain).
include!("../../../bindings/output/ffi_retain.rs");

mod asset_data;
mod config;
mod coreclr_host;
mod ffi_exports;
mod logging;
#[cfg(not(target_arch = "wasm32"))]
mod managed_scripts;
mod pending_scripts;
mod persistence;
mod plugins;

#[cfg(test)]
use asset_data::data_dir_candidates;
#[cfg(target_arch = "wasm32")]
use asset_data::mount_asset_data_web;
#[cfg(not(target_arch = "wasm32"))]
use asset_data::{discover_data_dir, mount_asset_data};
pub(crate) use config::RuntimeConfig;
#[cfg(test)]
use coreclr_host::resolve_engine_bridge_dll;
#[cfg(not(target_arch = "wasm32"))]
pub use coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
pub use ffi_exports::retain_managed_pinvoke_exports;
pub use logging::init_logging;
#[cfg(not(target_arch = "wasm32"))]
use managed_scripts::{load_managed_scripts, load_native_plugins, register_static_native_plugins};
#[cfg(not(target_arch = "wasm32"))]
pub use managed_scripts::{
    reload_managed_play, setup_managed_play, teardown_managed_play, ManagedPlayScriptReloadMode,
    ManagedPlayScriptReloadReport,
};
use pending_scripts::attach_pending_managed_scripts;
#[cfg(test)]
use pending_scripts::attach_pending_managed_scripts_report;
#[cfg(test)]
use pending_scripts::script_type_id_from_name;
use persistence::configure_persistence;
#[cfg(test)]
use persistence::persistence_protection_from_config;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_alloc(size: u32, align: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge allocation layout");
    };
    let ptr = unsafe { std::alloc::alloc(layout) };
    if ptr.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    ptr as u32
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn acacia_web_bridge_free(ptr: u32, size: u32, align: u32) {
    if ptr == 0 || size == 0 {
        return;
    }
    let Some(layout) = web_bridge_layout(size, align) else {
        wasm_bindgen::throw_str("invalid Acacia web bridge free layout");
    };
    unsafe {
        std::alloc::dealloc(ptr as usize as *mut u8, layout);
    }
}

#[cfg(target_arch = "wasm32")]
fn web_bridge_layout(size: u32, align: u32) -> Option<std::alloc::Layout> {
    std::alloc::Layout::from_size_align(size as usize, align.max(1) as usize).ok()
}

pub fn build_app() -> App {
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Resolve packages before assembling render plugins so a 2D-only
        // project can skip the 3D material pipelines entirely.
        // Those pipelines bind up to 6 descriptor sets, exceeding the
        // `maxBoundDescriptorSets` minimum of 4 that mobile Vulkan -- and the
        // Android emulator's SwiftShader device -- enforce. Mirrors the 2D-only
        // branch of `build_web_app`.
        let config = discover_data_dir()
            .map(|dir| RuntimeConfig::load(&dir).unwrap_or_default())
            .unwrap_or_default();
        plugins::add_platform_plugins_for_config(&mut app, &config);
        boot_project(&mut app);
    }
    #[cfg(target_arch = "wasm32")]
    add_platform_plugins(&mut app);
    app
}

#[cfg(target_arch = "wasm32")]
fn add_platform_plugins(app: &mut App) {
    let config = RuntimeConfig::default_3d();
    plugins::add_platform_plugins_for_config(app, &config);
}

#[cfg(not(target_arch = "wasm32"))]
fn boot_project(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        tracing::info!("acacia runtime data directory not found; starting default world");
        ensure_visible_world(app);
        return;
    };

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(
                "failed to load runtime metadata from {}: {err}",
                data_dir.display()
            );
            RuntimeConfig::default()
        }
    };
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
        #[cfg(feature = "internal-window")]
        if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
            window.title = config.project_name.clone();
        }
    }

    configure_persistence(app, &config);
    mount_asset_data(app, &data_dir);
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/ProjectSettings/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/ProjectSettings/`,
    // so the directory that *contains* `ProjectSettings/` is `data_dir`.
    acacia_app::load_all_settings(&mut app.world, &data_dir);
    #[cfg(feature = "acacia-audio")]
    if app
        .world
        .get_resource::<acacia_audio::AudioConfig>()
        .is_some()
    {
        acacia_audio::refresh_audio_mixer_state(&mut app.world);
    }
    #[cfg(not(target_arch = "wasm32"))]
    load_managed_scripts(app, &data_dir);
    // Load native C-ABI plugin dylibs after the scripting host wired the
    // `PluginLibraryNotifier`, so each load notifies the C# DllImport resolver.
    #[cfg(not(target_arch = "wasm32"))]
    load_native_plugins(app, &data_dir, &config.native_plugins);
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    #[cfg(not(target_arch = "wasm32"))]
    register_static_native_plugins(app, &config.static_native_plugins);
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: must run after load_managed_scripts (DataBridge needs its
    // RegisterDataType calls) and before load_startup_node / script attach.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    // Cache C#-consumed project settings (e.g. the render pipeline asset) into the
    // managed DataBridge under their `settings://<stem>` stable ids. Native settings
    // were already applied as resources by `load_all_settings`, but settings with no
    // native provider are not in the asset catalog and would otherwise never reach
    // `ProjectSettings.Get<T>()`. Must run before the renderer merge below, which
    // resolves the project's configured renderer through that managed lookup.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_project_settings(&mut app.world, &data_dir);
    // Additive startup merge: layer the project's authored 3D renderer asset
    // onto the plugin-assembled pipeline. Runs after the asset cache is
    // populated (so the renderer + feature assets resolve out of
    // `DataBridge.GetCached`) and before the startup node / first frame. A
    // clean no-op when no renderer is configured; a loud, fatal-looking error
    // on mismatch/unknown feature.
    #[cfg(not(target_arch = "wasm32"))]
    apply_project_renderer_merge(&mut app.world, &config);
    load_startup_node(app, &data_dir, &config);
    #[cfg(not(target_arch = "wasm32"))]
    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(app);
}

#[derive(Debug, thiserror::Error)]
enum RuntimeError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Asset(#[from] acacia_loader::AssetError),
    #[error("{0}")]
    Node(#[from] acacia_node::NodeError),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Web(String),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Gpu(#[from] acacia_gpu::GpuError),
    #[cfg(target_arch = "wasm32")]
    #[error("{0}")]
    Winit(#[from] acacia_winit::WinitError),
}

#[cfg(target_arch = "wasm32")]
fn apply_project_name(app: &mut App, config: &RuntimeConfig) {
    if config.project_name.is_empty() {
        return;
    }
    tracing::info!("starting Acacia project '{}'", config.project_name);
    if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
        window.title = config.project_name.clone();
    }
}

#[cfg(target_arch = "wasm32")]
async fn build_web_app(
    config: RuntimeConfig,
    catalog: acacia_loader::BinaryCatalog,
    provider: acacia_loader::PackedMemoryProvider,
    settings: Vec<(String, toml::Table)>,
    field_map: Option<Vec<u8>>,
    startup_node: Option<(String, Vec<u8>)>,
    canvas: &web_sys::HtmlCanvasElement,
) -> Result<(App, acacia_gpu::surface::Surface<'static>), RuntimeError> {
    retain_managed_pinvoke_exports();
    let (gpu, primary_surface) = acacia_gpu::GpuDevice::new_async_with_html_canvas(
        canvas.clone(),
        canvas.width().max(1),
        canvas.height().max(1),
    )
    .await?;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let web_2d_only = config.is_2d_only();
    if web_2d_only {
        plugins::base::add_platform_plugins_before_render_core(&mut app, &config);
        app.add_plugin(acacia_render::RenderCorePlugin);
    } else {
        plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    }
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu);
    if web_2d_only {
        plugins::render::add_2d_render_pipeline(&mut app);
    } else {
        plugins::render::add_platform_plugins_after_gpu(&mut app, &config);
    }
    plugins::packages::apply_runtime_config(&mut app, &config);
    if web_2d_only {
        plugins::tail::add_2d_tail_plugins(&mut app, &config);
    }
    apply_project_name(&mut app, &config);
    configure_persistence(&mut app, &config);
    mount_asset_data_web(&mut app, catalog, provider);
    acacia_app::settings::load_settings_tables(&mut app.world, settings);

    if let Some(field_map) = field_map {
        install_web_field_map(&mut app, &field_map)?;
    }
    if init_web_managed_scripts(&mut app)? {
        acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    }

    if let Some((path, bytes)) = startup_node {
        load_startup_node_bytes(&mut app, &path, &bytes)?;
        tracing::info!("loaded startup node {path}");
    } else {
        tracing::info!("no startup node configured; starting default world");
    }

    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime (`World.Spawn` from a script) carry the
    // same `PendingScriptFields` the boot pass above drains; drain again at end
    // of frame via `PostRender` so their authored scripts attach too.
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(&mut app);
    Ok((app, primary_surface))
}

#[cfg(target_arch = "wasm32")]
async fn load_web_boot_data(
    data_base_url: &str,
    scripts_base_url: &str,
) -> Result<
    (
        RuntimeConfig,
        acacia_loader::BinaryCatalog,
        acacia_loader::PackedMemoryProvider,
        Vec<(String, toml::Table)>,
        Option<Vec<u8>>,
        Option<(String, Vec<u8>)>,
    ),
    RuntimeError,
> {
    let runtime_url = web_data_url(data_base_url, "runtime.toml")?;
    let config_text = fetch_text(&runtime_url).await?;
    let config: RuntimeConfig = toml::from_str(&config_text)?;

    let catalog_url = web_data_url(data_base_url, "catalog.bin")?;
    let catalog_bytes = fetch_bytes(&catalog_url).await?;
    let catalog = acacia_loader::BinaryCatalog::from_bytes(&catalog_bytes)?;

    let mut provider = acacia_loader::PackedMemoryProvider::new();
    for group in catalog_groups(&catalog)? {
        let url = web_data_url(data_base_url, &group.file)?;
        let bytes = fetch_bytes(&url).await?;
        provider.insert_group(group.file, bytes);
    }

    let mut settings = Vec::new();
    for path in &config.project_settings {
        let key = project_setting_key(path)?;
        let url = web_data_url(data_base_url, path)?;
        let text = fetch_text(&url).await?;
        let table = text.parse::<toml::Table>()?;
        settings.push((key, table));
    }

    let startup_node = match config.startup_node_bin.as_deref() {
        Some(path) => {
            let url = web_data_url(data_base_url, path)?;
            Some((path.to_string(), fetch_bytes(&url).await?))
        }
        None => None,
    };

    let field_map_url = web_data_url(scripts_base_url, "field_map.bin")?;
    let field_map = fetch_optional_bytes(&field_map_url).await?;

    Ok((config, catalog, provider, settings, field_map, startup_node))
}

#[cfg(target_arch = "wasm32")]
fn catalog_groups(
    catalog: &acacia_loader::BinaryCatalog,
) -> Result<Vec<acacia_loader::GroupDescriptor>, RuntimeError> {
    use acacia_loader::Catalog;

    let mut ids = std::collections::HashSet::new();
    let mut groups = Vec::new();
    for entry in catalog.all_entries() {
        if !ids.insert(entry.content_group) {
            continue;
        }
        let group = catalog
            .group_descriptor(entry.content_group)
            .ok_or_else(|| {
                RuntimeError::Web(format!(
                    "catalog entry {} references missing group {:?}",
                    entry.asset_id, entry.content_group
                ))
            })?;
        groups.push(group.clone());
    }
    groups.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(groups)
}

#[cfg(target_arch = "wasm32")]
fn project_setting_key(path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| RuntimeError::Web(format!("invalid project settings path '{path}'")))?;
    let key = file_name.strip_suffix(".acaciadata").ok_or_else(|| {
        RuntimeError::Web(format!("project settings path '{path}' is not .acaciadata"))
    })?;
    if key.is_empty() {
        return Err(RuntimeError::Web(format!(
            "project settings path '{path}' has an empty key"
        )));
    }
    Ok(key.to_string())
}

#[cfg(target_arch = "wasm32")]
fn web_data_url(base: &str, path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err(RuntimeError::Web("web data base URL is empty".to_string()));
    }
    if trimmed.ends_with('/') {
        Ok(format!("{trimmed}{path}"))
    } else {
        Ok(format!("{trimmed}/{path}"))
    }
}

#[cfg(target_arch = "wasm32")]
fn validate_web_data_path(path: &str) -> Result<(), RuntimeError> {
    if path.is_empty() {
        return Err(RuntimeError::Web("web data path is empty".to_string()));
    }
    let rel = std::path::Path::new(path);
    if rel.is_absolute() {
        return Err(RuntimeError::Web(format!(
            "web data path '{path}' must be relative"
        )));
    }
    for component in rel.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(RuntimeError::Web(format!(
                "web data path '{path}' must not contain traversal components"
            )));
        }
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
async fn fetch_text(url: &str) -> Result<String, RuntimeError> {
    String::from_utf8(fetch_bytes(url).await?).map_err(RuntimeError::from)
}

#[cfg(target_arch = "wasm32")]
async fn fetch_optional_bytes(url: &str) -> Result<Option<Vec<u8>>, RuntimeError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let response_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|err| RuntimeError::Web(format!("fetch {url} returned {err:?}")))?;
    if response.status() == 404 {
        return Ok(None);
    }
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| RuntimeError::Web(format!("failed to read {url}: {err:?}")))?,
    )
    .await
    .map_err(js_error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let mut out = vec![0u8; bytes.length() as usize];
    bytes.copy_to(&mut out);
    Ok(Some(out))
}

#[cfg(target_arch = "wasm32")]
async fn fetch_bytes(url: &str) -> Result<Vec<u8>, RuntimeError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let response_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?;
    let response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|err| RuntimeError::Web(format!("fetch {url} returned {err:?}")))?;
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| RuntimeError::Web(format!("failed to read {url}: {err:?}")))?,
    )
    .await
    .map_err(js_error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let mut out = vec![0u8; bytes.length() as usize];
    bytes.copy_to(&mut out);
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
fn canvas_by_id(id: &str) -> Result<web_sys::HtmlCanvasElement, RuntimeError> {
    use wasm_bindgen::JsCast;

    if id.trim().is_empty() {
        return Err(RuntimeError::Web("canvas id is empty".to_string()));
    }
    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let document = window
        .document()
        .ok_or_else(|| RuntimeError::Web("browser document is unavailable".to_string()))?;
    let element = document
        .get_element_by_id(id)
        .ok_or_else(|| RuntimeError::Web(format!("canvas element '{id}' was not found")))?;
    element
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| RuntimeError::Web(format!("element '{id}' is not a canvas")))
}

#[cfg(target_arch = "wasm32")]
fn js_error(value: wasm_bindgen::JsValue) -> RuntimeError {
    RuntimeError::Web(format!("{value:?}"))
}

#[cfg(target_arch = "wasm32")]
fn runtime_error_to_js(err: RuntimeError) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&err.to_string())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedHasScripts)]
    fn js_managed_has_scripts() -> bool;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedInit)]
    fn js_managed_init() -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnAwake)]
    fn js_managed_on_awake(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedBeginScriptFrame)]
    fn js_managed_begin_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedEndScriptFrame)]
    fn js_managed_end_script_frame();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnEnable)]
    fn js_managed_on_enable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDisable)]
    fn js_managed_on_disable(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnStart)]
    fn js_managed_on_start(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnUpdate)]
    fn js_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnFixedUpdate)]
    fn js_managed_on_fixed_update(gc_handle: u64, entity_bits: u64, fixed_delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnLateUpdate)]
    fn js_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnDestroy)]
    fn js_managed_on_destroy(gc_handle: u64, entity_bits: u64);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnCollision)]
    fn js_managed_on_collision(
        gc_handle: u64,
        entity_bits: u64,
        other_entity_bits: u64,
        kind: u8,
        contacts_ptr: u32,
        contacts_len: i32,
        total_impulse: f32,
    );

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedOnTrigger)]
    fn js_managed_on_trigger(gc_handle: u64, entity_bits: u64, other_entity_bits: u64, kind: u8);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncFromEcs)]
    fn js_managed_sync_from_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSyncToEcs)]
    fn js_managed_sync_to_ecs(gc_handle: u64, blob_ptr: u32, blob_size: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedSwapEvents)]
    fn js_managed_swap_events();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayEnter)]
    fn js_managed_play_enter(buf_ptr: u32, buf_len: i32, out_buf_ptr: u32, out_buf_len: u32)
        -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayExit)]
    fn js_managed_play_exit();

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedPlayFree)]
    fn js_managed_play_free(ptr: u32);

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataLoad)]
    fn js_managed_data_load(
        asset_id_ptr: u32,
        asset_id_len: i32,
        type_id: u64,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataEvict)]
    fn js_managed_data_evict(asset_id_ptr: u32, asset_id_len: i32) -> i32;

    #[wasm_bindgen(js_namespace = globalThis, js_name = __acaciaManagedDataReload)]
    fn js_managed_data_reload(
        asset_id_ptr: u32,
        asset_id_len: i32,
        toml_ptr: u32,
        toml_len: i32,
    ) -> i32;
}

#[cfg(target_arch = "wasm32")]
fn install_web_field_map(app: &mut App, data: &[u8]) -> Result<(), RuntimeError> {
    let entries = acacia_scripting::field_map::parse_field_map(data).map_err(|err| {
        RuntimeError::Web(format!("failed to parse scripts/field_map.bin: {err}"))
    })?;
    app.world
        .insert_resource(acacia_scripting::field_map::FieldMapResource::from_entries(
            entries,
        ));
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn init_web_managed_scripts(app: &mut App) -> Result<bool, RuntimeError> {
    if !js_managed_has_scripts() {
        return Ok(false);
    }

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        return Err(RuntimeError::Web(
            "failed to enter world pointer while initializing browser managed scripts".to_string(),
        ));
    };

    let status = js_managed_init();
    if status != 0 {
        return Err(RuntimeError::Web(format!(
            "browser managed script bootstrap failed with status {status}"
        )));
    }

    app.world
        .insert_resource(acacia_scripting::dispatch::ScriptDispatcher {
            on_start: Some(web_managed_on_start),
            on_update: Some(web_managed_on_update),
            on_fixed_update: Some(web_managed_on_fixed_update),
            on_late_update: Some(web_managed_on_late_update),
            on_destroy: Some(web_managed_on_destroy),
            on_awake: Some(web_managed_on_awake),
            begin_script_frame: Some(web_managed_begin_script_frame),
            end_script_frame: Some(web_managed_end_script_frame),
            on_enable: Some(web_managed_on_enable),
            on_disable: Some(web_managed_on_disable),
            on_collision: Some(web_managed_on_collision),
            on_trigger: Some(web_managed_on_trigger),
            on_sync_from_ecs: Some(web_managed_sync_from_ecs),
            on_sync_to_ecs: Some(web_managed_sync_to_ecs),
            swap_events: Some(web_managed_swap_events),
        });
    app.world
        .insert_resource(acacia_scripting::data_dispatch::DataDispatcher {
            load: Some(web_managed_data_load),
            evict: Some(web_managed_data_evict),
            reload: Some(web_managed_data_reload),
        });
    app.world
        .insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: web_managed_play_enter,
            exit: Some(web_managed_play_exit),
            free: web_managed_play_free,
            // The browser managed host has no additive renderer-merge entry; the
            // authored renderer asset is applied only on the native boot path.
            apply_project_renderer: None,
        });
    Ok(true)
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_awake(gc_handle: u64, entity_bits: u64) {
    js_managed_on_awake(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_begin_script_frame() {
    js_managed_begin_script_frame();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_end_script_frame() {
    js_managed_end_script_frame();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_enable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_enable(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_disable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_disable(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_start(gc_handle: u64, entity_bits: u64) {
    js_managed_on_start(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_update(gc_handle, entity_bits, delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_fixed_update(
    gc_handle: u64,
    entity_bits: u64,
    fixed_delta_time: f32,
) {
    js_managed_on_fixed_update(gc_handle, entity_bits, fixed_delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_late_update(gc_handle, entity_bits, delta_time);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_destroy(gc_handle: u64, entity_bits: u64) {
    js_managed_on_destroy(gc_handle, entity_bits);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_collision(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
    contacts_ptr: *const u8,
    contacts_len: i32,
    total_impulse: f32,
) {
    js_managed_on_collision(
        gc_handle,
        entity_bits,
        other_entity_bits,
        kind,
        contacts_ptr as u32,
        contacts_len,
        total_impulse,
    );
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_on_trigger(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
) {
    js_managed_on_trigger(gc_handle, entity_bits, other_entity_bits, kind);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_sync_from_ecs(
    gc_handle: u64,
    blob_ptr: *const u8,
    blob_size: u32,
) {
    js_managed_sync_from_ecs(gc_handle, blob_ptr as u32, blob_size);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_sync_to_ecs(gc_handle: u64, blob_ptr: *mut u8, blob_size: u32) {
    js_managed_sync_to_ecs(gc_handle, blob_ptr as u32, blob_size);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_swap_events() {
    js_managed_swap_events();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    js_managed_play_enter(
        buf_ptr as u32,
        buf_len,
        out_buf_ptr as u32,
        out_buf_len as u32,
    )
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_exit() {
    js_managed_play_exit();
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_play_free(ptr: *mut u8) {
    js_managed_play_free(ptr as u32);
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    type_id: u64,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_load(
        asset_id_ptr as u32,
        asset_id_len,
        type_id,
        toml_ptr as u32,
        toml_len,
    )
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32 {
    js_managed_data_evict(asset_id_ptr as u32, asset_id_len)
}

#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn web_managed_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_reload(asset_id_ptr as u32, asset_id_len, toml_ptr as u32, toml_len)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn acacia_runtime_run_web(
    canvas_id: String,
    data_base_url: String,
    scripts_base_url: String,
) -> Result<(), wasm_bindgen::JsValue> {
    init_logging();
    let result = async {
        let canvas = canvas_by_id(&canvas_id)?;
        let (config, catalog, provider, settings, field_map, startup_node) =
            load_web_boot_data(&data_base_url, &scripts_base_url).await?;
        let (app, primary_surface) = build_web_app(
            config,
            catalog,
            provider,
            settings,
            field_map,
            startup_node,
            &canvas,
        )
        .await?;
        acacia_winit::run_web(app, canvas, primary_surface)?;
        Ok::<(), RuntimeError>(())
    }
    .await;
    result.map_err(runtime_error_to_js)
}

#[cfg(not(target_arch = "wasm32"))]
fn load_startup_node(app: &mut App, data_dir: &std::path::Path, config: &RuntimeConfig) {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .map(|path| data_dir.join(path))
    else {
        tracing::info!("no startup node configured; starting default world");
        return;
    };

    if !node_path.exists() {
        tracing::warn!("startup node {} does not exist", node_path.display());
        return;
    }

    let display_path = node_path.display().to_string();
    let result = (|| -> Result<(), RuntimeError> {
        let bytes = std::fs::read(&node_path)?;
        load_startup_node_bytes(app, &display_path, &bytes)
    })();

    match result {
        Ok(()) => tracing::info!(
            "loaded startup node {}{}",
            display_path,
            config
                .startup_world
                .as_deref()
                .map(|world| format!(" from {world}"))
                .unwrap_or_default()
        ),
        Err(err) => tracing::error!("failed to load startup node {display_path}: {err}"),
    }
}

fn load_startup_node_bytes(
    app: &mut App,
    path_display: &str,
    bytes: &[u8],
) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read_binary(bytes)?;
    let node_id = node_file.header.id;
    if app
        .world
        .resource::<acacia_node::LoadedNodeRegistry>()
        .is_loaded(node_id)
    {
        return Err(RuntimeError::Node(acacia_node::NodeError::DuplicateNodeId(
            node_id,
        )));
    }

    let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)?;
    app.world
        .register_component::<acacia_node::LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load.all_entities {
        app.world
            .add_component(entity, acacia_node::LoadedNodeOwner(load.node_id));
    }
    app.world
        .resource_mut::<acacia_node::LoadedNodeRegistry>()
        .register_node(acacia_node::LoadedNode {
            node_id: load.node_id,
            name: load.node_name,
            path: path_display.to_string(),
            root_entities: load.root_entities,
        });
    Ok(())
}

/// Run the additive startup merge once: invoke the managed
/// `ApplyProjectRenderer` entry, which loads the project's authored renderer
/// asset and merges its features onto the plugin-assembled `RenderPipeline`.
///
/// Called once during boot, after `pre_cache_acaciadata` (so the renderer and
/// its feature assets resolve from the managed `DataBridge` cache without
/// re-entering FFI) and before the first frame. A clean no-op when the project
/// has no managed runtime (e.g. headless tests) or no callback resolved. On a
/// non-zero return the merge failed (unloadable renderer, unknown feature id,
/// rendering-path mismatch, ...); the managed side already wrote the detail to
/// stderr, and this surfaces it loudly at `error` level.
#[cfg(not(target_arch = "wasm32"))]
fn apply_project_renderer_merge(world: &mut acacia_ecs::World, config: &RuntimeConfig) {
    if config.is_2d_only() {
        tracing::info!("skipping project renderer asset merge for 2D-only runtime");
        return;
    }

    let Some(apply) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.apply_project_renderer)
    else {
        return;
    };

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        tracing::error!("failed to enter world pointer while applying the project renderer");
        return;
    };

    // Safety: `apply` was resolved from an `[UnmanagedCallersOnly]` method with
    // the `() -> i32` signature.
    let rc = unsafe { apply() };
    if rc == 0 {
        tracing::info!("applied project renderer asset (additive startup merge)");
    } else {
        tracing::error!(
            "project renderer additive merge failed (code {rc}); the authored renderer asset \
             was not applied -- see the managed error above"
        );
    }
}

fn ensure_visible_world(app: &mut App) {
    #[cfg(not(feature = "acacia-render3d"))]
    let _ = app;

    #[cfg(feature = "acacia-render3d")]
    {
        let has_camera = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::Camera3D>(entity)
                .is_some()
        });
        let has_mesh = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::MeshRenderer>(entity)
                .is_some()
        });
        #[cfg(feature = "acacia-ui")]
        let has_ui = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_ui::UICanvas>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-ui"))]
        let has_ui = false;
        #[cfg(feature = "acacia-render2d")]
        let has_camera_2d = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::Camera2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_camera_2d = false;
        #[cfg(feature = "acacia-render2d")]
        let has_sprite = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::SpriteRenderer2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_sprite = false;
        #[cfg(feature = "acacia-render2d")]
        let has_tilemap = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_tilemap::Tilemap>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_tilemap = false;

        // 2D worlds own their own camera + renderer set (`Camera2D` +
        // `SpriteRenderer2D`/`Tilemap`). Don't spawn the 3D default camera or
        // cube over them; that would composite a placeholder over 2D output.
        let world_has_2d = has_camera_2d || has_sprite || has_tilemap;

        if !has_camera && !world_has_2d {
            spawn_default_camera(app);
        }
        if !has_mesh && !has_ui && !world_has_2d {
            spawn_default_cube(app);
        }
    }
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_camera(app: &mut App) {
    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let transform = acacia_ecs::GlobalTransform3D {
        position: glam::Vec3::new(0.0, 0.0, 4.0),
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    };
    app.world.add_component(
        entity,
        acacia_ecs::LocalTransform3D {
            position: transform.position,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.add_component(entity, transform);
    let mut camera = acacia_render::Camera3D::default();
    camera.clear_mode = acacia_render::CameraClearMode::SolidColor;
    camera.clear_color = [0.035, 0.04, 0.055, 1.0];
    app.world.add_component(entity, camera);
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_cube(app: &mut App) {
    let mesh_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(
        0xacac_1a00_0000_0000_0000_000000000001,
    ));
    let material_id = acacia_render::MaterialId(acacia_core::AssetId::from_uuid(
        uuid::Uuid::from_u128(0xacac_1a00_0000_0000_0000_000000000002),
    ));

    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(mesh_id);
    mesh.set_loading();
    mesh.set_loaded(acacia_mesh::cube_mesh());

    if let Some(materials) = app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
    {
        if !materials.contains(material_id) {
            materials.insert(
                material_id,
                acacia_material::UnlitMaterial {
                    base_color: [0.2, 0.65, 1.0, 1.0],
                    ..Default::default()
                },
            );
        }
    }

    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.add_component(
        entity,
        acacia_render::MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        acacia_render::MeshRenderer {
            material: material_id,
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: false,
        },
    );
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
pub fn run_native() -> Result<(), acacia_winit::WinitError> {
    init_logging();
    acacia_winit::run_winit(build_app())
}

#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub extern "C" fn acacia_runtime_entry() {
    init_logging();
    let mut app = build_app();
    app.run_once();
}

#[cfg(all(
    not(target_os = "android"),
    not(target_arch = "wasm32"),
    feature = "internal-window"
))]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() {
    init_logging();
    if let Err(err) = acacia_winit::run_winit(build_app()) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(all(target_os = "android", feature = "internal-window"))]
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    // Extract APK-bundled assets to internal storage and point
    // `ACACIA_DATA_DIR` at them before `build_app()` boots the project, since
    // boot reads asset data and managed scripts from that directory.
    acacia_winit::prepare_android_assets(&android_app);
    if let Err(err) = acacia_winit::run_android(build_app(), android_app) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_config_with_packages(packages: &[&str]) -> RuntimeConfig {
        RuntimeConfig {
            engine_packages: packages
                .iter()
                .map(|package| (*package).to_string())
                .collect(),
            ..RuntimeConfig::default()
        }
    }

    fn runtime_2d_config() -> RuntimeConfig {
        runtime_config_with_packages(&[
            "acacia-core",
            "acacia-input",
            "acacia-render",
            "acacia-render2d",
            "acacia-ui",
            "acacia-physics2d",
            "acacia-audio",
            "acacia-animation",
            "acacia-camera",
            "acacia-storage",
            "acacia-video",
        ])
    }

    fn runtime_3d_config() -> RuntimeConfig {
        RuntimeConfig::default_3d()
    }

    #[test]
    fn data_dir_candidates_cover_platform_layouts() {
        use std::path::{Path, PathBuf};

        // iOS: the bundle is flat — the executable and `data` both sit at the
        // `<App>.app` root, so assets are discovered beside the executable.
        let ios = data_dir_candidates(Some(Path::new("/var/containers/App.app/MyGame")), None);
        assert!(ios.contains(&PathBuf::from("/var/containers/App.app/data")));

        // macOS: `<App>.app/Contents/MacOS/<exe>` keeps assets in the sibling
        // Resources directory.
        let macos =
            data_dir_candidates(Some(Path::new("/Apps/Game.app/Contents/MacOS/Game")), None);
        assert!(macos.contains(&PathBuf::from("/Apps/Game.app/Contents/Resources/data")));

        // The working directory is always probed when provided.
        let cwd = data_dir_candidates(None, Some(Path::new("/work")));
        assert_eq!(cwd, vec![PathBuf::from("/work/data")]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn shared_coreclr_engine_bridge_prefers_owner_engine_identity() {
        let root = std::env::temp_dir().join(format!(
            "acacia-runtime-engine-bridge-{}",
            std::process::id()
        ));
        let owner_dir = root.join("owner");
        let requested_dir = root.join("requested");
        std::fs::create_dir_all(&owner_dir).expect("create owner dir");
        std::fs::create_dir_all(&requested_dir).expect("create requested dir");
        let owner_engine = owner_dir.join("Acacia.Engine.dll");
        let requested_engine = requested_dir.join("Acacia.Engine.dll");
        std::fs::write(&owner_engine, b"owner").expect("write owner engine");
        std::fs::write(&requested_engine, b"requested").expect("write requested engine");

        assert_eq!(
            resolve_engine_bridge_dll(Some(&owner_engine), &requested_engine).unwrap(),
            owner_engine
        );
        assert_eq!(
            resolve_engine_bridge_dll(None, &requested_engine).unwrap(),
            requested_engine
        );

        std::fs::remove_dir_all(root).expect("clean temp dir");
    }

    #[cfg(all(feature = "acacia-render3d", feature = "acacia-ui"))]
    #[test]
    fn default_world_has_camera_and_renderable() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(acacia_render::RenderGraphPlugin);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_ui::UiPlugin);
        ensure_visible_world(&mut app);

        assert!(app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::Camera3D>(entity)
                .is_some()
        }));
        assert!(app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::MeshRenderer>(entity)
                .is_some()
        }));
    }

    #[cfg(feature = "acacia-render2d")]
    #[test]
    fn isometric_angle_from_config_is_installed_before_sprite_plugin() {
        let config = RuntimeConfig {
            isometric_angle: Some(30.0),
            ..runtime_2d_config()
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        plugins::packages::apply_runtime_config(&mut app, &config);

        let proj = app
            .world
            .get_resource::<acacia_render2d::IsometricProjection>()
            .expect("IsometricProjection resource should be present");
        let expected_cos = 30_f32.to_radians().cos();
        let expected_sin = 30_f32.to_radians().sin();
        assert!(
            (proj.axis.x - expected_cos).abs() < 1e-6,
            "axis.x mismatch: {} vs {expected_cos}",
            proj.axis.x
        );
        assert!(
            (proj.axis.y - expected_sin).abs() < 1e-6,
            "axis.y mismatch: {} vs {expected_sin}",
            proj.axis.y
        );
    }

    #[cfg(feature = "acacia-render2d")]
    #[test]
    fn y_sort_scale_from_config_is_installed_before_sprite_plugin() {
        let config = RuntimeConfig {
            y_sort_scale: Some(100.0),
            ..runtime_2d_config()
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        plugins::packages::apply_runtime_config(&mut app, &config);

        let scale = app
            .world
            .get_resource::<acacia_render2d::YSortScale>()
            .expect("YSortScale resource should be present");
        assert_eq!(scale.0, 100.0);
    }

    #[cfg(feature = "acacia-render2d")]
    #[test]
    fn y_sort_scale_defaults_to_one_when_unconfigured() {
        let config = runtime_2d_config();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        plugins::packages::apply_runtime_config(&mut app, &config);

        let scale = app
            .world
            .get_resource::<acacia_render2d::YSortScale>()
            .expect("SpritePlugin should default the YSortScale resource");
        assert_eq!(scale.0, 1.0);
    }

    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    #[test]
    fn runtime_2d_group_draws_tilemaps_before_sprites() {
        let config = runtime_2d_config();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_resource(acacia_render::RenderPipeline::new());
        plugins::packages::apply_runtime_config(&mut app, &config);

        let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
        let features: Vec<&'static str> =
            pipeline.feature_info().iter().map(|info| info.id).collect();
        let tilemap = features
            .iter()
            .position(|id| *id == "acacia::tilemap")
            .expect("runtime 2D group should register tilemap rendering");
        let sprite = features
            .iter()
            .position(|id| *id == "acacia::render2d")
            .expect("runtime 2D group should register sprite rendering");

        assert!(
            tilemap < sprite,
            "runtime 2D group must render tilemaps before sprites; features: {features:?}"
        );
    }

    #[cfg(all(
        feature = "acacia-render2d",
        feature = "acacia-ui",
        feature = "acacia-video",
        not(feature = "server")
    ))]
    #[test]
    fn runtime_2d_only_tail_targets_graph_output() {
        let config = runtime_2d_config();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        plugins::base::add_platform_plugins_before_render_core(&mut app, &config);
        app.add_plugin(acacia_render::RenderCorePlugin);
        plugins::render::add_2d_render_pipeline(&mut app);
        plugins::packages::apply_runtime_config(&mut app, &config);
        plugins::tail::add_2d_tail_plugins(&mut app, &config);

        let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        assert!(
            ids.iter().any(|id| *id == "acacia::video_cutscene"),
            "2D-only runtime tail must install video cutscene pass, got {ids:?}"
        );
        assert!(
            ids.iter().any(|id| *id == "acacia::ui_overlay"),
            "2D-only runtime tail must install UI overlay pass, got {ids:?}"
        );
        pipeline
            .validate()
            .unwrap_or_else(|errors| panic!("2D-only runtime pipeline must validate: {errors:?}"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_2d_only_skips_project_renderer_merge() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn fake_apply() -> i32 {
            APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        APPLY_CALLS.store(0, Ordering::SeqCst);
        let config = runtime_2d_config();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: Some(fake_apply),
        });

        apply_project_renderer_merge(&mut world, &config);

        assert_eq!(
            APPLY_CALLS.load(Ordering::SeqCst),
            0,
            "2D-only runtimes must not merge 3D renderer assets into the 2D pipeline"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn runtime_3d_applies_project_renderer_merge() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static APPLY_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn fake_apply() -> i32 {
            APPLY_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        APPLY_CALLS.store(0, Ordering::SeqCst);
        let config = runtime_3d_config();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: Some(fake_apply),
        });

        apply_project_renderer_merge(&mut world, &config);

        assert_eq!(
            APPLY_CALLS.load(Ordering::SeqCst),
            1,
            "3D runtimes must still merge the authored renderer asset"
        );
    }

    #[cfg(all(feature = "acacia-video", not(feature = "server")))]
    #[test]
    fn platform_plugins_register_video_player_descriptor() {
        // The data-only plugin assembly every boot path runs before loading the
        // startup scene must register the `VideoPlayer` descriptor, or a built
        // game silently drops a `VideoPlayer` node at canonicalization and the
        // whole startup-scene load aborts with `UnknownComponent`.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let config = runtime_config_with_packages(&[
            "acacia-core",
            "acacia-input",
            "acacia-ui",
            "acacia-audio",
            "acacia-video",
        ]);
        plugins::base::add_platform_plugins_before_render_core(&mut app, &config);

        let registry = app
            .world
            .get_resource::<acacia_node::NodeComponentRegistry>()
            .expect("NodePlugin installs the component registry");
        assert!(
            registry.get_by_name("VideoPlayer").is_some(),
            "a shipped runtime must register the VideoPlayer descriptor so a \
             scene authored with one loads instead of failing"
        );

        // Compile-time guard that the runtime enables acacia-video's `ui`
        // feature, not just `world`. The `ui` module -- and these systems that
        // drive the `<Video>` element -- only exist when `ui` is compiled in,
        // so if the dep ever regresses to `default-features = false, features =
        // ["world"]`, this reference stops compiling and the regression is
        // caught here. (acacia-video's own tests cover that the systems
        // actually register on `App`; this only pins the feature on for the
        // shipped runtime.)
        let _ui_systems = (
            acacia_video::ui::ui_video_system,
            acacia_video::ui::video_ui_bind_system,
        );
    }

    #[cfg(all(
        feature = "acacia-render3d",
        feature = "acacia-ui",
        feature = "acacia-video"
    ))]
    #[test]
    fn platform_tail_splices_video_cutscene_under_ui_overlay() {
        // Mirror a render-capable boot: a `RenderPipeline` with tonemap/composite
        // (UnlitPlugin), the UI overlay (UiPlugin), then the cutscene splice.
        // The cutscene feature must land before `ui_overlay` so a CameraNearPlane
        // video draws over the scene but under the HUD.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_render::RenderGraphPlugin);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_ui::UiPlugin);
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());

        let pipeline = app
            .world
            .get_resource::<acacia_render::RenderPipeline>()
            .expect("RenderGraphPlugin installs the pipeline");
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        let cutscene = ids.iter().position(|id| *id == "acacia::video_cutscene");
        let ui = ids.iter().position(|id| *id == "acacia::ui_overlay");
        assert!(
            cutscene.is_some(),
            "the runtime tail must splice the video cutscene feature, got {ids:?}"
        );
        assert!(
            cutscene < ui,
            "the cutscene must draw under the UI overlay, got {ids:?}"
        );
    }

    #[test]
    fn attach_pending_managed_scripts_consumes_pending_fields() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });

        let entity = world.spawn();
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
        pending
            .scripts
            .insert("Game.Scripts.Spawned".to_string(), Vec::new());
        world.add_component(entity, pending);

        attach_pending_managed_scripts(&mut world);
        assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
        assert!(
            world
                .get_component::<acacia_ecs::PendingScriptFields>(entity)
                .is_none(),
            "pending script fields must be consumed by the attach pass"
        );

        // The per-frame drain must not re-enter managed code once consumed.
        attach_pending_managed_scripts(&mut world);
        assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn attach_pending_managed_scripts_syncs_authored_field_blob() {
        use std::alloc::Layout;
        use std::sync::Mutex;

        static SYNCED_BLOB: Mutex<Option<Vec<u8>>> = Mutex::new(None);

        const SCRIPT_NAME: &str = "Game.Scripts.Spawned";
        const ASSET_ID: &str = "00000000-0000-0000-0000-000000000001";

        unsafe extern "C" fn fake_enter(
            buf_ptr: *const u8,
            _buf_len: i32,
            out_buf_ptr: *mut *mut u8,
            out_buf_len: *mut i32,
        ) -> i32 {
            let entity_bits = unsafe { *(buf_ptr as *const u64) };
            let type_id = script_type_id_from_name(SCRIPT_NAME);
            let mut response = vec![0u8; 32];
            response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
            response[8..16].copy_from_slice(&type_id.to_le_bytes());
            response[16..24].copy_from_slice(&1234u64.to_le_bytes());
            let ptr = response.as_mut_ptr();
            std::mem::forget(response);
            unsafe {
                *out_buf_ptr = ptr;
                *out_buf_len = 32;
            }
            1
        }
        unsafe extern "C" fn fake_free(ptr: *mut u8) {
            if !ptr.is_null() {
                unsafe {
                    drop(Vec::from_raw_parts(ptr, 32, 32));
                }
            }
        }
        unsafe extern "C" fn fake_sync_from_ecs(
            _gc_handle: u64,
            blob_ptr: *const u8,
            blob_size: u32,
        ) {
            let bytes =
                unsafe { std::slice::from_raw_parts(blob_ptr, blob_size as usize) }.to_vec();
            *SYNCED_BLOB.lock().unwrap() = Some(bytes);
        }

        *SYNCED_BLOB.lock().unwrap() = None;

        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });

        let type_id = acacia_ecs::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
        let script_component_id = acacia_core::ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            script_component_id,
            Layout::new::<acacia_ecs::ScriptSlot>(),
            None,
            None,
            "ScriptSlot",
        );
        let blob_component_id = acacia_core::ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            blob_component_id,
            Layout::from_size_align(16, 1).unwrap(),
            None,
            None,
            "ScriptFieldBlob",
        );

        let mut script_types = acacia_ecs::ScriptTypeMap::new();
        script_types.register(
            type_id,
            SCRIPT_NAME.to_string(),
            acacia_ecs::CallbackMask::NONE,
            script_component_id,
        );
        script_types.register_field_blob(type_id, blob_component_id, 16, 16);
        world.insert_resource(script_types);

        let mut field_map = acacia_scripting::field_map::FieldMapResource::from_entries(vec![
            acacia_scripting::field_map::FieldBlobEntry {
                type_id: type_id.0,
                blob_size: 16,
                blob_alignment: 16,
                fields: vec![acacia_scripting::field_map::FieldEntry {
                    type_tag: acacia_scripting::field_map::FIELD_TAG_ASSET_REF,
                    ecs_offset: 0,
                    name: "MusicLoop".to_string(),
                }],
                dynamic_fields: Vec::new(),
            },
        ]);
        field_map.register_name(SCRIPT_NAME.to_string(), type_id.0);
        world.insert_resource(field_map);

        let mut dispatcher = acacia_scripting::dispatch::ScriptDispatcher::new();
        dispatcher.on_sync_from_ecs = Some(fake_sync_from_ecs);
        world.insert_resource(dispatcher);

        let entity = world.spawn();
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
        pending.scripts.insert(
            SCRIPT_NAME.to_string(),
            format!("MusicLoop = \"{ASSET_ID}\"\n").into_bytes(),
        );
        world.add_component(entity, pending);

        let report = attach_pending_managed_scripts_report(&mut world);

        assert_eq!(report.attempted, 1);
        assert_eq!(report.attached, 1);
        assert_eq!(report.failed, 0);
        assert!(
            world
                .get_component::<acacia_ecs::PendingScriptFields>(entity)
                .is_none(),
            "pending script fields must still be consumed after attach"
        );
        let expected = uuid::Uuid::parse_str(ASSET_ID).unwrap();
        assert_eq!(
            SYNCED_BLOB.lock().unwrap().as_deref(),
            Some(expected.as_bytes().as_slice()),
            "attached script must receive authored field bytes during SyncFromEcs"
        );
    }

    #[test]
    fn attach_pending_managed_scripts_reports_zero_created_as_failed() {
        unsafe extern "C" fn fake_enter(
            _buf_ptr: *const u8,
            _buf_len: i32,
            _out_buf_ptr: *mut *mut u8,
            _out_buf_len: *mut i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });

        let entity = world.spawn();
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
        pending
            .scripts
            .insert("Game.Scripts.Spawned".to_string(), Vec::new());
        world.add_component(entity, pending);

        let report = attach_pending_managed_scripts_report(&mut world);
        assert_eq!(report.attempted, 1);
        assert_eq!(report.attached, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(report.attempted_names, vec!["Game.Scripts.Spawned"]);
        assert_eq!(
            report.failed_details,
            vec![format!(
                "Game.Scripts.Spawned on entity {entity_bits:#x}: managed play enter did not return an instance"
            )]
        );
    }

    #[test]
    fn attach_pending_managed_scripts_names_native_attach_failures() {
        unsafe extern "C" fn fake_enter(
            buf_ptr: *const u8,
            _buf_len: i32,
            out_buf_ptr: *mut *mut u8,
            out_buf_len: *mut i32,
        ) -> i32 {
            let entity_bits = unsafe { *(buf_ptr as *const u64) };
            let type_id = script_type_id_from_name("Game.Scripts.Spawned");
            let mut response = vec![0u8; 32];
            response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
            response[8..16].copy_from_slice(&type_id.to_le_bytes());
            response[16..24].copy_from_slice(&1234u64.to_le_bytes());
            response[24] = 0;
            let ptr = response.as_mut_ptr();
            std::mem::forget(response);
            unsafe {
                *out_buf_ptr = ptr;
                *out_buf_len = 32;
            }
            1
        }
        unsafe extern "C" fn fake_free(ptr: *mut u8) {
            if !ptr.is_null() {
                unsafe {
                    drop(Vec::from_raw_parts(ptr, 32, 32));
                }
            }
        }

        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_scripting::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            exit: None,
            free: fake_free,
            apply_project_renderer: None,
        });
        world.insert_resource(acacia_scripting::dispatch::ScriptDispatcher::new());

        let entity = world.spawn();
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        world.register_component::<acacia_ecs::PendingScriptFields>("PendingScriptFields");
        let mut pending = acacia_ecs::PendingScriptFields::default();
        pending
            .scripts
            .insert("Game.Scripts.Spawned".to_string(), Vec::new());
        world.add_component(entity, pending);

        let report = attach_pending_managed_scripts_report(&mut world);
        assert_eq!(report.attempted, 1);
        assert_eq!(report.attached, 0);
        assert_eq!(report.failed, 1);
        assert_eq!(
            report.failed_details,
            vec![format!(
                "Game.Scripts.Spawned on entity {entity_bits:#x}: ScriptNotFound: script type not registered"
            )]
        );
    }

    #[test]
    fn persistence_protection_defaults_to_disabled() {
        let config = RuntimeConfig::default();
        let protection = persistence_protection_from_config(&config).unwrap();
        assert!(protection.is_none());
    }

    #[test]
    fn persistence_protection_requires_configured_secret() {
        let config = RuntimeConfig {
            persistence_encryption: "aes-256-gcm".to_string(),
            persistence_integrity: "hmac-sha256".to_string(),
            persistence_secret_key_env: Some("ACACIA_TEST_MISSING_SAVE_KEY".to_string()),
            ..RuntimeConfig::default()
        };

        let err = persistence_protection_from_config(&config).unwrap_err();
        assert!(err.to_string().contains("is not set"));
    }

    #[test]
    fn persistence_protection_accepts_env_secret() {
        std::env::set_var("ACACIA_TEST_PRESENT_SAVE_KEY", "test-secret");
        let config = RuntimeConfig {
            persistence_encryption: "aes_256_gcm".to_string(),
            persistence_integrity: "hmac_sha256".to_string(),
            persistence_secret_key_env: Some("ACACIA_TEST_PRESENT_SAVE_KEY".to_string()),
            ..RuntimeConfig::default()
        };

        let protection = persistence_protection_from_config(&config).unwrap();
        assert!(protection.is_some());
        std::env::remove_var("ACACIA_TEST_PRESENT_SAVE_KEY");
    }

    #[test]
    fn native_plugins_table_parses_into_map() {
        let toml = "[native_plugins]\nfoo = \"plugins/libfoo.dylib\"\n";
        let config: RuntimeConfig = toml::from_str(toml).expect("config should parse");
        assert_eq!(
            config.native_plugins.get("foo").map(String::as_str),
            Some("plugins/libfoo.dylib")
        );
    }

    #[test]
    fn runtime_config_rejects_startup_scene() {
        let toml = "startup_scene = \"worlds/main.bin\"\n";
        let result = toml::from_str::<RuntimeConfig>(toml);
        assert!(result.is_err());
    }

    // Builds the sibling acacia-dylib `test-plugin` fixture (manifest name
    // `test_plugin`, exports `add`/`get_value`) and returns its compiled dylib
    // path. Mirrors crates/acacia-dylib/tests/phase_gate.rs:5-27.
    fn build_fixture() -> std::path::PathBuf {
        let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-dylib/tests/fixtures/test-plugin");

        let cargo = env!("CARGO");
        let output = std::process::Command::new(cargo)
            .arg("build")
            .current_dir(&fixture_dir)
            .output()
            .expect("failed to run cargo build");

        assert!(
            output.status.success(),
            "cargo build failed for test-plugin fixture:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        acacia_dylib::dylib_output_path(&fixture_dir, "test-plugin", "debug")
    }

    static PLUGIN_REGISTER_LOG: std::sync::Mutex<Vec<(String, String)>> =
        std::sync::Mutex::new(Vec::new());

    // SAFETY: caller passes valid UTF-8 byte slices whose pointers live for the
    // duration of the call (matches the real notifier contract).
    unsafe extern "C" fn mock_register(
        name_ptr: *const u8,
        name_len: i32,
        path_ptr: *const u8,
        path_len: i32,
    ) {
        let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
            .unwrap()
            .to_string();
        let path = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len as usize))
            .unwrap()
            .to_string();
        PLUGIN_REGISTER_LOG.lock().unwrap().push((name, path));
    }

    #[test]
    fn load_native_plugins_loads_and_notifies() {
        let built = build_fixture();
        let filename = acacia_dylib::dylib_filename("test-plugin");

        let data_dir = tempfile::tempdir().expect("tempdir should be created");
        let plugins_dir = data_dir.path().join("plugins");
        std::fs::create_dir_all(&plugins_dir).expect("plugins dir should be created");
        std::fs::copy(&built, plugins_dir.join(&filename)).expect("dylib copy should succeed");

        let rel_path = format!("plugins/{filename}");
        let mut map = std::collections::HashMap::new();
        map.insert("test_plugin".to_string(), rel_path);

        PLUGIN_REGISTER_LOG.lock().unwrap().clear();
        let mut app = App::new();
        app.world
            .insert_resource(acacia_app::app::PluginLibraryNotifier {
                register: Some(mock_register),
                unregister: None,
            });

        load_native_plugins(&mut app, data_dir.path(), &map);

        assert!(
            app.world
                .get_resource::<acacia_app::app::DylibRegistry>()
                .expect("DylibRegistry should exist after loading")
                .is_loaded("test_plugin"),
            "test_plugin should be loaded in the registry"
        );

        let log = PLUGIN_REGISTER_LOG.lock().unwrap();
        assert_eq!(log.len(), 1, "exactly one plugin should be registered");
        assert_eq!(log[0].0, "test_plugin");
        assert!(
            log[0].1.ends_with(&filename),
            "registered path should end with the dylib filename, got {:?}",
            log[0].1
        );
        assert!(
            std::path::Path::new(&log[0].1).is_absolute(),
            "registered path should be absolute, got {:?}",
            log[0].1
        );
    }
}
