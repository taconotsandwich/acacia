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

# acacia-import graph pipeline worker integration tests
[private]
[metadata("id=import.graph-pipeline", "timeout=1200", "host=dev-only-host", "resource=acacia-cli-bin,acacia-import-worker-bin", "kind=libtest", "packages=acacia-graph,acacia-rendering3d")]
[metadata("fixtures=import-worker")]
import-graph-pipeline: import-fixture-worker
    cargo test --locked -p acacia-import --no-default-features --features import-worker-fixtures,test-graph --test integration -- import_graph_pipeline::

# acacia-import model parity worker integration tests
[private]
[metadata("id=import.model-parity", "timeout=1200", "host=dev-only-host", "resource=acacia-cli-bin,acacia-import-worker-bin", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
import-model-parity: import-fixture-worker
    cargo test --locked -p acacia-import --no-default-features --features import-worker-fixtures,acacia-import-gltf,acacia-import-fbx,test-animation3d --test integration -- import_model_parity::

# acacia-import sprite worker integration tests
[private]
[metadata("id=import.sprite", "timeout=1200", "host=dev-only-host", "resource=acacia-cli-bin,acacia-import-worker-bin", "kind=libtest", "packages=every")]
[metadata("fixtures=import-worker")]
import-sprite: import-fixture-worker
    cargo test --locked -p acacia-import --no-default-features --features import-worker-fixtures,acacia-animation2d,test-animation3d --test integration -- import_sprite::

# acacia-import terrain worker integration tests
[private]
[metadata("id=import.terrain", "timeout=1200", "host=dev-only-host", "resource=acacia-cli-bin,acacia-import-worker-bin", "kind=libtest", "packages=acacia-terrain3d,acacia-ui")]
[metadata("fixtures=import-worker")]
import-terrain: import-fixture-worker
    cargo test --locked -p acacia-import --no-default-features --features import-worker-fixtures,test-terrain3d --test integration -- import_terrain::

# acacia-import UI documents worker integration tests
[private]
[metadata("id=import.ui-documents", "timeout=1200", "host=dev-only-host", "resource=acacia-cli-bin,acacia-import-worker-bin", "kind=libtest", "packages=acacia-ui")]
[metadata("fixtures=import-worker")]
import-ui-documents: import-fixture-worker
    cargo test --locked -p acacia-import --no-default-features --features import-worker-fixtures,test-ui --test integration -- import_ui_documents::
