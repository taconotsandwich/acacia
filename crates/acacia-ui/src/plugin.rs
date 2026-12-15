use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_ui_paint::{
    UIDrawList, UIDynamicFramePumps, UIDynamicImageSources, UIGpuBuffers, UIImageResolvers, UIOverlayDrawList,
    UIScreenCameraDrawList, UIWorldSpaceDrawList, ensure_ui_camera_viewports, insert_ui_features,
    install_authored_feature_constructors, register_ui_image_loader, ui_gpu_upload_system,
};
use acacia_ui_text::{FontSystem, GlyphAtlas};
use acacia_window::WindowAccessibility;

use acacia_events::EngineEventQueue;
use acacia_ui_api::audio_cue::UiAudioCuePlayer;
use acacia_ui_api::input_port::{
    INPUT_EARLY_UI_CONTEXT_SYNC_SET, INPUT_LATE_UI_CONTEXT_SYNC_SET, INPUT_POLL_SET, UI_EARLY_CURSOR_SYNC_SET,
    UI_EARLY_INPUT_SET, UI_LATE_CONTEXT_CLAIMS_SET, UI_LATE_CURSOR_SYNC_SET, UI_POST_CURSOR_SET,
    UI_WINDOW_INPUT_FEED_SET, UiInputPort,
};
use acacia_ui_api::motion::{TWEEN_LATE_ADVANCE_SET, UI_POST_STYLE_SET, UI_PRE_STYLE_SET, UI_STYLE_SET};
use acacia_ui_core::CompiledUIDocumentLoader;
use acacia_ui_core::css_loader::CssLoader;
use acacia_ui_mount::audio_cue::ui_audio_cue_system;
use acacia_ui_mount::canvas_state::{UIDocumentAssets, UIFontAssets};
use acacia_ui_mount::element_image::{UIElementImages, ui_element_image_pump, ui_element_image_system};
use acacia_ui_mount::extension::{UIExtensionAttachments, UIMountedExtensions, ui_extension_system};
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::screen_flow::{UIKeyboardInsets, UIScreenStack};
use acacia_ui_script::{
    UIScriptActionCursor, UIScriptCommandResults, UiPresentationCommands, UiPresentationSnapshot,
    ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system,
};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_input::UIOnScreenKeyboard, acacia_ui_input::UIPointerCapture,
    acacia_ui_input::publish_ui_context_claims, acacia_ui_input::ui_accessibility_action_system,
    acacia_ui_input::ui_event_dispatch_system, acacia_ui_input::ui_input_system,
    acacia_ui_mount::systems::UIFrameContext, acacia_ui_mount::systems::accessibility::ui_accessibility_publish_system,
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::motion::ui_motion_frame_system,
    acacia_ui_mount::systems::popup::ui_popup_placement_system, acacia_ui_mount::systems::popup::ui_popup_state_system,
    acacia_ui_mount::systems::prompt::ui_input_prompt_sync_system,
    acacia_ui_mount::systems::semantics::ui_semantics_system, acacia_ui_mount::systems::style::ui_css_load_system,
    acacia_ui_mount::systems::style::ui_css_restyle_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::surface::ui_surface_layout_system,
    acacia_ui_mount::systems::text::ui_font_asset_sync_system, acacia_ui_mount::systems::text::ui_text_shaping_system,
    acacia_ui_mount::systems::ui_frame_context_system, acacia_ui_mount::systems::ui_selection_actions_flush_system,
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
    app.add_resource(UIScreenStack::default());
    app.add_resource(UIKeyboardInsets::default());
    app.add_resource(UIOnScreenKeyboard::default());
    // The script-facing presentation surface: a queue commands are written
    // into, the snapshot the frame publishes back, and one consumer's position
    // in the action stream. They exist whether or not a script host is
    // assembled, so a direct Rust caller reaches the same surface a script
    // does and the two are never two different things.
    app.add_resource(UiPresentationCommands::new());
    app.add_resource(UiPresentationSnapshot::new());
    app.add_resource(UIScriptActionCursor::new());
    app.add_resource(UIScriptCommandResults::default());
    app.world.register_event::<acacia_ui_script::UiActionEvent>();
    if app.world.get_resource::<UIDocumentAssets>().is_none() {
        app.add_resource(UIDocumentAssets::new());
    }
    app.add_resource(UIFontAssets::new());
    app.add_resource(UIDrawList::new());
    app.add_resource(UIOverlayDrawList::new());
    app.add_resource(FontSystem::new());
    app.add_resource(GlyphAtlas::new());
    app.add_resource(UIGpuBuffers::default());
    app.add_resource(acacia_ui_paint::UIMaterialGpuCache::default());
    app.add_resource(UIScreenCameraDrawList::new());
    app.add_resource(UIWorldSpaceDrawList::new());
    if app.world.get_resource::<acacia_render::SortLayers>().is_none() {
        app.add_resource(acacia_render::SortLayers::defaults());
    }
    app.add_resource(UIFrameContext::default());
    // Routing reads the pointers a window reports and exchanges input claims
    // and cursor requests with `acacia-input` through `UiInputPort` when
    // `InputPlugin` is installed; a headless or render-only world still owns
    // those ports so systems never panic when `InputPlugin` is absent.
    if let Some(port) = app.world.get_resource_mut::<UiInputPort>() {
        port.ui_installed = true;
    } else {
        let mut port = UiInputPort::default();
        port.ui_installed = true;
        app.add_resource(port);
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
    ensure_ui_camera_viewports(&mut app.world);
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
    if app.world.get_resource::<UiAudioCuePlayer>().is_none() {
        app.add_resource(UiAudioCuePlayer::new());
    }
    if app
        .world
        .get_resource::<acacia_ui_mount::packages::UIPackageRegistry>()
        .is_none()
    {
        app.add_resource(acacia_ui_mount::packages::UIPackageRegistry::new());
    }

    // Ensure AssetServer exists and register the CompiledUIDocument loader so the
    // compiled documents an import writes with
    // `type_name = "acacia.uicore.compileduidocument"` hydrate into `CompiledUIDocument`
    // handles at runtime.
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    {
        let server = app.world.resource_mut::<AssetServer>();
        register_ui_image_loader(server);
        server.register_loader(CompiledUIDocumentLoader);
        server.register_loader(CssLoader);
        server.register_loader(acacia_ui_core::UIVectorImageLoader);
        server.register_loader(acacia_ui_text::FontLoader);
        server.register_loader(acacia_render::material::MaterialShaderLoader);
        server.register_loader(acacia_render::material::MaterialInstanceLoader);
    }

    acacia_ui_mount::canvas::register_canvas_components(&mut app.world);
    app.world
        .register_component::<acacia_ui_mount::TextRenderer>("TextRenderer");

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
        UI_WINDOW_INPUT_FEED_SET,
        acacia_window::sync_window_input_feed,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, UI_WINDOW_INPUT_FEED_SET, INPUT_POLL_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, INPUT_POLL_SET, UI_EARLY_INPUT_SET);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, UI_WINDOW_INPUT_FEED_SET, UI_EARLY_INPUT_SET);
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        UI_EARLY_INPUT_SET,
        ui_selection_actions_flush_system,
    );
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_frame_context_system);
    // What a platform accessibility client asked for happened while the
    // previous frame was on screen, so it is applied before this frame's
    // pointer and keys, through the same reducers they use.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_accessibility_action_system);
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_input_system);
    // Straight after routing, so the actions this frame's input produced are in
    // front of every reader before any `Update` runs.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, ui_script_action_publish_system);
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        UI_EARLY_CURSOR_SYNC_SET,
        acacia_window::sync_input_cursor_commands,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, INPUT_EARLY_UI_CONTEXT_SYNC_SET);
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        INPUT_EARLY_UI_CONTEXT_SYNC_SET,
        UI_EARLY_CURSOR_SYNC_SET,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, UI_EARLY_INPUT_SET, UI_EARLY_CURSOR_SYNC_SET);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_canvas_sync_system);
    app.add_exclusive_system_to_set(
        Phase::LateUpdate,
        UI_PRE_STYLE_SET,
        UIScreenStack::seat_pending_initial_focus,
    );
    // Straight after the mount, so a package element runs on the frame it
    // appeared and whatever its extension writes is styled, laid out and
    // painted by the passes below rather than a frame later.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_extension_system);
    // The commands `Update` wrote are applied once the mount has settled and
    // before anything reads the frame's style: a script's write is part of the
    // frame it was written on, not of the frame after it.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_PRE_STYLE_SET, ui_script_command_system);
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
    // Last of the frame's passes, so the boxes and values it publishes are the
    // settled ones.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_script_snapshot_system);
    // Dispatches declarative audio cues from the settled frame styles and
    // unified UI event stream through the optional audio backend port.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_audio_cue_system);
    // Once nothing else will start, tick or end an animation this frame, a
    // canvas still moving asks for the frame that moves it further.
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_motion_frame_system);
    app.add_exclusive_system_to_set(Phase::LateUpdate, UI_POST_CURSOR_SET, ui_event_dispatch_system);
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
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        UI_LATE_CONTEXT_CLAIMS_SET,
        INPUT_LATE_UI_CONTEXT_SYNC_SET,
    );
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        INPUT_LATE_UI_CONTEXT_SYNC_SET,
        UI_LATE_CURSOR_SYNC_SET,
    );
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
    app.add_exclusive_system(Phase::PreRender, ui_paint_system);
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

    if let Some(registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
        crate::register_ui_canvas_descriptor(registry);
        crate::register_text_renderer_descriptor(registry);
    }

    // Register the three UI overlay constructors this package owns. Hosted in
    // acacia-ui-paint (which owns the concrete feature types) and called from the
    // shared build path so both UIPlugin variants register the same set.
    install_authored_feature_constructors(&mut app.world);

    insert_ui_features(&mut app.world, overlay_target);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
