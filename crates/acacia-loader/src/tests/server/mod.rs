use crate::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

include!("prelude.rs");
include!("basic.rs");
include!("async_load.rs");
include!("lookup.rs");
include!("dependencies.rs");
include!("dependency_start.rs");
include!("stand_ins.rs");
include!("sync_async_dependencies.rs");
include!("scene_closure.rs");
include!("groups.rs");
include!("unload.rs");
include!("concurrency.rs");
