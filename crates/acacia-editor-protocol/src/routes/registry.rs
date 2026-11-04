macro_rules! route_group {
    (
        pub enum $route:ident;
        pub static $routes:ident;
        $(
            $constant:ident => $variant:ident {
                api: $api:literal,
                kind: $kind:ident,
                binding: $binding:expr,
                description: $description:literal,
                arguments: [
                    $(($argument:literal, $ty:literal, $required:literal, $argument_description:literal)),* $(,)?
                ],
                result: $result:literal,
                requirements: [$($requirement:expr),* $(,)?],
                refresh: [$($refresh:expr),* $(,)?],
                notes: [$($note:expr),* $(,)?],
            }
        )*
    ) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $route {
            $($variant),*
        }

        pub mod api {
            $(pub const $constant: &str = $api;)*
        }

        pub static $routes: &[crate::routes::RouteSpec] = &[
            $(
                crate::routes::RouteSpec {
                    constant: stringify!($constant),
                    api: api::$constant,
                    kind: crate::routes::RouteKind::$kind,
                    requirements: &[$($requirement),*],
                    description: $description,
                    arguments: &[
                        $(
                            crate::routes::RouteArgument {
                                name: $argument,
                                ty: $ty,
                                required: $required,
                                description: $argument_description,
                            },
                        )*
                    ],
                    result: $result,
                    refresh: &[$($refresh),*],
                    notes: &[$($note),*],
                    binding: $binding,
                },
            )*
        ];
    };
}

mod animation;
mod application;
mod assets;
mod authoring;
mod build;
mod diagnostics;
mod graph;
mod headless;
mod inspection;
mod jobs;
mod launcher;
mod live;
mod managed;
mod packages;
mod undo;
mod world;
mod world_document;

pub use animation::AnimationRoute;
pub use application::ApplicationRoute;
pub use assets::AssetsRoute;
pub use authoring::AuthoringRoute;
pub use build::BuildRoute;
pub use diagnostics::DiagnosticsRoute;
pub use graph::GraphRoute;
pub use headless::HeadlessRoute;
pub use inspection::InspectionRoute;
pub use jobs::JobsRoute;
pub use launcher::LauncherRoute;
pub use packages::PackagesRoute;
pub use undo::UndoRoute;
pub use world::WorldRoute;
pub use world_document::WorldDocumentRoute;

pub(super) const fn managed_route_ids() -> &'static [super::RouteId] {
    managed::ROUTE_IDS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRoute {
    Headless(HeadlessRoute),
    Application(ApplicationRoute),
    Authoring(AuthoringRoute),
    Build(BuildRoute),
    Packages(PackagesRoute),
    WorldDocument(WorldDocumentRoute),
    Launcher(LauncherRoute),
    Assets(AssetsRoute),
    Undo(UndoRoute),
    World(WorldRoute),
    Inspection(InspectionRoute),
    Diagnostics(DiagnosticsRoute),
    Animation(AnimationRoute),
    Graph(GraphRoute),
    Jobs(JobsRoute),
}

pub mod api {
    pub use super::animation::api::*;
    pub use super::application::api::*;
    pub use super::assets::api::*;
    pub use super::authoring::api::*;
    pub use super::build::api::*;
    pub use super::diagnostics::api::*;
    pub use super::graph::api::*;
    pub use super::headless::api::*;
    pub use super::inspection::api::*;
    pub use super::jobs::api::*;
    pub use super::launcher::api::*;
    pub use super::live::api::*;
    pub use super::managed::api::*;
    pub use super::packages::api::*;
    pub use super::undo::api::*;
    pub use super::world::api::*;
    pub use super::world_document::api::*;
}

pub static ROUTE_GROUPS: &[&[super::RouteSpec]] = &[
    headless::ROUTES,
    application::ROUTES,
    authoring::ROUTES,
    build::ROUTES,
    packages::ROUTES,
    world_document::ROUTES,
    launcher::ROUTES,
    assets::ROUTES,
    undo::ROUTES,
    world::ROUTES,
    inspection::ROUTES,
    diagnostics::ROUTES,
    animation::ROUTES,
    graph::ROUTES,
    jobs::ROUTES,
    live::ROUTES,
];
