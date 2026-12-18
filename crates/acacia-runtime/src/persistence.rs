use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::time::Duration;

use acacia_app::App;
use acacia_core::PersistenceError;

use crate::RuntimeConfig;

pub(crate) fn configure_persistence(
    app: &mut App,
    config: &RuntimeConfig,
    #[cfg(feature = "project-tests")] user_root: Option<&Path>,
) -> Result<(), PersistenceError> {
    #[cfg(not(feature = "project-tests"))]
    let user_root: Option<&Path> = None;
    install_persistence(app, config, user_root)
}

/// The save data a player of a project that is not packed keeps: where the
/// packed player of the same project keeps it, and protected the same way.
#[cfg(not(target_arch = "wasm32"))]
pub struct PlayerPersistence {
    config: RuntimeConfig,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlayerPersistence {
    /// The save data of the project named `project_name`, with the
    /// persistence settings its build bakes into the player.
    pub fn new(
        project_name: String,
        max_save_slots: u32,
        encryption: String,
        integrity: String,
        secret_key_env: Option<String>,
    ) -> Self {
        Self {
            config: RuntimeConfig {
                project_name,
                max_save_slots,
                persistence_encryption: encryption,
                persistence_integrity: integrity,
                persistence_secret_key_env: secret_key_env,
                ..RuntimeConfig::default()
            },
        }
    }

    /// Where the save data is kept: in `user_root` when the host names one,
    /// otherwise in the platform's data directory under the project's name.
    pub fn root(&self, user_root: Option<&Path>) -> Result<PathBuf, PersistenceError> {
        save_root(&self.config, user_root)
    }

    /// Install the save data in `app`, as the player does before its world
    /// loads.
    pub fn configure(&self, app: &mut App, user_root: Option<&Path>) -> Result<(), PersistenceError> {
        install_persistence(app, &self.config, user_root)
    }
}

fn app_name(config: &RuntimeConfig) -> &str {
    if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_root(config: &RuntimeConfig, user_root: Option<&Path>) -> Result<PathBuf, PersistenceError> {
    match user_root {
        Some(root) => Ok(root.to_owned()),
        None => acacia_storage::FilesystemBackend::for_app(app_name(config)).map(|backend| backend.root().to_owned()),
    }
}

fn install_persistence(
    app: &mut App,
    config: &RuntimeConfig,
    user_root: Option<&Path>,
) -> Result<(), PersistenceError> {
    #[cfg(target_arch = "wasm32")]
    {
        let user_namespace = user_root.map(|root| root.to_string_lossy());
        let namespace = user_namespace.as_deref().unwrap_or(app_name(config));
        let encryption = config
            .persistence_encryption
            .parse::<acacia_storage::PersistenceEncryption>()?;
        let integrity = config
            .persistence_integrity
            .parse::<acacia_storage::PersistenceIntegrity>()?;
        if encryption != acacia_storage::PersistenceEncryption::None
            || integrity != acacia_storage::PersistenceIntegrity::None
        {
            return Err(PersistenceError::ProtectionUnsupported);
        }
        let save_system = acacia_storage::SaveSystem::browser(namespace, config.max_save_slots);
        install_persistence_resources(app, save_system);
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let protection = persistence_protection_from_config(config)?;
        let backend = acacia_storage::FilesystemBackend::new(save_root(config, user_root)?);
        let save_system = match protection {
            Some(protection) => acacia_storage::SaveSystem::new(
                acacia_storage::ProtectedBackend::new(backend, protection),
                config.max_save_slots,
            ),
            None => acacia_storage::SaveSystem::new(backend, config.max_save_slots),
        };
        install_persistence_resources(app, save_system);
        Ok(())
    }
}

pub(crate) fn install_persistence_resources(app: &mut App, save_system: acacia_storage::SaveSystem) {
    let options = save_system.options();
    let registry = save_system.persistence_registry();
    #[cfg(feature = "scripting-rs")]
    for schema in acacia_script_host::collect_linked_options_schemas() {
        if let Some(type_id) = schema.options_type_id {
            let _ = registry.register_options_schema(type_id, schema);
        }
    }
    app.world.insert_resource(save_system);
    app.world.insert_resource(options);
    app.world.insert_resource(registry);
    app.add_system(acacia_ecs::Phase::LateUpdate, tick_auto_save_system);
    app.add_system(acacia_ecs::Phase::LateUpdate, flush_on_focus_loss_system);
    #[cfg(target_arch = "wasm32")]
    {
        app.add_system(acacia_ecs::Phase::LateUpdate, drain_persistence_system);
        drain_on_page_hide(app.world.resource::<acacia_storage::SaveSystem>().clone());
    }
    app.add_system(acacia_ecs::Phase::LateUpdate, report_failed_writes_system);
    app.add_shutdown_hook("persistence", flush_persistence);
    #[cfg(feature = "scripting-rs")]
    register_script_persistence_seam();
}

/// How long exit waits for the store to finish the save operations already
/// started; a disk that takes longer fails the hook instead of holding exit.
const SHUTDOWN_FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// How long losing focus waits for the store: the platform may suspend or
/// kill a backgrounded app soon after, but a frame must not stall long on
/// a slow disk.
const FOCUS_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// Persistence installs before the script runtimes, and shutdown hooks run
/// in reverse, so this runs after every script's `OnDestroy` and writes the
/// saves those make.
fn flush_persistence(world: &mut acacia_ecs::World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let Some(save_system) = world
        .get_resource::<acacia_storage::SaveSystem>()
        .map(|saves| (*saves).clone())
    else {
        return Ok(());
    };
    let flushed = save_system.flush(SHUTDOWN_FLUSH_TIMEOUT);
    report_failed_writes(&save_system);
    flushed.map_err(Into::into)
}

/// Log the store's failed async writes: a script that dropped its task
/// would never learn of them otherwise.
fn report_failed_writes(save_system: &acacia_storage::SaveSystem) {
    for error in save_system.take_failed_writes() {
        tracing::warn!("a save write failed: {error}");
    }
}

fn report_failed_writes_system(save_system: Option<acacia_ecs::Res<'_, acacia_storage::SaveSystem>>) {
    if let Some(save_system) = save_system {
        report_failed_writes(&save_system);
    }
}

/// When the application loses focus, write what the store still holds: the
/// OS may kill a backgrounded app without running the shutdown hooks. With
/// nothing queued the flush returns at once.
fn flush_on_focus_loss_system(
    focus: acacia_ecs::EventReader<'_, acacia_app::app::ApplicationFocusEvent>,
    save_system: Option<acacia_ecs::Res<'_, acacia_storage::SaveSystem>>,
) {
    let Some(save_system) = save_system else {
        return;
    };
    if !focus.read().iter().any(|event| !event.focused) {
        return;
    }
    if let Err(error) = save_system.flush(FOCUS_FLUSH_TIMEOUT) {
        tracing::warn!("flushing saves on focus loss failed: {error}");
    }
    report_failed_writes(&save_system);
}

/// How long the end of a web frame spends on the store's queued writes;
/// what is left runs at the next frame's end.
#[cfg(target_arch = "wasm32")]
const WEB_DRAIN_TIMEOUT: Duration = Duration::from_millis(4);

/// The web has no worker thread: the store keeps its operations queued, so
/// the saves of one frame merge into one write, and this runs them at the
/// end of the frame.
#[cfg(target_arch = "wasm32")]
fn drain_persistence_system(save_system: Option<acacia_ecs::Res<'_, acacia_storage::SaveSystem>>) {
    let Some(save_system) = save_system else {
        return;
    };
    let _ = save_system.flush(WEB_DRAIN_TIMEOUT);
}

/// A page that is being hidden or closed may not run another frame, so the
/// queue is drained once more then, with the focus bound.
#[cfg(target_arch = "wasm32")]
fn drain_on_page_hide(save_system: acacia_storage::SaveSystem) {
    use wasm_bindgen::JsCast;

    let Some(window) = web_sys::window() else {
        return;
    };
    let on_page_hide = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
        if let Err(error) = save_system.flush(FOCUS_FLUSH_TIMEOUT) {
            tracing::warn!("draining saves on page hide failed: {error}");
        }
    });
    if window
        .add_event_listener_with_callback("pagehide", on_page_hide.as_ref().unchecked_ref())
        .is_ok()
    {
        on_page_hide.forget();
    }
}

