using System.Runtime.CompilerServices;
using Acacia;

[assembly: DisableRuntimeMarshalling]
[assembly: NoCSharpTwin("acacia_ecs::component", "C# declares a component as a class, not with a component attribute.")]
[assembly: NoCSharpTwin(
    "acacia_ecs::entities",
    "A Rust derive attribute for entity fields a clone redirects; C# components are plain classes."
)]
[assembly: NoCSharpTwin(
    "acacia_ecs::ActivityPolicy::KIND",
    "The Rust derive fills in this constant; C# declares the policy through an attribute."
)]
[assembly: NoCSharpTwin(
    "acacia_ecs::ActivityPolicy::item",
    "The Rust derive fills in this method; C# declares the policy through an attribute."
)]
[assembly: NoCSharpTwin(
    "acacia_ecs::Component::CLONE",
    "The Rust Component derive fills in this constant; C# declares components as classes."
)]
[assembly: NoCSharpTwin(
    "acacia_ecs::Component::ENABLEABLE",
    "The Rust Component derive fills in this constant; C# declares components as classes."
)]
[assembly: NoCSharpTwin(
    "acacia_ecs::Component::name",
    "The Rust Component derive fills in this method; C# declares components as classes."
)]
[assembly: NoCSharpTwin(
    "acacia_net::NetMessage::COMPRESS",
    "The Rust NetMessage derive fills in this constant; C# uses INetSerializable."
)]
[assembly: NoCSharpTwin(
    "acacia_net::NetMessage::type_id",
    "The Rust NetMessage derive fills in this method; C# uses INetSerializable."
)]
[assembly: NoCSharpTwin(
    "acacia_net::NetMessage::type_name",
    "The Rust NetMessage derive fills in this method; C# uses INetSerializable."
)]
[assembly: NoCSharpTwin(
    "acacia_script_rs::OptionsType",
    "C# marks options types with [Options] and checks registration at run time; Rust needs a trait "
        + "bound for generic code."
)]
[assembly: NoCSharpTwin("acacia_core::SaveTask", "C# awaits a persistence operation; Rust polls its task.")]
[assembly: NoCSharpTwin(
    "acacia_core::PersistenceError",
    "C# throws InvalidOperationException with the native message."
)]
[assembly: NoCSharpTwin(
    "acacia_script_rs::UIListener::method",
    "Rust registers a closure pointer by method name; C# subscribes with events and delegates."
)]
[assembly: NoCSharpTwin(
    "acacia_audio::AudioEffectProcessor",
    "Native effects run on the audio thread; C# configures effects and does not implement them."
)]
[assembly: NoCSharpTwin(
    "acacia_audio::AudioClipAnalysisOptions::new",
    "C# sets options in an object initializer; Rust needs new because three fields exist only "
        + "with the analysis feature."
)]
[assembly: NoCSharpTwin(
    "acacia_net::JoinTicketValidationOptions::new",
    "C# makes the audience a required init property, set in an object initializer."
)]
[assembly: NoCSharpTwin(
    "acacia_net::WebSocketServerConfig",
    "C# passes the path, the WebSocketServerSecurity and the allowed origins to NetworkListener.WebSocket; "
        + "Rust holds them in one config."
)]
[assembly: NoCSharpTwin(
    "acacia_tween::TweenBindings::new",
    "C# builds the same empty bindings with its parameterless constructor."
)]
[assembly: NoCSharpTwin(
    "acacia_render::AcaciaRenderFeatureScript",
    "C# script features subclass AcaciaRenderFeatureAsset and override AddPasses."
)]
[assembly: NoCSharpTwin(
    "acacia_render::AcaciaRenderPipeline::render",
    "C# exposes AcaciaRenderPipeline.Render as protected virtual for subclasses to override."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_pointer",
    "C# narrows UIEvent with pattern matching on sealed subclass PointerEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_keyboard",
    "C# narrows UIEvent with pattern matching on sealed subclass KeyboardEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_focus",
    "C# narrows UIEvent with pattern matching on sealed subclass FocusEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_input",
    "C# narrows UIEvent with pattern matching on sealed subclass InputEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_wheel",
    "C# narrows UIEvent with pattern matching on sealed subclass WheelEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_drag",
    "C# narrows UIEvent with pattern matching on sealed subclass DragEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_toggle",
    "C# narrows UIEvent with pattern matching on sealed subclass ToggleEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::as_command",
    "C# narrows UIEvent with pattern matching on sealed subclass CommandEvent."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::edited",
    "C# matches InputEvent and reads InputEvent.Property directly."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::changed",
    "C# matches InputEvent with EventType == \"change\" and reads InputEvent.Property directly."
)]
