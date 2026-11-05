use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_app::{App, MinimalPlugins};
use acacia_scripting_core::{
    ManagedLifecycleRegistry, ManagedScriptStore, PendingScriptFields, ScriptTypeMap,
    field_tlv::{AuthoredValue, encode_fields},
    script_host::ScriptTypeId,
};

use super::fixture::{BuiltManagedFixture, ScopedEnvironment};
use crate::scenario::reviewed_managed::{
    ManagedClockArtifact, ManagedProducerArtifact, ManagedTeardownArtifact,
};

pub(super) const FIELD_SCRIPT_NAME: &str = "AcaciaAcceptance.ManagedRuntime.FieldBoundaryProbe";
pub(super) const FIELD_SCRIPT_TYPE_ID: u64 = 0xff9c_537a_cb73_adec;
pub(super) const LIFECYCLE_SCRIPT_NAME: &str = "AcaciaAcceptance.ManagedRuntime.LifecycleProbe";
pub(super) const LIFECYCLE_SCRIPT_TYPE_ID: u64 = 0x3837_a537_ba14_0b48;

const EVIDENCE_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_EVIDENCE_PATH";

pub(super) struct ManagedRuntimeHarness {
    pub(super) fixture: BuiltManagedFixture,
    pub(super) app: App,
    clock: ManagedClockArtifact,
    evidence_path: PathBuf,
    finished: bool,
    _field_map_environment: ScopedEnvironment,
    _evidence_environment: ScopedEnvironment,
}

impl ManagedRuntimeHarness {
    pub(super) fn open(root: &Path, clock: ManagedClockArtifact) -> Self {
        acacia_runtime::retain_managed_pinvoke_exports();
        let fixture = BuiltManagedFixture::build(root);
        let evidence_path = root.join("managed-runtime-observation.bin");
        if evidence_path.exists() {
            fs::remove_file(&evidence_path).expect("remove stale managed observation");
        }
        let field_map_environment = ScopedEnvironment::set(
            "ACACIA_MANAGED_FIELD_MAP_PATH",
            fixture.field_map().as_os_str(),
        );
        let evidence_environment = ScopedEnvironment::set(EVIDENCE_ENV, evidence_path.as_os_str());

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
        acacia_runtime::install_pending_script_attach_pass(&mut app);
        if let ManagedClockArtifact::FixedSeconds { seconds_bits } = clock {
            app.add_resource(acacia_ecs::FixedTimestep::with_fixed_delta(f32::from_bits(
                seconds_bits,
            )));
        }

        Self {
            fixture,
            app,
            clock,
            evidence_path,
            finished: false,
            _field_map_environment: field_map_environment,
            _evidence_environment: evidence_environment,
        }
    }

    pub(super) fn update_controlled_frame(&mut self) {
        let ManagedClockArtifact::FixedSeconds { seconds_bits } = self.clock else {
            panic!("managed fixed-frame update requires an installed fixed clock");
        };
        let seconds = f32::from_bits(seconds_bits);
        self.app
            .world
            .resource_mut::<acacia_app::Time>()
            .advance_seconds_before_schedule(seconds);
        let fixed = self.app.world.resource_mut::<acacia_ecs::FixedTimestep>();
        assert_eq!(fixed.fixed_delta_secs.to_bits(), seconds_bits);
        fixed.delta_secs = seconds;
        self.app.update();
        assert_eq!(
            self.app
                .world
                .resource::<acacia_app::Time>()
                .delta_secs()
                .to_bits(),
            seconds_bits
        );
        let fixed = self.app.world.resource::<acacia_ecs::FixedTimestep>();
        assert_eq!(fixed.fixed_delta_secs.to_bits(), seconds_bits);
        assert_eq!(fixed.delta_secs.to_bits(), seconds_bits);
    }

    pub(super) fn stage_script(
        &mut self,
        script_name: &str,
        authored: &[(String, AuthoredValue)],
    ) -> acacia_core::Entity {
        assert!(!acacia_runtime::managed_play_is_loaded(&self.app.world));
        let entity = acacia_node::create_node(&mut self.app.world, acacia_node::NodeDimension::D3);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields(script_name.to_owned(), encode_fields(authored));
        PendingScriptFields::register(&mut self.app.world);
        self.app.world.add_component(entity, pending);
        entity
    }

