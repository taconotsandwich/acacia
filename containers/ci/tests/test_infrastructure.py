import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.common import Error
from ci_lib.infrastructure import down


class ClusterShutdown(unittest.TestCase):
    def test_completed_evidence_is_retained_before_node_deletion(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            inputs = root / "runs/ci-test/input"
            inputs.mkdir(parents=True)
            (inputs / "spec.json").write_text(json.dumps({"id": "ci-test"}))
            config = {"state": str(root), "cluster": "test", "namespace": "ci", "kubeconfig": "test"}
            order = []
            with patch("ci_lib.results.observe", return_value={"terminal": True}), \
                    patch("ci_lib.results.collect", side_effect=lambda *a: order.append("collect")), \
                    patch("ci_lib.lifecycle.cleanup", side_effect=lambda *a: order.append("cleanup")), \
                    patch("ci_lib.infrastructure.ensure_node_owned", return_value=True), \
                    patch("ci_lib.infrastructure.kube", return_value=SimpleNamespace(stdout='{"items": []}')), \
                    patch("ci_lib.infrastructure.kind", side_effect=lambda *a: order.append("delete")):
                down(config)
            self.assertEqual(order, ["collect", "cleanup", "delete"])
            with patch("ci_lib.results.observe", return_value={"terminal": False}), \
                    patch("ci_lib.infrastructure.kind") as delete:
                with self.assertRaises(Error):
                    down(config)
                delete.assert_not_called()
