# compile the reviewed ECS phase executor benchmark configuration
[private]
[group("quality"), group("any")]
[metadata("id=formal.reachability.ecs-schedule", "timeout=740", "host=any")]
formal-reachability-ecs-schedule:
    cargo check -p acacia-ecs --bench schedule_bench --locked

# compile the reviewed ECS transform benchmark configuration
[private]
[group("quality"), group("any")]
[metadata("id=formal.reachability.ecs-transform-scale", "timeout=740", "host=any")]
formal-reachability-ecs-transform-scale:
    cargo check -p acacia-ecs --bench transform_scale --features dimension-2d,dimension-3d --locked

# compile the reviewed loader eviction benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.loader-eviction", "timeout=740", "host=per-host")]
formal-reachability-loader-eviction:
    cargo check --locked -p acacia-loader --bench eviction --no-default-features --features std

# compile the reviewed loader allocation benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.loader-eviction-allocations", "timeout=740", "host=per-host")]
formal-reachability-loader-eviction-allocations:
    cargo check --locked -p acacia-loader --bench eviction_allocations --no-default-features --features std

# compile the reviewed network authority validation benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.net-authority-validation", "timeout=740", "host=per-host")]
formal-reachability-net-authority-validation:
    cargo check -p acacia-net --bench authority_validation --features authority --locked

# compile the reviewed dense replication delta benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.net-replication-delta-dense", "timeout=740", "host=per-host")]
formal-reachability-net-replication-delta-dense:
    cargo check -p acacia-net --bench replication_delta_dense --features replication --locked

# compile the reviewed sparse replication benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.net-replication-sparse", "timeout=740", "host=per-host")]
formal-reachability-net-replication-sparse:
    cargo check -p acacia-net --bench replication_sparse --features replication --locked

# compile the reviewed insecure network example configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.net-smoke-example", "timeout=740", "host=per-host")]
formal-reachability-net-smoke-example:
    cargo check -p acacia-net --example smoke --features insecure-skip-verify --locked

# compile the reviewed managed script command benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.scripting-command-queue", "timeout=740", "host=per-host")]
formal-reachability-scripting-command-queue:
    cargo check -p acacia-scripting-core --bench script_command_queue --features dimension-2d,dimension-3d,managed --locked

# compile the reviewed terrain authoring benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.terrain-hot-paths", "timeout=740", "host=per-host")]
formal-reachability-terrain-hot-paths:
    cargo check -p acacia-terrain --bench terrain_hot_paths --no-default-features --features authoring,terrain3d --locked

# compile the reviewed tilemap collision benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.tilemap-collision-regeneration", "timeout=740", "host=per-host")]
formal-reachability-tilemap-collision-regeneration:
    cargo check -p acacia-tilemap --bench collision_regeneration --no-default-features --features physics-2d --locked

# compile the reviewed render pass cost benchmark configuration
[private]
[group("quality"), group("host")]
[metadata("id=formal.reachability.render-pass-costs", "timeout=740", "host=per-host")]
formal-reachability-render-pass-costs:
    cargo check --locked -p acacia-shader-aot --bench render_pass_costs --features gpu-timings

# compile the reviewed bare boot linkcheck entry configuration
[private]
[group("quality"), group("no-std")]
[metadata("id=formal.reachability.boot-linkcheck-bare", "timeout=740", "host=no-std")]
formal-reachability-boot-linkcheck-bare:
    cargo check -p acacia-boot-linkcheck --bin acacia-runtime-linkcheck --features bare --locked

# compile the reviewed QEMU boot entry configuration
[private]
[group("quality"), group("no-std")]
[metadata("id=formal.reachability.boot-linkcheck-qemu", "timeout=740", "host=no-std")]
formal-reachability-boot-linkcheck-qemu:
    cargo check -p acacia-boot-linkcheck --bin acacia-runtime-qemu --features bare --locked

# compile the reviewed desktop boot probe entry configuration
[private]
[group("quality"), group("no-std")]
[metadata("id=formal.reachability.boot-linkcheck-desktop", "timeout=740", "host=no-std")]
formal-reachability-boot-linkcheck-desktop:
    cargo check -p acacia-boot-linkcheck --bin acacia-runtime-desktop-probe --features desktop --locked

# export the reviewed acceptance corpus summary for the formal catalog
[private]
[group("quality"), group("dev-only-host")]
[metadata("id=formal.acceptance-summary", "timeout=740", "host=dev-only-host", "resource=acacia-acceptance-bin,acacia-cli-bin,acacia-play-child-bin")]
formal-acceptance-summary:
    rm -f target/acacia-dev/formal/acceptance-summary.json
    cargo run -p acacia-acceptance --locked -- summary target/acacia-dev/formal/acceptance-summary.json
    .config/just/require-produced target/acacia-dev/formal/acceptance-summary.json

# materialize live formal catalog and completeness inventory
[private]
[group("quality"), group("dev-only-host")]
[metadata("id=formal.materialize-structure", "timeout=740", "host=dev-only-host")]
formal-materialize-structure: formal-acceptance-summary
    rm -f target/acacia-dev/formal/validation-catalog.json target/acacia-dev/formal/completeness-inventory.json
    cargo run -p acacia-dev-formal --locked -- formal-materialize

# require complete formal evidence for release scope
[private]
[group("quality"), group("dev-only-host")]
[metadata("id=formal.structure-gate", "timeout=600", "host=dev-only-host")]
formal-structure-gate: formal-materialize-structure
    cargo run -p acacia-validation --bin validation --locked -- check-structure --inventory target/acacia-dev/formal/completeness-inventory.json target/acacia-dev/formal/validation-catalog.json
