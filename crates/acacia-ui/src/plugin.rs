use acacia_app::{App, FrameDemand, FrameRenderMode, Plugin};
use acacia_ecs::{Phase, World};
use acacia_loader::AssetServer;
use acacia_text::{FontSystem, GlyphAtlas};
use acacia_ui_paint::{
    UIDrawList, UIDynamicFramePumps, UIDynamicImageSources, UIGpuBuffers, UIImageResolvers, UIOverlayDrawList,
    UIScreenCameraDrawList, UIWorldSpaceDrawList, insert_ui_features, install_authored_feature_constructors,
    register_ui_image_loader, ui_gpu_upload_system,
};
use acacia_window::WindowAccessibility;

use acacia_events::EngineEventQueue;
use acacia_input::INPUT_POLL_SET;
use acacia_input_core::window_feed::WINDOW_INPUT_FEED_SET;
use acacia_ui_api::motion::{TWEEN_LATE_ADVANCE_SET, UI_POST_STYLE_SET, UI_PRE_STYLE_SET, UI_STYLE_SET};

/// EarlyUpdate schedule set where UI consumes input frames and emits actions/claims.
pub const UI_EARLY_INPUT_SET: &str = "ui_early_input";
/// EarlyUpdate schedule set where the window backend applies resolved cursor commands.
pub const UI_EARLY_CURSOR_SYNC_SET: &str = "ui_early_cursor_sync";
/// LateUpdate schedule set where UI publishes updated context claims after layout.
pub const UI_LATE_CONTEXT_CLAIMS_SET: &str = "ui_late_context_claims";
/// LateUpdate schedule set where the window backend applies post-layout cursor commands.
pub const UI_LATE_CURSOR_SYNC_SET: &str = "ui_late_cursor_sync";
/// LateUpdate schedule set running UI semantics, snapshots, and motion after cursor sync.
pub const UI_POST_CURSOR_SET: &str = "ui_post_cursor";
use acacia_ui_core::css_loader::CssLoader;
use acacia_ui_mount::canvas_state::{UIDocumentAssets, UIFontAssets};
use acacia_ui_mount::element_image::{UIElementImages, ui_element_image_pump, ui_element_image_system};
use acacia_ui_mount::extension::{UIExtensionAttachments, UIMountedExtensions, ui_extension_system};
use acacia_ui_mount::mounted::UIDocumentStore;
use {
    acacia_ui_draw::ui_paint_system,
    acacia_ui_input::UIOnScreenKeyboard,
    acacia_ui_input::UIPointerCapture,
    acacia_ui_input::ensure_ui_actions_enabled,
    acacia_ui_input::publish_ui_context_claims,
    acacia_ui_input::ui_accessibility_action_system,
    acacia_ui_input::ui_event_dispatch_system,
    acacia_ui_input::ui_input_prompt_sync_system,
    acacia_ui_input::ui_input_system,
    acacia_ui_mount::UIMediaPreferences,
    acacia_ui_mount::UITextEditQueue,
    acacia_ui_mount::systems::UIFrameContext,
    acacia_ui_mount::systems::accessibility::ui_accessibility_publish_system,
    acacia_ui_mount::systems::bindings::{UIBindingChangeReaders, ui_binding_sync_system},
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system,
    acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::motion::ui_motion_frame_system,
    acacia_ui_mount::systems::popup::ui_popup_placement_system,
    acacia_ui_mount::systems::popup::ui_popup_state_system,
    acacia_ui_mount::systems::semantics::ui_semantics_system,
    acacia_ui_mount::systems::style::ui_css_load_system,
    acacia_ui_mount::systems::style::ui_css_restyle_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::surface::ui_surface_layout_system,
    acacia_ui_mount::systems::text::ui_font_asset_sync_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system,
    acacia_ui_mount::systems::ui_frame_context_system,
    acacia_ui_mount::systems::ui_selection_actions_flush_system,
    acacia_ui_mount::ui_media_preferences_system,
};

pub struct UIPlugin;

