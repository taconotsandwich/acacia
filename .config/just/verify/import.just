# import fixture worker
[private, group("fast"), group("editor"), group("replay"), group("test-framework"), group("coreclr"), group("gpu")]
[metadata("id=import.fixture-worker", "timeout=1800", "host=dev-only-host", "resource=acacia-dev-test-bin")]
import-fixture-worker:
    cargo run -p acacia-dev-fixtures --locked -- fixture import-worker

# acacia-build sibling import worker fixture
[private, group("fast")]
[metadata("id=import.build-libtest-worker", "timeout=1200", "host=dev-only-host")]
import-build-libtest-worker: import-fixture-worker
    cargo run -p acacia-dev-fixtures --locked -- build-import-fixture target/acacia-dev/import-fixture-worker/debug/acacia-import-worker
