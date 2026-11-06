# import fixture worker
[group("fast"), group("editor"), group("replay"), group("ui-doc"), group("input"), group("test-framework"), group("acceptance"), group("coreclr"), group("gpu"), group("gpu-shell"), group("dogfood-runtime"), group("dev-support-environment")]
[metadata("id=import.fixture-worker", "timeout=1800", "host=dev-support-environment", "resource=acacia-dev-test-bin")]
import-fixture-worker:
    cargo run -p acacia-dev-fixtures -- fixture import-worker

# acacia-build sibling import worker fixture
[group("fast"), group("dev-support-environment")]
[metadata("id=import.build-libtest-worker", "timeout=1200", "host=dev-support-environment")]
import-build-libtest-worker: import-fixture-worker
    cargo run -p acacia-dev-fixtures -- build-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker
