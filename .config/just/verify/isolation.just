# import CLI default-feature all-target check
[private, group("feature-isolation")]
[metadata("id=isolation.import-cli-default-check", "timeout=600", "host=dev-only-host", "packages=every", "profile=full")]
isolation-import-cli-default-check:
    cargo check --all-targets -p acacia-import-cli --locked

# import CLI default-feature unsupported-format negative test
[private, group("feature-isolation")]
[metadata("id=isolation.import-cli-default-negative-test", "timeout=630", "host=dev-only-host", "kind=libtest", "packages=every", "profile=full")]
isolation-import-cli-default-negative-test:
    cargo test -p acacia-import-cli --lib import_model::tests::stage_external_model_rejects_unsupported_extension --locked -- --exact

# import default-feature all-target check
[private, group("feature-isolation")]
[metadata("id=isolation.import-default-check", "timeout=600", "host=dev-only-host", "packages=every", "profile=full")]
isolation-import-default-check:
    cargo check --all-targets -p acacia-import --locked

# editor default-feature all-target check
[private, group("feature-isolation")]
[metadata("id=isolation.editor-default-check", "timeout=600", "host=dev-only-host")]
isolation-editor-default-check:
    cargo check --all-targets -p acacia-editor --locked

# editor shell default-feature all-target check
[private, group("feature-isolation")]
[metadata("id=isolation.editor-shell-default-check", "timeout=600", "host=dev-only-host", "packages=every", "profile=full")]
isolation-editor-shell-default-check:
    cargo check --all-targets -p acacia-editor-app --locked

# node scripting-off tests
[private, group("feature-isolation")]
[metadata("id=isolation.node-featureless-tests", "timeout=180", "host=any", "kind=libtest")]
isolation-node-featureless-tests:
    cargo test -p acacia-node --no-default-features --features std --locked --no-fail-fast

# node Rust-scripting-only tests (scripting without managed scripting; 3D for the scripted node fixtures)
[private, group("feature-isolation")]
[metadata("id=isolation.node-scripting-only-tests", "timeout=180", "host=any", "kind=libtest")]
isolation-node-scripting-only-tests:
    cargo test -p acacia-node --no-default-features --features std,scripting,dimension-3d --locked --no-fail-fast

# node spawn tests without the 3D package
[private, group("feature-isolation")]
[metadata("id=isolation.node-spawn-2d-only-tests", "timeout=600", "host=per-host", "kind=libtest")]
isolation-node-spawn-2d-only-tests:
    cargo test --locked -p acacia-scripting-ffi --no-default-features --features dimension-2d --test integration script_spawn::

# node-file users checked in one build with acacia-node's default features
[private, group("feature-isolation")]
[metadata("id=isolation.node-file-users-unified-check", "timeout=900", "host=per-host")]
isolation-node-file-users-unified-check:
    cargo check --all-targets -p acacia-node -p acacia-net -p acacia-script-host --locked

# vfx no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.vfx-featureless-build", "timeout=300", "host=per-host")]
isolation-vfx-featureless-build:
    cargo build -p acacia-vfx --no-default-features --locked

# post no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.post-featureless-build", "timeout=300", "host=any")]
isolation-post-featureless-build:
    cargo build -p acacia-post --no-default-features --locked

# terrain no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.terrain-featureless-build", "timeout=300", "host=per-host")]
isolation-terrain-featureless-build:
    cargo build -p acacia-terrain --no-default-features --locked

# terrain runtime-only build
[private, group("feature-isolation")]
[metadata("id=isolation.terrain-runtime-build", "timeout=300", "host=per-host")]
isolation-terrain-runtime-build:
    cargo build -p acacia-terrain --no-default-features --features terrain3d --locked

# cloth runtime-only build
[private, group("feature-isolation")]
[metadata("id=isolation.cloth-runtime-build", "timeout=300", "host=per-host")]
isolation-cloth-runtime-build:
    cargo build -p acacia-cloth --no-default-features --features runtime --locked

