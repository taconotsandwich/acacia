# import fixture worker
[group("fast"), group("editor"), group("replay"), group("ui-doc"), group("input"), group("test-framework"), group("acceptance"), group("coreclr"), group("gpu"), group("gpu-software"), group("gpu-shell"), group("dogfood-runtime"), group("mac"), group("linux"), group("all")]
[metadata("id=import.fixture-worker", "timeout=600", "host=unix-desktop")]
import-fixture-worker:
    rm -f target/acacia-dev/import-fixture-worker/debug/acacia-import-worker
    cargo run -p acacia-dev -- fixture import-worker

# acacia-build sibling import worker fixture
[group("mac"), group("all")]
[metadata("id=import.build-libtest-worker", "timeout=1200", "host=macos-aarch64")]
import-build-libtest-worker: import-fixture-worker
    cargo run -p acacia-dev -- build-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker
