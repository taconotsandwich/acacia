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
    "acacia_net::WebSocketServerConfig",
    "C# passes the path, the WebSocketServerSecurity and the allowed origins to NetworkListener.WebSocket; "
        + "Rust holds them in one config."
)]
[assembly: NoCSharpTwin(
    "acacia_render::AcaciaRenderFeatureScript",
    "C# script features subclass AcaciaRenderFeatureAsset and override AddPasses."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::edited",
    "C# matches InputEvent and reads InputEvent.Property directly."
)]
[assembly: NoCSharpTwin(
    "acacia_ui_api::UIEvent::changed",
    "C# matches InputEvent with EventType == \"change\" and reads InputEvent.Property directly."
)]