    pub(super) fn setup(&mut self) {
        let loaded = acacia_runtime::setup_managed_play(&mut self.app, &self.fixture.scripts_dir())
            .expect("initialize production managed play");
        assert!(loaded, "managed fixture must install one CoreCLR session");
        assert!(acacia_runtime::managed_play_is_loaded(&self.app.world));
    }

    pub(super) fn producer(&self) -> ManagedProducerArtifact {
        self.fixture.producer()
    }

    pub(super) fn evidence_bytes(&self) -> Vec<u8> {
        fs::read(&self.evidence_path).unwrap_or_else(|error| {
            panic!(
                "read managed fixture observation {}: {error}",
                self.evidence_path.display()
            )
        })
    }

    pub(super) fn type_id(&self, name: &str, expected: u64) -> ScriptTypeId {
        let field_map = self
            .app
            .world
            .resource::<acacia_scripting_core::field_map::FieldMapResource>();
        let entry = field_map
            .get_by_name(name)
            .expect("managed script must have field-map identity");
        assert_eq!(entry.type_id, expected);
        let registered = self.app.world.resource::<ScriptTypeMap>();
        assert_eq!(
            registered
                .active_info(ScriptTypeId(expected))
                .expect("managed script must be registered")
                .name,
            name
        );
        ScriptTypeId(expected)
    }

    pub(super) fn readiness(&self) -> (bool, bool, bool, bool) {
        let managed_play_loaded = acacia_runtime::managed_play_is_loaded(&self.app.world);
        let script_dispatch_ready = self
            .app
            .world
            .get_resource::<acacia_script_cs::dispatch::ScriptDispatcher>()
            .is_some_and(|dispatcher| dispatcher.dispatch_packet.is_some());
        let data_dispatch_ready = self
            .app
            .world
            .get_resource::<acacia_script_cs::data_dispatch::DataDispatcher>()
            .is_some_and(|dispatcher| {
                dispatcher.load.is_some()
                    && dispatcher.evict.is_some()
                    && dispatcher.reload.is_some()
            });
        let play_dispatch_ready = self
            .app
            .world
            .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
            .is_some();
        (
            managed_play_loaded,
            script_dispatch_ready,
            data_dispatch_ready,
            play_dispatch_ready,
        )
    }

    pub(super) fn finish(mut self, expected_detached: usize) -> ManagedTeardownArtifact {
        let detached = acacia_runtime::teardown_managed_play(&mut self.app.world)
            .expect("tear down production managed play");
        assert_eq!(detached, expected_detached);
        let artifact = teardown_projection(&self.app, detached);
        self.finished = true;
        artifact
    }
}

impl Drop for ManagedRuntimeHarness {
    fn drop(&mut self) {
        if !self.finished && acacia_runtime::managed_play_is_loaded(&self.app.world) {
            let _ = acacia_runtime::teardown_managed_play(&mut self.app.world);
        }
    }
}

fn teardown_projection(app: &App, detached_scripts: usize) -> ManagedTeardownArtifact {
    ManagedTeardownArtifact {
        detached_scripts,
        managed_play_loaded: acacia_runtime::managed_play_is_loaded(&app.world),
        script_dispatch_ready: app
            .world
            .get_resource::<acacia_script_cs::dispatch::ScriptDispatcher>()
            .is_some_and(|dispatcher| dispatcher.dispatch_packet.is_some()),
        data_dispatch_present: app
            .world
            .get_resource::<acacia_script_cs::data_dispatch::DataDispatcher>()
            .is_some(),
        play_dispatch_present: app
            .world
            .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
            .is_some(),
        managed_store_entries: app
            .world
            .get_resource::<ManagedScriptStore>()
            .map_or(0, |store| store.len()),
        script_registration_staged: app
            .world
            .get_resource::<ScriptTypeMap>()
            .is_some_and(|types| types.registration_set_active()),
        lifecycle_registration_staged: app
            .world
            .get_resource::<ManagedLifecycleRegistry>()
            .is_some_and(|registry| registry.registration_set_active()),
    }
}