# gltf no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.gltf-featureless-build", "timeout=300", "host=any-dev-only-host")]
isolation-gltf-featureless-build:
    cargo build -p acacia-gltf --no-default-features --locked

# fbx no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.fbx-featureless-build", "timeout=300", "host=any-dev-only-host")]
isolation-fbx-featureless-build:
    cargo build -p acacia-fbx --no-default-features --locked

# obj no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.obj-featureless-build", "timeout=300", "host=any-dev-only-host")]
isolation-obj-featureless-build:
    cargo build -p acacia-obj --no-default-features --locked

# runtime no-default-features build
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-featureless-build", "timeout=300", "host=per-host", "resource=acacia-runtime-bin")]
isolation-runtime-featureless-build:
    cargo build -p acacia-runtime --no-default-features --locked

# tween FFI test compile
[private, group("feature-isolation")]
[metadata("id=isolation.tween-ffi-test-compile", "timeout=180", "host=per-host")]
isolation-tween-ffi-test-compile:
    cargo test -p acacia-tween-ffi --no-default-features --features dimension-3d --test integration --no-run --locked

# physics2d FFI 2D-only build
[private, group("feature-isolation")]
[metadata("id=isolation.physics2d-ffi-build", "timeout=300", "host=per-host")]
isolation-physics2d-ffi-build:
    cargo build -p acacia-physics2d-ffi --locked

# physics3d FFI 3D-only build
[private, group("feature-isolation")]
[metadata("id=isolation.physics3d-ffi-build", "timeout=300", "host=per-host")]
isolation-physics3d-ffi-build:
    cargo build -p acacia-physics3d-ffi --locked

# editor Play runtime 2D-only physics check, as the play child composes it
[private, group("feature-isolation")]
[metadata("id=isolation.editor-runtime-2d-check", "timeout=300", "host=dev-only-host", "packages=acacia-physics2d")]
isolation-editor-runtime-2d-check:
    cargo check -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation,editor-package-acacia-editor,editor-package-acacia-physics2d --locked

# editor Play runtime 3D-only physics check, as the play child composes it
[private, group("feature-isolation")]
[metadata("id=isolation.editor-runtime-3d-check", "timeout=300", "host=dev-only-host", "packages=acacia-physics3d")]
isolation-editor-runtime-3d-check:
    cargo check -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation,editor-package-acacia-editor,editor-package-acacia-physics3d --locked

# editor Play runtime render-only check, as the play child composes it
[private, group("feature-isolation")]
[metadata("id=isolation.editor-runtime-render-check", "timeout=300", "host=dev-only-host")]
isolation-editor-runtime-render-check:
    cargo check -p acacia-play-child --no-default-features --features play-backend,gamepad,input-maps,node-references,presentation,editor-package-acacia-editor,editor-package-acacia-rendering --locked

# editor-runtime lint without any package
[private, group("feature-isolation")]
[metadata("id=isolation.editor-runtime-editor-only-lint", "timeout=600", "host=dev-only-host")]
isolation-editor-runtime-editor-only-lint:
    cargo clippy --no-deps -p acacia-editor-runtime --no-default-features --locked -- -D warnings

# editor and importer lint, tests included, with the importer features of the
# editor-only build: the editor package requires the UI package
[private, group("feature-isolation")]
[metadata("id=isolation.editor-only-lint", "timeout=600", "host=dev-only-host")]
isolation-editor-only-lint:
    cargo clippy --no-deps -p acacia-editor -p acacia-import --all-targets --no-default-features --features acacia-import/acacia-ui --locked -- -D warnings

# editor-shell render-only check
[private, group("feature-isolation")]
[metadata("id=isolation.editor-shell-render-check", "timeout=900", "host=dev-only-host")]
isolation-editor-shell-render-check:
    cargo check -p acacia-editor-app --no-default-features --features editor-package-acacia-editor,editor-package-acacia-rendering --locked

# profiler tests with the trace export, tracing layer and GPU timings
[private, group("feature-isolation")]
[metadata("id=isolation.profiler-feature-tests", "timeout=600", "host=any", "kind=libtest")]
isolation-profiler-feature-tests:
    cargo test --locked -p acacia-profiler --all-features --lib -j2

