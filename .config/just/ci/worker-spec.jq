if ($backend != "container" and $backend != "kubernetes") then error("unknown worker backend") else . end |
($spec.cpus - ($spec.android.cpus // 0)) as $cpus |
{
  cpus: $cpus,
  memory_mib: ($spec.memory_mib - ($spec.android.memory_mib // 0)),
  command: ["bash", "/input/bootstrap", "bash", "/input/recipes/worker-runtime", "_worker"],
  caches: (if $spec.tiers == ["ui"] then {} else $caches end),
  env: ((if $spec.android then {ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID: "emulator-5554", ADB_SERVER_SOCKET: "tcp:127.0.0.1:5037"} else {} end) +
    {ACACIA_CONTRACT: $contract, ACACIA_OUTPUT: "/output", ACACIA_BENCH_HOME: "/root/.local/state/acacia/bench"} +
    (if $spec.benchmark_resource_ratio then {ACACIA_CHECK_RATIO: $spec.benchmark_resource_ratio} else {} end) +
    if $spec.tiers == ["ui"] then {} else {
      RUSTC_WRAPPER: "sccache", SCCACHE_IDLE_TIMEOUT: "0",
      SCCACHE_REDIS_ENDPOINT: (if $backend == "container" then $config.container_cache_endpoint else $config.cache_endpoint end | tostring),
      SCCACHE_REDIS_KEY_PREFIX: $spec.cache_prefix, SCCACHE_REDIS_EXPIRATION: $ttl,
      CARGO_INCREMENTAL: "0", CARGO_PROFILE_DEV_DEBUG: "0",
      CARGO_BUILD_JOBS: ($cpus | tostring), RUST_TEST_THREADS: ($cpus | tostring),
      NEXTEST_TEST_THREADS: ($cpus | tostring)
    } end)
}