fn tick_auto_save_system(
    time: Option<acacia_ecs::Res<'_, acacia_app::Time>>,
    save_system: Option<acacia_ecs::Res<'_, acacia_storage::SaveSystem>>,
) {
    let (Some(time), Some(save_system)) = (time, save_system) else {
        return;
    };
    let delta_seconds = time.delta_secs();
    if delta_seconds <= 0.0 {
        return;
    }
    if let Err(error) = save_system.tick_auto_save(delta_seconds) {
        tracing::warn!("auto-save failed: {error}");
    }
}

#[cfg(feature = "scripting-rs")]
mod script_seam {
    use std::collections::BTreeMap;

    use acacia_core::{
        OptionsChangedHandle, PersistenceError, PersistenceTypeSchema, RawAutoSaveConfig, SaveDocument, SaveSlotInfo,
        SaveStorageStatus, SaveTask,
    };
    use acacia_ecs::World;
    use acacia_script_host::{ctx::PersistenceSeam, ctx::PersistenceSeamFunctions, ctx::RawOptionsChangedHandler};
    use acacia_storage::{Options, PersistenceRegistry, SaveSystem};

    fn with_save_system<R>(
        world: &World,
        operation: impl FnOnce(&SaveSystem) -> Result<R, PersistenceError>,
    ) -> Result<R, PersistenceError> {
        let saves = world
            .get_resource::<SaveSystem>()
            .map(|saves| (*saves).clone())
            .ok_or(PersistenceError::NotConfigured)?;
        operation(&saves)
    }