# nonblocking GPU profiling ownership tests
[private, group("feature-isolation")]
[metadata("id=isolation.render-timestamp-tests", "timeout=900", "host=any", "kind=libtest")]
isolation-render-timestamp-tests:
    cargo test --locked -p acacia-render --lib --features profiler-gpu,parallel -j2 gpu_profiler::tests::

# CPU spans of the render system's stages
[private, group("feature-isolation")]
[metadata("id=isolation.render-cpu-span-tests", "timeout=900", "host=any", "kind=libtest")]
isolation-render-cpu-span-tests:
    cargo test --locked -p acacia-render --lib --features profiler-gpu,parallel -j2 driver::tests::cpu_spans::

# runtime wasm32 featureless check
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-featureless-check", "timeout=600", "host=web", "resource=runtime-wasm")]
isolation-runtime-wasm-featureless-check:
    cargo check -p acacia-runtime --no-default-features --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 render-neutral check
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-window-check", "timeout=600", "host=web", "resource=runtime-wasm", "packages=acacia-window")]
isolation-runtime-wasm-window-check:
    cargo check -p acacia-runtime --no-default-features --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --features acacia-window --locked

# runtime wasm32 check of acacia-rendering2d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-rendering2d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-rendering2d")]
isolation-runtime-wasm-rendering2d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-rendering2d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-rendering3d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-rendering3d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-rendering3d")]
isolation-runtime-wasm-rendering3d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-rendering3d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-ui with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-ui-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-ui")]
isolation-runtime-wasm-ui-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-ui --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-animation2d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-animation2d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-animation2d")]
isolation-runtime-wasm-animation2d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-animation2d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-animation3d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-animation3d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-animation3d")]
isolation-runtime-wasm-animation3d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-animation3d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-behavior with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-behavior-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-behavior")]
isolation-runtime-wasm-behavior-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-behavior --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-physics2d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-physics2d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-physics2d")]
isolation-runtime-wasm-physics2d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-physics2d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-physics3d with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-physics3d-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-physics3d")]
isolation-runtime-wasm-physics3d-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-physics3d --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-audio with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-audio-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-audio")]
isolation-runtime-wasm-audio-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-audio --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of acacia-networking with the runtime features a web dev build enables
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-networking-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-networking")]
isolation-runtime-wasm-networking-check:
    cargo check -p acacia-runtime --no-default-features --features profiler,remote-inspection,acacia-window,acacia-networking --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# runtime wasm32 check of the browser C# host with rendering and a window
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-scripting-check", "timeout=900", "host=web", "resource=runtime-wasm", "packages=acacia-window,acacia-rendering")]
isolation-runtime-wasm-scripting-check:
    cargo check -p acacia-runtime --no-default-features --features scripting,acacia-rendering,internal-window --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --locked

# engine no_std aarch64 check
[private, group("feature-isolation")]
[metadata("id=isolation.engine-no-std-aarch64-check", "timeout=600", "host=no-std")]
isolation-engine-no-std-aarch64-check:
    cargo check -p acacia -p acacia-script-host -p acacia-script-rs -p acacia-script-time -p acacia-script-fields -p acacia-scripting-core -p acacia-ffi-abi -p acacia-dylib -p acacia-boot -p acacia-boot-linkcheck --no-default-features --features acacia-script-rs/plugin,acacia-boot/bare --target aarch64-unknown-none -j4 --locked

# engine no_std bare linkcheck
[private, group("feature-isolation")]
[metadata("id=isolation.engine-no-std-bare-linkcheck", "timeout=900", "host=no-std", "kind=libtest")]
isolation-engine-no-std-bare-linkcheck:
    cargo test -p acacia-boot-linkcheck --features bare --test integration -j4 --locked -- bare_link::

# engine no_std QEMU boot
[private, metadata("id=isolation.engine-no-std-qemu-boot", "timeout=900", "host=linux", "probe=qemu", "kind=libtest")]
[env("ACACIA_REQUIRE_QEMU", "1")]
isolation-engine-no-std-qemu-boot:
    cargo test -p acacia-boot-linkcheck --features bare --test integration -j4 --locked -- qemu_boot::

