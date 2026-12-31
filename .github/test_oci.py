"""The tests of oci.py, for `python3 -m unittest discover .github`. This file belongs to base-template."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import oci  # noqa: E402


class OciTest(unittest.TestCase):
    def test_self_test(self):
        self.assertTrue(oci.self_test())


if __name__ == "__main__":
    unittest.main()
