use acacia_app::{App, MinimalPlugins};

use crate::{
    asset_data::mount_asset_data_web,
    logging::init_logging,
    pending_scripts::attach_pending_managed_scripts,
    persistence::configure_persistence,
    plugins, retain_managed_pinvoke_exports,
    world_boot::{ensure_visible_world, load_startup_node_bytes},
    RuntimeConfig, RuntimeError,
};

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

fn web_bridge_layout(size: u32, align: u32) -> Option<std::alloc::Layout> {
    std::alloc::Layout::from_size_align(size as usize, align.max(1) as usize).ok()
}

fn apply_project_name(app: &mut App, config: &RuntimeConfig) {
    if config.project_name.is_empty() {
        return;
    }
    tracing::info!("starting Acacia project '{}'", config.project_name);
    if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
        window.title = config.project_name.clone();
    }
}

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

async fn fetch_text(url: &str) -> Result<String, RuntimeError> {
    String::from_utf8(fetch_bytes(url).await?).map_err(RuntimeError::from)
}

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

fn js_error(value: wasm_bindgen::JsValue) -> RuntimeError {
    RuntimeError::Web(format!("{value:?}"))
}

fn runtime_error_to_js(err: RuntimeError) -> wasm_bindgen::JsValue {
    wasm_bindgen::JsValue::from_str(&err.to_string())
}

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

unsafe extern "C" fn web_managed_on_awake(gc_handle: u64, entity_bits: u64) {
    js_managed_on_awake(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_begin_script_frame() {
    js_managed_begin_script_frame();
}

unsafe extern "C" fn web_managed_end_script_frame() {
    js_managed_end_script_frame();
}

unsafe extern "C" fn web_managed_on_enable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_enable(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_disable(gc_handle: u64, entity_bits: u64) {
    js_managed_on_disable(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_start(gc_handle: u64, entity_bits: u64) {
    js_managed_on_start(gc_handle, entity_bits);
}

unsafe extern "C" fn web_managed_on_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_update(gc_handle, entity_bits, delta_time);
}

unsafe extern "C" fn web_managed_on_fixed_update(
    gc_handle: u64,
    entity_bits: u64,
    fixed_delta_time: f32,
) {
    js_managed_on_fixed_update(gc_handle, entity_bits, fixed_delta_time);
}

unsafe extern "C" fn web_managed_on_late_update(gc_handle: u64, entity_bits: u64, delta_time: f32) {
    js_managed_on_late_update(gc_handle, entity_bits, delta_time);
}

unsafe extern "C" fn web_managed_on_destroy(gc_handle: u64, entity_bits: u64) {
    js_managed_on_destroy(gc_handle, entity_bits);
}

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

unsafe extern "C" fn web_managed_on_trigger(
    gc_handle: u64,
    entity_bits: u64,
    other_entity_bits: u64,
    kind: u8,
) {
    js_managed_on_trigger(gc_handle, entity_bits, other_entity_bits, kind);
}

unsafe extern "C" fn web_managed_sync_from_ecs(
    gc_handle: u64,
    blob_ptr: *const u8,
    blob_size: u32,
) {
    js_managed_sync_from_ecs(gc_handle, blob_ptr as u32, blob_size);
}

unsafe extern "C" fn web_managed_sync_to_ecs(gc_handle: u64, blob_ptr: *mut u8, blob_size: u32) {
    js_managed_sync_to_ecs(gc_handle, blob_ptr as u32, blob_size);
}

unsafe extern "C" fn web_managed_swap_events() {
    js_managed_swap_events();
}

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

unsafe extern "C" fn web_managed_play_exit() {
    js_managed_play_exit();
}

unsafe extern "C" fn web_managed_play_free(ptr: *mut u8) {
    js_managed_play_free(ptr as u32);
}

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

unsafe extern "C" fn web_managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32 {
    js_managed_data_evict(asset_id_ptr as u32, asset_id_len)
}

unsafe extern "C" fn web_managed_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    js_managed_data_reload(asset_id_ptr as u32, asset_id_len, toml_ptr as u32, toml_len)
}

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