# engine no_std desktop probe
[private, group("feature-isolation")]
[metadata("id=isolation.engine-no-std-desktop-probe", "timeout=900", "host=no-std", "kind=libtest")]
isolation-engine-no-std-desktop-probe:
    cargo test -p acacia-boot-linkcheck --features desktop --test integration -j4 --locked -- desktop_probe::

# runtime wasm32 web-entry artifact reset
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-web-reset", "timeout=30", "host=web", "resource=runtime-wasm")]
isolation-runtime-wasm-web-reset:
    rm -f target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# runtime wasm32 web-entry build
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-web-build", "timeout=600", "host=web", "resource=runtime-wasm", "packages=acacia-rendering2d,acacia-window")]
isolation-runtime-wasm-web-build:
    rm -f target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm
    cargo build --profile web-release -p acacia-runtime-cdylib -p acacia-runtime --no-default-features --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --features acacia-runtime/acacia-rendering2d,acacia-runtime/acacia-window --locked
    .config/just/require-produced target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# runtime wasm32 web-entry export tripwire
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-web-tripwire", "timeout=30", "host=web", "resource=runtime-wasm")]
isolation-runtime-wasm-web-tripwire: isolation-runtime-wasm-web-build
    grep -q -a acacia_runtime_run_web target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# runtime wasm32 scaffold web artifact reset
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-scaffold-reset", "timeout=30", "host=web", "resource=runtime-wasm")]
isolation-runtime-wasm-scaffold-reset:
    rm -f target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# runtime wasm32 scaffold web build
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-scaffold-build", "timeout=600", "host=web", "resource=runtime-wasm", "packages=acacia-rendering3d,acacia-window")]
isolation-runtime-wasm-scaffold-build:
    rm -f target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm
    cargo build --profile web-release -p acacia-runtime-cdylib -p acacia-runtime --no-default-features --target wasm32-unknown-unknown --target-dir target/acacia-dev/runtime-wasm32 --features acacia-runtime/acacia-rendering3d,acacia-runtime/acacia-window --locked
    .config/just/require-produced target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# runtime wasm32 scaffold web export tripwire
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-scaffold-tripwire", "timeout=30", "host=web", "resource=runtime-wasm")]
isolation-runtime-wasm-scaffold-tripwire: isolation-runtime-wasm-scaffold-build
    grep -q -a acacia_runtime_run_web target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm

# no_std desktop host probe reset
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-desktop-reset", "timeout=30", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-desktop-reset:
    rm -rf target/acacia-dev/nostd-host/desktop

# no_std desktop host end-to-end build
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-desktop-build", "timeout=1800", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-desktop-build:
    rm -f target/acacia-dev/nostd-host/desktop/receipt.txt
    cargo run -p acacia-dev-check --locked -- nostd-host-probe desktop --out target/acacia-dev/nostd-host/desktop

# no_std desktop host receipt tripwire
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-desktop-tripwire", "timeout=30", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-desktop-tripwire: isolation-nostd-host-desktop-build
    grep -q '^status=ok$' target/acacia-dev/nostd-host/desktop/receipt.txt

# no_std bare host probe reset
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-bare-reset", "timeout=30", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-bare-reset:
    rm -rf target/acacia-dev/nostd-host/bare

# no_std bare host end-to-end build
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-bare-build", "timeout=1800", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-bare-build:
    rm -f target/acacia-dev/nostd-host/bare/receipt.txt target/acacia-dev/nostd-host/bare/staged/libacacia_host.a
    cargo run -p acacia-dev-check --locked -- nostd-host-probe bare --out target/acacia-dev/nostd-host/bare

# no_std bare host staticlib symbol tripwire
[private, group("feature-isolation")]
[metadata("id=isolation.nostd-host-bare-tripwire", "timeout=30", "host=no-std", "resource=nostd-host")]
isolation-nostd-host-bare-tripwire: isolation-nostd-host-bare-build
    grep -q -a acacia_host_init target/acacia-dev/nostd-host/bare/staged/libacacia_host.a