impl Plugin for UIPlugin {
    fn build(&self, app: &mut App) {
        // Idempotency guard, matching `PhysicsPlugin3D`. `App::add_plugin`
        // does not deduplicate, so an app assembled from more than one plugin
        // list can add this plugin twice, and a second `build` would push
        // every UI system into its set twice.
        // Only the default-target plugin guards -- `UIPluginWithOverlayTarget`
        // is an explicit re-target and must still run.
        if app.world.get_resource::<UIFrameContext>().is_some() {
            return;
        }
        build_ui_plugin(app, "ldr");
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UIPluginWithOverlayTarget {
    overlay_target: &'static str,
}

impl UIPlugin {
    pub fn with_overlay_target(overlay_target: &'static str) -> UIPluginWithOverlayTarget {
        UIPluginWithOverlayTarget { overlay_target }
    }
}

impl Plugin for UIPluginWithOverlayTarget {
    fn build(&self, app: &mut App) {
        build_ui_plugin(app, self.overlay_target);
    }
}

fn build_ui_plugin(app: &mut App, overlay_target: &'static str) {
    acacia_inspection::register_provider(
        &mut app.world,
        acacia_inspection::InspectionProviderFactory(crate::inspection::ui_inspection_provider),
    );
    acacia_node::plugin::SceneAssetReferences::register(&mut app.world, crate::scene_assets::collect);
    app.add_resource(UIDocumentStore::new());
    EngineEventQueue::ensure_mut(&mut app.world);
    app.add_resource(UIPointerCapture::new());
    app.add_resource(UIOnScreenKeyboard::default());
    app.add_resource(UIBindingChangeReaders::new());
    app.add_resource(acacia_ui_mount::mounted::UIPromptSync(
        acacia_ui_input::prompt::sync_instance_prompts,
    ));
    if app.world.get_resource::<UIDocumentAssets>().is_none() {
        app.add_resource(UIDocumentAssets::new());
    }
    app.add_resource(UIFontAssets::new());
    app.add_resource(UIDrawList::new());
    app.add_resource(UIOverlayDrawList::new());
    if app.world.get_resource::<FontSystem>().is_none() {
        app.add_resource(FontSystem::new());
    }
    // The plugin that inserts the atlas ends its frames, so they end once.
    if app.world.get_resource::<GlyphAtlas>().is_none() {
        app.add_resource(GlyphAtlas::new());
        app.schedule
            .add_frame_end_system(acacia_text::glyph_atlas_frame_end_system);
    }
    app.add_resource(UIGpuBuffers::default());
    app.add_resource(acacia_ui_paint::UIMaterialGpuCache::default());
    app.add_resource(UIScreenCameraDrawList::new());
    app.add_resource(UIWorldSpaceDrawList::new());
    if app.world.get_resource::<acacia_render::SortLayers>().is_none() {
        app.add_resource(acacia_render::SortLayers::defaults());
    }
    app.add_resource(UIFrameContext::default());
    if app.world.get_resource::<UIMediaPreferences>().is_none() {
        app.add_resource(UIMediaPreferences::default());
    }
    if app.world.get_resource::<UITextEditQueue>().is_none() {
        app.add_resource(UITextEditQueue::default());
    }
    if app.world.get_resource::<acacia_window::WindowInputFrames>().is_none() {
        app.add_resource(acacia_window::WindowInputFrames::default());
    }
    acacia_ui_mount::motion::ensure_property_port(&mut app.world);
    // The window backend owns this exchange where there is one; a headless or
    // editor runtime still derives and publishes into it.
    if app.world.get_resource::<WindowAccessibility>().is_none() {
        app.add_resource(WindowAccessibility::default());
    }
    if app
        .world
        .get_resource::<acacia_render::CameraViewportProviders>()
        .is_none()
    {
        app.add_resource(acacia_render::CameraViewportProviders::new());
    }
    if app.world.get_resource::<UIImageResolvers>().is_none() {
        app.add_resource(UIImageResolvers::new());
    }
    // Packages hand paint frames through this registry rather than through the
    // asset catalog; it is CPU-only, so a world assembled without a device
    // still attaches, paints and retires sources.
    if app.world.get_resource::<UIDynamicImageSources>().is_none() {
        app.add_resource(UIDynamicImageSources::new());
    }
    // Where those packages hand the frames over: upload runs each pump once
    // per frame, holding the device the package never has to name.
    if app.world.get_resource::<UIDynamicFramePumps>().is_none() {
        app.add_resource(UIDynamicFramePumps::new());
    }
    // The render textures scripts hand elements reach paint the same way.
    app.add_resource(UIElementImages::new());
    app.world
        .resource_mut::<UIDynamicFramePumps>()
        .register(ui_element_image_pump);
    // Engine packages register the behaviour of the elements they own here;
    // the driver below attaches those elements at mount and runs them.
    if app.world.get_resource::<UIMountedExtensions>().is_none() {
        app.add_resource(UIMountedExtensions::new());
    }
    if app.world.get_resource::<UIExtensionAttachments>().is_none() {
        app.add_resource(UIExtensionAttachments::new());
    }
    // Engine packages register their descriptors here; a canvas refuses to
    // mount a document that needs a package this runtime was not assembled
    // with.
    if app
        .world
        .get_resource::<acacia_ui_mount::packages::UIPackageRegistry>()
        .is_none()
    {
        app.add_resource(acacia_ui_mount::packages::UIPackageRegistry::new());
    }

    // Ensure AssetServer exists and register loaders so imported UI `NodeAsset`
    // documents (`type_name = "acacia.node.nodeasset"`), stylesheets, vectors,
    // fonts, and materials hydrate at runtime.
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        register_ui_image_loader(&mut server);
        server.register_loader(acacia_node::NodeAssetLoader);
        server.register_loader(CssLoader);
        server.register_loader(acacia_ui_core::UIVectorImageLoader);
        server.register_loader(acacia_text::FontLoader);
        server.register_loader(acacia_render::material::MaterialShaderLoader);
        server.register_loader(acacia_render::material::MaterialInstanceLoader);
    }

    acacia_ui_mount::canvas::register_canvas_components(&mut app.world);
    acacia_ui_mount::register_ui_element_components(&mut app.world);

    // Input routes in EarlyUpdate: the action stream opens a new frame once, at
    // the start of the input frame, and the semantic actions this frame's input
    // produces are published before gameplay, scripts, and C# run their
    // `Update`. Hit testing consumes the layout the player saw last frame, and
    // the LateUpdate style/layout/text passes below consume the state this pass
    // just changed. Opening the frame does not drop what the previous frames
    // published: a reader holding a cursor still sees the LateUpdate actions of
    // the frame before, which is how a mount published after `Update` reaches
    // the next frame's `Update`.
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        WINDOW_INPUT_FEED_SET,
        acacia_window::sync_window_input_feed,
    );
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, WINDOW_INPUT_FEED_SET, ensure_ui_actions_enabled);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, WINDOW_INPUT_FEED_SET, INPUT_POLL_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, INPUT_POLL_SET, UI_EARLY_INPUT_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, WINDOW_INPUT_FEED_SET, UI_EARLY_INPUT_SET);
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        UI_EARLY_INPUT_SET,
        ui_selection_actions_flush_system,
    );
    // The reader's settings and the project's defaults reach the preferences
    // before scripts run, so a script reads this frame's value.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_media_preferences_system);
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_frame_context_system);
    // What a platform accessibility client asked for happened while the
    // previous frame was on screen, so it is applied before this frame's
    // pointer and keys, through the same reducers they use.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_accessibility_action_system);
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_input_system);
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        UI_EARLY_CURSOR_SYNC_SET,
        acacia_window::sync_input_cursor_commands,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, UI_EARLY_CURSOR_SYNC_SET);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_canvas_sync_system);
    // Straight after the mount, so a package element runs on the frame it
    // appeared and whatever its extension writes is styled, laid out and
    // painted by the passes below rather than a frame later.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_extension_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_binding_sync_system);
    // What a document says is open is what is open. It is settled before the
    // frame's style resolves, so a popup that opened is laid out and drawn on
    // the frame that opened it and a closed one leaves the flow at once.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_popup_state_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_event_dispatch_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_input_prompt_sync_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_frame_context_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_css_load_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_css_restyle_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_STYLE_SET, ui_style_resolution_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_STYLE_SET, ui_font_asset_sync_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_STYLE_SET, ui_frame_context_system);
    // Layout shapes text at constrained widths via taffy's measure hook,
    // then text shaping consumes those final shapes.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_STYLE_SET, ui_layout_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_STYLE_SET, ui_text_shaping_system);
    // Placement needs the boxes layout settled and everything that reads a box
    // afterwards needs the placement, so the popup layer is put where it goes
    // between the two: what semantics derives, what the platform is told, and
    // what the snapshot publishes all describe a popup where it is drawn.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_STYLE_SET, ui_popup_placement_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_LATE_CONTEXT_CLAIMS_SET, publish_ui_context_claims);
    app.add_exclusive_system_to_set(
        Phase::LateUpdate,
        UI_LATE_CURSOR_SYNC_SET,
        acacia_window::sync_input_cursor_commands,
    );
    // Semantics reads the settled boxes, so it runs after layout and shaping,
    // and the platform is told what they mean once they are current.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_semantics_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_accessibility_publish_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_selection_actions_flush_system);
    // Once nothing else will start, tick or end an animation this frame, a
    // canvas still moving asks for the frame that moves it further.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_motion_frame_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_event_dispatch_system);
    // Nothing after this changes what a canvas shows, so the windows this
    // update changed are asked for here and the others are not drawn again.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_window_demand_system);
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        acacia_render::render_texture_asset::PREPARE_CAMERA_TARGETS_SET,
        UI_PRE_STYLE_SET,
    );
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_PRE_STYLE_SET, TWEEN_LATE_ADVANCE_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, TWEEN_LATE_ADVANCE_SET, UI_STYLE_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_PRE_STYLE_SET, UI_STYLE_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_STYLE_SET, UI_POST_STYLE_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_POST_STYLE_SET, UI_LATE_CONTEXT_CLAIMS_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_LATE_CONTEXT_CLAIMS_SET, UI_LATE_CURSOR_SYNC_SET);
    app.schedule
        .configure_set_order(Phase::LateUpdate, UI_LATE_CURSOR_SYNC_SET, UI_POST_CURSOR_SET);
    app.add_exclusive_system(Phase::PreRender, ui_frame_context_system);
    // A frame drawn without an update still paints each canvas laid out for
    // the surface it is drawn on, the way the canvases of a resized window or
    // a paused Game View are laid out again before they repaint.
    app.add_exclusive_system(Phase::PreRender, ui_surface_layout_system);
    // Before paint, so an element whose render texture is gone paints its own
    // content again in the same frame, and before any camera draws, so the
    // copy holds the texture's previous frame.
    app.add_exclusive_system(Phase::PreRender, ui_element_image_system);
    app.add_exclusive_system_to_set(Phase::PreRender, "UIPaint", ui_paint_system);
    app.schedule
        .configure_set_order(Phase::PreRender, "PrepareWorldText", "UIPaint");
    // The camera projection and viewport are settled per output, after
    // PreRender. Upload against that output's physical grid before its graph
    // is built; the driver submits it before preparing the next output.
    if app
        .world
        .get_resource::<acacia_render::RenderOutputPreparers>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderOutputPreparers::default());
    }
    app.world
        .resource_mut::<acacia_render::RenderOutputPreparers>()
        .register(
            &[
                "acacia::ui_world_space",
                "acacia::ui_screen_camera",
                "acacia::ui_overlay",
                "acacia::sprites",
            ],
            ui_gpu_upload_system,
        );

    if let Some(mut registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
        crate::register_ui_canvas_descriptor(&mut registry);
    }

    // Register the three UI overlay constructors this package owns. Hosted in
    // acacia-ui-paint (which owns the concrete feature types) and called from the
    // shared build path so both UIPlugin variants register the same set.
    install_authored_feature_constructors(&mut app.world);

    insert_ui_features(&mut app.world, overlay_target);
}

/// Ask an on-demand host for the windows whose canvases this update changed.
fn ui_window_demand_system(world: &mut World) {
    let Some(demand) = world.get_resource::<FrameDemand>().map(|demand| demand.clone()) else {
        return;
    };
    // A host that draws every frame draws every window of it.
    if demand.render_mode() == FrameRenderMode::Continuous {
        return;
    }
    for window in acacia_ui_draw::changed_windows(world) {
        demand.request_window_render(window.value());
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
