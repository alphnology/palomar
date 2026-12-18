"""Exercise complete and failed release inputs without network access."""

import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("formula", Path(__file__).with_name("homebrew-formula.py"))
formula = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(formula)


class ReleaseFormulaTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.assets = Path(self.temp.name)
        self.archives = []
        for _, _, target in formula.TARGETS:
            archive = self.assets / f"palomar-v1.2.3-{target}.tar.gz"
            archive.write_bytes(f"release for {target}".encode())
            checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
            archive.with_suffix("").with_suffix(".sha256").write_text(f"{checksum}  {archive.name}\n")
            self.archives.append(archive)

    def test_all_four_verified_targets_are_installable(self):
        result = formula.render("v1.2.3", self.assets)
        self.assertEqual(result.count("      url "), 4)
        self.assertEqual(result.count("      sha256 "), 4)
        self.assertIn('version "1.2.3"', result)
        self.assertIn('bin.install "palomar"', result)
        for archive in self.archives:
            self.assertIn(archive.name, result)
            self.assertIn(hashlib.sha256(archive.read_bytes()).hexdigest(), result)

    def test_corrupt_archive_is_rejected(self):
        self.archives[-1].write_bytes(b"corrupted")
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            formula.render("v1.2.3", self.assets)

    def test_missing_platform_is_rejected(self):
        self.archives[-1].unlink()
        with self.assertRaises(FileNotFoundError):
            formula.render("v1.2.3", self.assets)

    def test_checksum_cannot_name_another_asset(self):
        checksum = self.archives[0].with_suffix("").with_suffix(".sha256")
        checksum.write_text("0" * 64 + "  unexpected.tar.gz\n")
        with self.assertRaisesRegex(ValueError, "invalid checksum file"):
            formula.render("v1.2.3", self.assets)

    def test_only_stable_version_tags_are_accepted(self):
        for tag in ("main", "v1.2.3-rc.1", "v01.2.3", "../v1.2.3", 'v1.2.3"'):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                formula.render(tag, self.assets)


if __name__ == "__main__":
    unittest.main()