# no_std desktop and bare releases built and verified through the shipped CLI
[private, group("feature-isolation")]
[metadata("id=isolation.cli-nostd-export", "timeout=1800", "host=no-std", "resource=acacia-cli-bin", "kind=libtest")]
[metadata("fixtures=import-worker")]
isolation-cli-nostd-export: import-fixture-worker
    cargo test --no-fail-fast --locked -p acacia-cli --no-default-features --features build,scripting-rs --test integration -- nostd_export:: --ignored --nocapture

# runtime render3d-without-animation link
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-render3d-build", "timeout=600", "host=per-host", "resource=acacia-runtime-bin", "packages=acacia-rendering3d")]
isolation-runtime-render3d-build:
    cargo build -p acacia-runtime --no-default-features --features acacia-rendering3d --locked

# runtime dedicated-server product feature check
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-server-product-check", "timeout=600", "host=per-host", "packages=every")]
isolation-runtime-server-product-check:
    cargo check -p acacia-runtime --no-default-features --features acacia-core,internal-server-tilemap,internal-server-terrain3d,acacia-physics3d,internal-server-cloth,acacia-networking,acacia-http-server,server --locked

# video no-default-features lint
[private, group("feature-isolation")]
[metadata("id=isolation.video-featureless-lint", "timeout=600", "host=per-host")]
isolation-video-featureless-lint:
    cargo clippy --no-deps -p acacia-video --all-targets --no-default-features --locked -- -D warnings

# video ui-only lint
[private, group("feature-isolation")]
[metadata("id=isolation.video-ui-only-lint", "timeout=600", "host=per-host")]
isolation-video-ui-only-lint:
    cargo clippy --no-deps -p acacia-video --all-targets --no-default-features --features ui --locked -- -D warnings

# video audio-only lint
[private, group("feature-isolation")]
[metadata("id=isolation.video-audio-only-lint", "timeout=600", "host=per-host")]
isolation-video-audio-only-lint:
    cargo clippy --no-deps -p acacia-video --all-targets --no-default-features --features audio --locked -- -D warnings

# audio default-feature lint
[private, group("feature-isolation")]
[metadata("id=isolation.audio-default-lint", "timeout=600", "host=per-host")]
isolation-audio-default-lint:
    cargo clippy --no-deps -p acacia-audio -p acacia-audio-core -p acacia-audio-codec -p acacia-audio-dsp -p acacia-audio-effects -p acacia-audio-spatial -p acacia-audio-clock -p acacia-audio-capture-api -p acacia-audio-analysis -p acacia-audio-pcm -p acacia-audio-voice -p acacia-audio-source-graph -p acacia-audio-midi -p acacia-audio-mixer -p acacia-audio-capture -p acacia-audio-io -p acacia-audio-event-model -p acacia-audio-bank -p acacia-audio-midi-io -p acacia-audio-mixer-control -p acacia-audio-device -p acacia-audio-event --all-targets --locked -- -D warnings

# audio 2D-only lint
[private, group("feature-isolation")]
[metadata("id=isolation.audio-2d-lint", "timeout=600", "host=per-host")]
isolation-audio-2d-lint:
    cargo clippy --no-deps -p acacia-audio -p acacia-audio-core -p acacia-audio-codec -p acacia-audio-dsp -p acacia-audio-effects -p acacia-audio-spatial -p acacia-audio-clock -p acacia-audio-capture-api -p acacia-audio-analysis -p acacia-audio-pcm -p acacia-audio-voice -p acacia-audio-source-graph -p acacia-audio-midi -p acacia-audio-mixer -p acacia-audio-capture -p acacia-audio-io -p acacia-audio-event-model -p acacia-audio-bank -p acacia-audio-midi-io -p acacia-audio-mixer-control -p acacia-audio-device -p acacia-audio-event --all-targets --features dimension-2d --locked -- -D warnings

