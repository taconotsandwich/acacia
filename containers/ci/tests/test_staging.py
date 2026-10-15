from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_lib.common import Error
from ci_lib.staging import approved_image


class ImageApproval(unittest.TestCase):
    def setUp(self):
        self.receipt = {"complete": True, "platform": "linux/amd64", "revision": "1" * 40,
                        "images": [{"variant": "rust", "passed": True,
                                    "reference": "localhost:5055/server@sha256:" + "2" * 64,
                                    "image_id": "sha256:" + "3" * 64}]}

    def test_preserves_the_exact_published_digest(self):
        self.assertEqual(approved_image(self.receipt, "rust"), self.receipt["images"][0])

    def test_rejects_incomplete_failed_mutable_and_ambiguous_receipts(self):
        for change in (lambda r: r.update(complete=False),
                       lambda r: r["images"][0].update(passed=False),
                       lambda r: r["images"][0].update(reference="localhost:5055/server:latest"),
                       lambda r: r["images"].append(deepcopy(r["images"][0]))):
            receipt = deepcopy(self.receipt)
            change(receipt)
            with self.assertRaises(Error):
                approved_image(receipt, "rust")