    fn with_options<R>(
        world: &World,
        operation: impl FnOnce(&Options) -> Result<R, PersistenceError>,
    ) -> Result<R, PersistenceError> {
        let options = world
            .get_resource::<Options>()
            .map(|options| (*options).clone())
            .ok_or(PersistenceError::NotConfigured)?;
        operation(&options)
    }

    fn with_registry<R>(
        world: &World,
        operation: impl FnOnce(&PersistenceRegistry) -> Result<R, PersistenceError>,
    ) -> Result<R, PersistenceError> {
        let registry = world
            .get_resource::<PersistenceRegistry>()
            .map(|registry| (*registry).clone())
            .ok_or(PersistenceError::NotConfigured)?;
        operation(&registry)
    }

    fn write_save(
        world: &World,
        slot: u32,
        data: &[u8],
        metadata: &BTreeMap<String, String>,
    ) -> Result<(), PersistenceError> {
        with_save_system(world, |saves| saves.write_raw(slot, data.to_vec(), metadata.clone())).map(drop)
    }

    fn read_save(world: &World, slot: u32, out: &mut SaveDocument) -> Result<bool, PersistenceError> {
        let Some(document) = with_save_system(world, |saves| saves.read_raw(slot))? else {
            return Ok(false);
        };
        *out = document;
        Ok(true)
    }

    fn save_exists(world: &World, slot: u32) -> Result<bool, PersistenceError> {
        with_save_system(world, |saves| saves.exists(slot))
    }

    fn delete_slot(world: &World, slot: u32) -> Result<(), PersistenceError> {
        with_save_system(world, |saves| saves.delete_slot(slot))
    }