# audio 3D-only lint
[private, group("feature-isolation")]
[metadata("id=isolation.audio-3d-lint", "timeout=600", "host=per-host")]
isolation-audio-3d-lint:
    cargo clippy --no-deps -p acacia-audio -p acacia-audio-core -p acacia-audio-codec -p acacia-audio-dsp -p acacia-audio-effects -p acacia-audio-spatial -p acacia-audio-clock -p acacia-audio-capture-api -p acacia-audio-analysis -p acacia-audio-pcm -p acacia-audio-voice -p acacia-audio-source-graph -p acacia-audio-midi -p acacia-audio-mixer -p acacia-audio-capture -p acacia-audio-io -p acacia-audio-event-model -p acacia-audio-bank -p acacia-audio-midi-io -p acacia-audio-mixer-control -p acacia-audio-device -p acacia-audio-event --all-targets --features dimension-3d --locked -- -D warnings

# audio FFI-only lint
[private, group("feature-isolation")]
[metadata("id=isolation.audio-ffi-lint", "timeout=600", "host=per-host")]
isolation-audio-ffi-lint:
    cargo clippy --no-deps -p acacia-audio -p acacia-audio-core -p acacia-audio-codec -p acacia-audio-dsp -p acacia-audio-effects -p acacia-audio-spatial -p acacia-audio-clock -p acacia-audio-capture-api -p acacia-audio-analysis -p acacia-audio-pcm -p acacia-audio-voice -p acacia-audio-source-graph -p acacia-audio-midi -p acacia-audio-mixer -p acacia-audio-capture -p acacia-audio-io -p acacia-audio-event-model -p acacia-audio-bank -p acacia-audio-midi-io -p acacia-audio-mixer-control -p acacia-audio-ffi -p acacia-audio-device -p acacia-audio-event --all-targets --features script-bridge --locked -- -D warnings

# audio wasm32 lint with the webaudio host's features
[private, group("feature-isolation")]
[metadata("id=isolation.audio-wasm-lint", "timeout=600", "host=web")]
isolation-audio-wasm-lint:
    cargo clippy --no-deps -p acacia-audio -p acacia-audio-core -p acacia-audio-codec -p acacia-audio-dsp -p acacia-audio-effects -p acacia-audio-spatial -p acacia-audio-clock -p acacia-audio-capture-api -p acacia-audio-analysis -p acacia-audio-pcm -p acacia-audio-voice -p acacia-audio-source-graph -p acacia-audio-midi -p acacia-audio-mixer -p acacia-audio-capture -p acacia-audio-io -p acacia-audio-event-model -p acacia-audio-bank -p acacia-audio-midi-io -p acacia-audio-mixer-control -p acacia-audio-device -p acacia-audio-event --target wasm32-unknown-unknown --locked -- -D warnings

# editor host lint with the editor CLI's features
[private, group("feature-isolation")]
[metadata("id=isolation.editor-host-cli-lint", "timeout=600", "host=dev-only-host")]
isolation-editor-host-cli-lint:
    cargo clippy --no-deps -p acacia-editor-host --all-targets --no-default-features --locked -- -D warnings

# editor host lint with the features the editor UI's scripts and their tests give it
[private, group("feature-isolation")]
[metadata("id=isolation.editor-host-ui-lint", "timeout=600", "host=dev-only-host")]
isolation-editor-host-ui-lint:
    cargo clippy --no-deps -p acacia-editor-host -p acacia-timeline-editor --all-targets --no-default-features --features acacia-editor-host/test-support --locked -- -D warnings

# scripting core default-feature lint
[private, group("feature-isolation")]
[metadata("id=isolation.scripting-core-default-lint", "timeout=600", "host=per-host")]
isolation-scripting-core-default-lint:
    cargo clippy --no-deps -p acacia-scripting-core -p acacia-script-fields --all-targets --locked -- -D warnings

# loader no-default-features lint
[private, group("feature-isolation")]
[metadata("id=isolation.loader-no-default-lint", "timeout=600", "host=per-host")]
isolation-loader-no-default-lint:
    cargo clippy --no-deps -p acacia-loader --no-default-features --all-targets --locked -- -D warnings

