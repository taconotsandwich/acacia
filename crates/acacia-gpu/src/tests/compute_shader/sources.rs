pub const EMPTY: &str = include_str!("fixtures/empty.wgsl");
pub const REUSE: &str = include_str!("fixtures/reuse.wgsl");
pub const WORKGROUPS: &str = include_str!("fixtures/workgroups.wgsl");
pub const STORAGE: &str = include_str!("fixtures/storage.wgsl");
pub const BINDINGS: &str = include_str!("fixtures/bindings.wgsl");
pub const TEXTURE: &str = include_str!("fixtures/texture.wgsl");
pub const MULTI_KERNEL: &str = include_str!("fixtures/multi_kernel.wgsl");
pub const HELPER_CALLS: &str = include_str!("fixtures/helper_calls.wgsl");
pub const INCREMENT: &str = include_str!("fixtures/increment.wgsl");

pub const FIXTURES: &[(&str, &str)] = &[
    ("empty", EMPTY),
    ("reuse", REUSE),
    ("workgroups", WORKGROUPS),
    ("storage", STORAGE),
    ("bindings", BINDINGS),
    ("texture", TEXTURE),
    ("multi_kernel", MULTI_KERNEL),
    ("helper_calls", HELPER_CALLS),
    ("increment", INCREMENT),
];