    fn list_slots(world: &World, out: &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError> {
        *out = with_save_system(world, SaveSystem::list_slots)?;
        Ok(())
    }

    fn get_storage_status(world: &World) -> SaveStorageStatus {
        match world.get_resource::<SaveSystem>() {
            Some(saves) => saves.get_storage_status(),
            None => SaveStorageStatus::unavailable(PersistenceError::NotConfigured.to_string()),
        }
    }

    fn configure_auto_save(world: &World, config: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError> {
        with_save_system(world, |saves| saves.configure_auto_save_raw(config))
    }

    fn write_save_async(
        world: &World,
        slot: u32,
        data: Vec<u8>,
        metadata: BTreeMap<String, String>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        with_save_system(world, |saves| saves.write_raw_async(slot, data, metadata))
    }

    fn read_save_async(world: &World, slot: u32) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError> {
        with_save_system(world, |saves| saves.read_raw_async(slot))
    }

    fn list_slots_async(world: &World) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        with_save_system(world, SaveSystem::list_slots_async)
    }

    fn exists_async(world: &World, slot: u32) -> Result<SaveTask<bool>, PersistenceError> {
        with_save_system(world, |saves| saves.exists_async(slot))
    }

    fn delete_slot_async(world: &World, slot: u32) -> Result<SaveTask<()>, PersistenceError> {
        with_save_system(world, |saves| saves.delete_slot_async(slot))
    }

    fn save_options(world: &World, type_id: u64, data: Vec<u8>) -> Result<SaveTask<()>, PersistenceError> {
        with_options(world, |options| options.save_raw(type_id, data))
    }

    fn load_options(world: &World, type_id: u64, out: &mut Vec<u8>) -> Result<bool, PersistenceError> {
        let Some(data) = with_options(world, |options| options.load_raw(type_id))? else {
            return Ok(false);
        };
        *out = data;
        Ok(true)
    }

    fn on_options_changed(
        world: &World,
        type_id: u64,
        handler: RawOptionsChangedHandler,
    ) -> Result<OptionsChangedHandle, PersistenceError> {
        with_options(world, |options| Ok(options.on_changed_raw(type_id, handler)))
    }

    fn remove_options_changed(
        world: &World,
        type_id: u64,
        handle: OptionsChangedHandle,
    ) -> Result<bool, PersistenceError> {
        with_options(world, |options| Ok(options.remove_on_changed_raw(type_id, handle)))
    }

    fn register_options_schema(
        world: &World,
        type_id: u64,
        schema: PersistenceTypeSchema,
    ) -> Result<(), PersistenceError> {
        with_registry(world, |registry| registry.register_options_schema(type_id, schema))
    }

    fn register_save_schema(world: &World, schema: PersistenceTypeSchema) -> Result<(), PersistenceError> {
        with_registry(world, |registry| registry.register_save_schema(schema))
    }

    fn get_options_schemas(world: &World, out: &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError> {
        *out = with_registry(world, |registry| Ok(registry.get_options_schemas()))?;
        Ok(())
    }

    fn get_save_schemas(world: &World, out: &mut Vec<PersistenceTypeSchema>) -> Result<(), PersistenceError> {
        *out = with_registry(world, |registry| Ok(registry.get_save_schemas()))?;
        Ok(())
    }

    /// Build the runtime's [`PersistenceSeam`] backed by the world's
    /// `SaveSystem`, `Options`, and `PersistenceRegistry` resources.
    pub fn script_persistence_seam() -> PersistenceSeam {
        PersistenceSeam::new(PersistenceSeamFunctions {
            write_save,
            read_save,
            save_exists,
            delete_slot,
            list_slots,
            get_storage_status,
            configure_auto_save,
            write_save_async,
            read_save_async,
            list_slots_async,
            exists_async,
            delete_slot_async,
            save_options,
            load_options,
            on_options_changed,
            remove_options_changed,
            register_options_schema,
            register_save_schema,
            get_options_schemas,
            get_save_schemas,
        })
    }

    /// Register the runtime's [`PersistenceSeam`] with `acacia-script-rs`.
    pub fn register_script_persistence_seam() {
        acacia_script_host::ctx::register_persistence_seam(script_persistence_seam());
    }
}

#[cfg(feature = "scripting-rs")]
pub use script_seam::{register_script_persistence_seam, script_persistence_seam};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn persistence_protection_from_config(
    config: &RuntimeConfig,
) -> Result<Option<acacia_storage::PersistenceProtection>, PersistenceError> {
    let encryption = config
        .persistence_encryption
        .parse::<acacia_storage::PersistenceEncryption>()?;
    let integrity = config
        .persistence_integrity
        .parse::<acacia_storage::PersistenceIntegrity>()?;
    if encryption == acacia_storage::PersistenceEncryption::None
        && integrity == acacia_storage::PersistenceIntegrity::None
    {
        return Ok(None);
    }

    acacia_storage::PersistenceProtection::from_env(encryption, integrity, config.persistence_secret_key_env.as_deref())
        .map(Some)
}