# runtime Android target lint
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-android-lint", "timeout=600", "host=android-ndk", "packages=acacia-window")]
isolation-runtime-android-lint:
    .config/just/android-ndk cargo clippy -p acacia-runtime --no-default-features --features internal-window --target aarch64-linux-android --locked -- -D warnings -A clippy::missing_const_for_thread_local

# audio I/O Android lint with the features the runtime ships
[private, group("feature-isolation")]
[metadata("id=isolation.audio-io-android-lint", "timeout=600", "host=android-ndk")]
isolation-audio-io-android-lint:
    .config/just/android-ndk cargo clippy --no-deps -p acacia-audio-io --features wav,script-bridge --target aarch64-linux-android --locked -- -D warnings

# audio I/O iOS lint with the features the runtime ships; needs no Apple SDK
[private, group("feature-isolation")]
[metadata("id=isolation.audio-io-ios-lint", "timeout=600", "host=any")]
isolation-audio-io-ios-lint:
    cargo clippy --no-deps -p acacia-audio-io --features wav,script-bridge --target aarch64-apple-ios --locked -- -D warnings

# The four player lints below compile, on a Linux host, the code that only
# another system builds: clippy over acacia-runtime and every workspace crate
# it links for that target, with the features acacia-build gives a dev build
# of a client game that enables every runtime package and leaves
# `[build.features]` at its defaults. They build no test target and link
# nothing, and need no C toolchain or SDK of the target: a package whose
# dependencies compile C for the target, or that acacia-build refuses for the
# target, is left out of that target's list, with the reason on its step.

# player lint for Windows; acacia-networking and acacia-video are left out, as ring compiles C and rav1d archives its assembly with the MSVC toolchain
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-windows-lint", "timeout=1800", "host=linux", "packages=every")]
isolation-runtime-windows-lint:
    cargo clippy --keep-going -p acacia-runtime --no-default-features --features acacia-core,scripting,scripting-rs,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,platform-accessibility,linux-x11,linux-wayland,linux-decorations,async-loading,submit-validation,runtime-codecs,parallel,input-maps,lockfree-handles,concurrent-registry,audio-vorbis,audio-wav,audio-flac,audio-mp3,audio-opus,audio-qoa,audio-convolution,audio-analysis,node-references,content-lz4,gamepad,native-dialogs,env-filter,profiler,remote-inspection --target x86_64-pc-windows-msvc --locked -- -D warnings

# player lint for macOS; acacia-networking is left out, as ring compiles C with the Xcode toolchain
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-macos-lint", "timeout=1800", "host=linux", "packages=every")]
isolation-runtime-macos-lint:
    cargo clippy --keep-going -p acacia-runtime --no-default-features --features acacia-core,scripting,scripting-rs,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-video,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,platform-accessibility,linux-x11,linux-wayland,linux-decorations,async-loading,submit-validation,runtime-codecs,parallel,input-maps,lockfree-handles,concurrent-registry,audio-vorbis,audio-wav,audio-flac,audio-mp3,audio-opus,audio-qoa,audio-convolution,audio-analysis,node-references,content-lz4,gamepad,native-dialogs,env-filter,profiler,remote-inspection --target aarch64-apple-darwin --locked -- -D warnings

# player lint for iOS, which has no gamepad backend, file dialogs or acacia-video; acacia-networking is left out, as ring compiles C with the Xcode toolchain
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-ios-lint", "timeout=1800", "host=linux", "packages=every")]
isolation-runtime-ios-lint:
    cargo clippy --keep-going -p acacia-runtime --no-default-features --features acacia-core,scripting,scripting-rs,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,platform-accessibility,linux-x11,linux-wayland,linux-decorations,async-loading,submit-validation,runtime-codecs,parallel,input-maps,lockfree-handles,concurrent-registry,audio-vorbis,audio-wav,audio-flac,audio-mp3,audio-opus,audio-qoa,audio-convolution,audio-analysis,node-references,content-lz4,env-filter,profiler,remote-inspection --target aarch64-apple-ios --locked -- -D warnings

