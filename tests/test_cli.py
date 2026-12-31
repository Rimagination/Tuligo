"""No device, render, network or external review required."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import tomllib
import unittest
from unittest.mock import patch

from tuligo import __version__, api, cli
from tuligo.engine import proof


class CliTests(unittest.TestCase):
    def invoke(self, *arguments):
        stdout, stderr = StringIO(), StringIO()
        with redirect_stdout(stdout), redirect_stderr(stderr):
            code = cli.main([*arguments, "--json"])
        self.assertEqual(len(stdout.getvalue().splitlines()), 1)
        result = json.loads(stdout.getvalue())
        self.assertEqual(result["ok"], code == 0)
        self.assertEqual(result["schema"], 1)
        return code, result

    def test_release_version(self):
        root = Path(__file__).resolve().parents[1]
        version = tomllib.loads((root / "pyproject.toml").read_text("utf8"))["project"]["version"]
        self.assertEqual(__version__, version)
        runtime = root / "src/tuligo/engine/runtime"
        self.assertEqual(tomllib.loads((runtime / "Cargo.toml").read_text("utf8"))["package"]["version"], version)
        packages = tomllib.loads((runtime / "Cargo.lock").read_text("utf8"))["package"]
        self.assertEqual([p["version"] for p in packages if p["name"] == "waterframe"], [version])
        code, data = self.invoke("--version")
        self.assertEqual((code, data["version"], data["result"]), (0, version, "Tuligo " + version))
        for folder in ("", ".codex-plugin", ".qoder-plugin"):
            manifest = root / "plugins" / "tuligo" / folder / "plugin.json"
            self.assertEqual(json.loads(manifest.read_text("utf8"))["version"], version, str(manifest))
        for page in ("README.md", "README.en.md"):
            self.assertIn(f"**{version}**", (root / page).read_text("utf8"), page)
        self.assertIn(f"## {version}", (root / "CHANGELOG.md").read_text("utf8").splitlines())

    def test_read_guide_and_reject_traversal(self):
        self.assertIn("buildings", self.invoke("guide")[1]["result"]["topics"])
        self.assertEqual(1, self.invoke("guide", "../standard")[0])

    def test_paths_and_no_overwrite(self):
        with TemporaryDirectory() as folder:
            out = Path(folder) / "工程 A"
            self.assertEqual(0, self.invoke("start", str(out))[0])
            original = (out / "start.json").read_bytes()
            self.assertEqual(1, self.invoke("start", str(out))[0])
            self.assertEqual(original, (out / "start.json").read_bytes())

    def test_bad_arguments(self):
        self.assertEqual(2, self.invoke("build")[0])
        self.assertEqual(1, self.invoke("photo", "missing", "unused", "--levels", "9")[0])
        self.assertEqual(2, self.invoke("render", ".", "--full-recompute", "--reuse-from", "a")[0])

    def test_assets_have_stable_shape(self):
        for count in [1, 2]:
            code, data = self.invoke("assets", "--limit", str(count))
            self.assertEqual(code, 0)
            self.assertEqual(len(data["result"]), count)
            self.assertIn("id", data["result"][0])

    def test_runtime_scoped_to_job(self):
        with (patch.object(proof.aec_release, "ensure", return_value=("dir", {})) as ensure,
              patch.object(proof.aec_release, "executable", return_value="test"),
              patch.object(proof.subprocess, "check_output", return_value=b'["contrast"]'),
              patch.object(proof.revisions, "device", return_value="gpu") as device):
            runtime = proof.Runtime()
            self.assertEqual(runtime.prepare({}, False), runtime.prepare({}, False))
            self.assertEqual((ensure.call_count, device.call_count), (1, 1))
            proof.Runtime().prepare({}, False)
            self.assertEqual((ensure.call_count, device.call_count), (2, 2))

    def test_verify_rejects_preview(self):
        with TemporaryDirectory() as folder:
            (Path(folder)/"render.json").write_text('{"preview":true}', encoding="utf8")
            with self.assertRaisesRegex(ValueError, "full photo"):
                api.verify(folder, folder)

    def test_no_accidental_review(self):
        with TemporaryDirectory() as folder:
            for args in [("refine", folder, folder), ("trial", folder),
                         ("review", folder, "image.jpg")]:
                self.assertNotEqual(self.invoke(*args)[0], 0)

