if ($backend != "container" and $backend != "kubernetes") then error("unknown worker backend") else . end |
{
  command: ["bash", "/input/bootstrap", "bash", "/input/recipes/worker-runtime", "_worker"],
  caches: (if $spec.tiers == ["ui"] then {} else $caches end),
  env: ({ACACIA_CONTRACT: $contract, ACACIA_OUTPUT: "/output", ACACIA_BENCH_HOME: "/root/.local/state/acacia/bench"} +
    (if $spec.benchmark_resource_ratio then {ACACIA_CHECK_RATIO: $spec.benchmark_resource_ratio} else {} end) +
    if $spec.tiers == ["ui"] then {} else {
      RUSTC_WRAPPER: "sccache", SCCACHE_IDLE_TIMEOUT: "0",
      SCCACHE_REDIS_ENDPOINT: (if $backend == "container" then $config.container_cache_endpoint else $config.cache_endpoint end | tostring),
      SCCACHE_REDIS_KEY_PREFIX: $spec.cache_prefix, SCCACHE_REDIS_EXPIRATION: $ttl,
      CARGO_INCREMENTAL: "0", CARGO_PROFILE_DEV_DEBUG: "0",
      CARGO_BUILD_JOBS: ($spec.cpus | tostring), RUST_TEST_THREADS: ($spec.cpus | tostring),
      NEXTEST_TEST_THREADS: ($spec.cpus | tostring)
    } end)
}
