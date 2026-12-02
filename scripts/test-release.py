import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("check_release", Path(__file__).with_name("check-release.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

class ReleaseTests(unittest.TestCase):
    def test_semver(self):
        self.assertGreater(module.semver("1.10.0"), module.semver("1.2.0"))
        for invalid in ("v1.2.3", "01.2.3", "1.2", "1.2.3-dev", "../1.2.3"):
            with self.assertRaises(SystemExit):
                module.semver(invalid)

    def test_candidate_order(self):
        self.assertLess(module.release_version("1.1.0-rc.1"), module.release_version("1.1.0-rc.2"))
        self.assertLess(module.release_version("1.1.0-rc.2"), module.release_version("1.1.0"))
        self.assertLess(module.release_version("1.0.1"), module.release_version("1.1.0-rc.2"))
        for invalid in ("1.1.0-rc.0", "1.1.0-rc.01", "1.1.0-beta"):
            with self.assertRaises(SystemExit):
                module.release_version(invalid)

    def test_release_documents(self):
        old = Path.cwd()
        with tempfile.TemporaryDirectory() as directory:
            try:
                os.chdir(directory)
                Path("Cargo.toml").write_text('[package]\nversion = "1.2.0"\n')
                Path("CHANGELOG.md").write_text("## [1.2.0] - 2026-12-02\n- Feature\n")
                Path("releases").mkdir()
                notes = Path("releases/1.2.0.md")
                with self.assertRaises(SystemExit):
                    module.validate("1.2.0")
                notes.write_text("\n".join("## " + h + "\n- Verified entry" for h in ["Điểm mới", "Sửa lỗi", "Tương thích và cập nhật", "Kiểm thử", "Giới hạn còn lại"]))
                module.validate("1.2.0")
                with self.assertRaises(SystemExit):
                    module.validate("1.2.1")
                notes.write_text(notes.read_text() + "\nTODO\n")
                with self.assertRaises(SystemExit):
                    module.validate("1.2.0")
            finally:
                os.chdir(old)

if __name__ == "__main__":
    unittest.main()
