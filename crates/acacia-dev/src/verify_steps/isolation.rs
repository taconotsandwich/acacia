#[path = "isolation/crate_features.rs"]
mod isolation_crate_features;
#[path = "isolation/nostd_host.rs"]
mod isolation_nostd_host;
#[path = "isolation/profiler.rs"]
mod isolation_profiler;
#[path = "isolation/wasm32.rs"]
mod isolation_wasm32;

pub(crate) fn feature_isolation_steps() -> Vec<Step> {
    let mut steps = isolation_crate_features::compile_steps();
    steps.extend(isolation_profiler::steps());
    steps.extend(isolation_wasm32::runtime_check_steps());
    steps.extend(isolation_nostd_host::engine_no_std_steps());
    steps.extend(isolation_wasm32::web_build_steps());
    steps.extend(isolation_nostd_host::host_probe_steps());
    steps.push(isolation_crate_features::runtime_render3d_link_step());
    steps.push(server_product_feature_compile_step());
    steps.extend(video_feature_isolation_steps());
    steps
        .into_iter()
        .map(|step| {
            if step.id.as_str().starts_with("isolation.runtime-wasm-") {
                step.using_exclusive_resource(StepResource::RuntimeWasm)
            } else if step.id.as_str().starts_with("isolation.nostd-host-") {
                step.with_env("CARGO_BUILD_JOBS", "4")
                    .using_exclusive_resource(StepResource::NoStdHost)
            } else {
                step
            }
        })
        .collect()
}