# player lint for the web, with acacia-networking and without Rust scripts or acacia-video; the AudioWorklet host is left out, as it needs nightly build-std
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-wasm-lint", "timeout=1800", "host=web", "packages=every")]
isolation-runtime-wasm-lint:
    cargo clippy --keep-going -p acacia-runtime --no-default-features --features acacia-core,scripting,acacia-input,acacia-rendering,acacia-compute,acacia-window,acacia-rendering2d,acacia-animation2d,acacia-tilemap,acacia-lighting2d,acacia-post,acacia-rendering3d,acacia-terrain2d,acacia-terrain3d,acacia-tilemap3d,acacia-ui,acacia-audio,acacia-physics,acacia-physics2d,acacia-physics3d,acacia-cloth,acacia-environment3d,acacia-animation3d,acacia-timeline,acacia-tweening,acacia-cameras,acacia-navigation,acacia-navigation2d,acacia-navigation3d,acacia-networking,acacia-persistence,acacia-behavior,acacia-collections,acacia-particles2d,acacia-particles3d,acacia-water,platform-accessibility,linux-x11,linux-wayland,linux-decorations,async-loading,submit-validation,runtime-codecs,parallel,input-maps,lockfree-handles,concurrent-registry,audio-vorbis,audio-wav,audio-flac,audio-mp3,audio-opus,audio-qoa,audio-convolution,audio-analysis,node-references,content-lz4,gamepad,env-filter,profiler,remote-inspection --target wasm32-unknown-unknown --locked -- -D warnings

# Android lint of the runtime crates with Android code that build without the NDK, with the features the runtime gives them; acacia-runtime and acacia-winit link android-activity, which compiles C++ with the NDK, and stay with isolation.runtime-android-lint
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-crates-android-lint", "timeout=1800", "host=linux")]
isolation-runtime-crates-android-lint:
    cargo clippy --no-deps --keep-going -p acacia-audio -p acacia-audio-ffi -p acacia-audio-io -p acacia-audio-midi-io -p acacia-audio-mixer -p acacia-audio-pcm -p acacia-dylib -p acacia-paths -p acacia-rhi-wgpu -p acacia-scripting-ffi --features acacia-audio/vorbis,acacia-audio/wav,acacia-audio/flac,acacia-audio/mp3,acacia-audio/opus,acacia-audio/qoa,acacia-audio/convolution,acacia-audio/analysis,acacia-audio/script-bridge,acacia-audio/dimension-2d,acacia-audio/dimension-3d,acacia-audio-ffi/wav,acacia-audio-ffi/convolution,acacia-audio-ffi/analysis,acacia-audio-ffi/dimension-2d,acacia-audio-ffi/dimension-3d,acacia-dylib/library,acacia-scripting-ffi/dimension-2d,acacia-scripting-ffi/dimension-3d --target aarch64-linux-android --locked -- -D warnings

# runtime lint with the Rust-script and UI features
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-script-ui-lint", "timeout=600", "host=per-host", "packages=acacia-ui")]
isolation-runtime-script-ui-lint:
    cargo clippy --no-deps -p acacia-runtime --no-default-features --features scripting-rs,acacia-ui,test-support --all-targets --locked -- -D warnings

# runtime lint with the project-tests feature
[private, group("feature-isolation")]
[metadata("id=isolation.runtime-project-tests-lint", "timeout=600", "host=per-host")]
isolation-runtime-project-tests-lint:
    cargo clippy --no-deps -p acacia-runtime --all-targets --features project-tests --locked -- -D warnings

# audio backend integration targets compile independently of their isolated servers
[private, group("feature-isolation")]
[metadata("id=isolation.audio-backend-tests-check", "timeout=1200", "host=linux")]
isolation-audio-backend-tests-check:
    cargo check --locked -p acacia-audio -p acacia-audio-mixer -p acacia-audio-io -p acacia-audio-device -p acacia-audio-event --tests --features asio,jack,pipewire,pulseaudio
