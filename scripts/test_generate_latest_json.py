import hashlib
import importlib.util
import tempfile
import unittest
from pathlib import Path

MODULE_PATH = Path(__file__).with_name("generate-latest-json.py")
SPEC = importlib.util.spec_from_file_location("generate_latest_json", MODULE_PATH)
assert SPEC and SPEC.loader
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)


class GenerateLatestJsonTests(unittest.TestCase):
    def test_classify_artifact_handles_all_docsy_targets(self):
        self.assertEqual(MOD.classify_artifact("Docsy_aarch64.app.tar.gz"), ("macos", "aarch64"))
        self.assertEqual(MOD.classify_artifact("Docsy_x64.app.tar.gz"), ("macos", "x86_64"))
        self.assertEqual(MOD.classify_artifact("Docsy_1.2.1_aarch64.dmg"), ("macos", "aarch64"))
        self.assertEqual(MOD.classify_artifact("Docsy_1.2.1_x64.dmg"), ("macos", "x86_64"))
        self.assertEqual(MOD.classify_artifact("Docsy_1.2.1_x64-setup.exe"), ("windows", "x86_64"))
        self.assertEqual(MOD.classify_artifact("Docsy_1.2.1_x86-setup.exe"), ("windows", "x86"))
        self.assertIsNone(MOD.classify_artifact("SHA256SUMS.txt"))
        self.assertIsNone(MOD.classify_artifact("BUILD-MANIFEST.json"))

    def test_build_latest_manifest_computes_hashes_and_metadata(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tar_file = root / "Docsy_aarch64.app.tar.gz"
            win_x86 = root / "Docsy_1.2.1_x86-setup.exe"
            ignored = root / "SHA256SUMS.txt"
            tar_file.write_bytes(b"tar-payload")
            win_x86.write_bytes(b"win-x86-payload")
            ignored.write_text("ignored", encoding="utf-8")

            manifest = MOD.build_latest_manifest(
                version="v1.2.1",
                tag="v1.2.1",
                repo="muxiaoxiii/docsy",
                notes="## 修复\n- 测试说明",
                artifacts=[tar_file, win_x86, ignored],
                published_at="2026-12-08T12:00:00Z",
            )

            self.assertEqual(manifest["version"], "1.2.1")
            self.assertEqual(manifest["releaseName"], "Docsy v1.2.1")
            self.assertEqual(manifest["releaseUrl"], "https://github.com/muxiaoxiii/docsy/releases/tag/v1.2.1")
            self.assertEqual(manifest["publishedAt"], "2026-12-08T12:00:00Z")
            self.assertEqual(len(manifest["assets"]), 2)
            by_name = {a["name"]: a for a in manifest["assets"]}
            self.assertEqual(by_name["Docsy_aarch64.app.tar.gz"]["os"], "macos")
            self.assertEqual(by_name["Docsy_aarch64.app.tar.gz"]["arch"], "aarch64")
            self.assertEqual(by_name["Docsy_aarch64.app.tar.gz"]["size"], len(b"tar-payload"))
            self.assertEqual(
                by_name["Docsy_aarch64.app.tar.gz"]["sha256"],
                hashlib.sha256(b"tar-payload").hexdigest(),
            )
            self.assertEqual(
                by_name["Docsy_aarch64.app.tar.gz"]["url"],
                "Docsy_aarch64.app.tar.gz",
            )
            self.assertEqual(by_name["Docsy_1.2.1_x86-setup.exe"]["os"], "windows")
            self.assertEqual(by_name["Docsy_1.2.1_x86-setup.exe"]["arch"], "x86")
            self.assertEqual(
                by_name["Docsy_1.2.1_x86-setup.exe"]["sha256"],
                hashlib.sha256(b"win-x86-payload").hexdigest(),
            )
            self.assertEqual(manifest["releaseNotes"], "## 修复\n- 测试说明")

    def test_build_latest_manifest_fails_loudly_on_missing_or_empty_artifacts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            missing = root / "Docsy_aarch64.app.tar.gz"
            with self.assertRaises(FileNotFoundError):
                MOD.build_latest_manifest(
                    version="1.5.2",
                    tag="v1.5.2",
                    repo="muxiaoxiii/docsy",
                    notes="",
                    artifacts=[missing],
                )
            ignored = root / "SHA256SUMS.txt"
            ignored.write_text("abc", encoding="utf-8")
            with self.assertRaises(ValueError):
                MOD.build_latest_manifest(
                    version="1.5.2",
                    tag="v1.5.2",
                    repo="muxiaoxiii/docsy",
                    notes="",
                    artifacts=[ignored],
                )


if __name__ == "__main__":
    unittest.main()
