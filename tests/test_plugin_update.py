"""Exercise the public updater with in-memory releases and isolated installs."""
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile


script = Path(__file__).resolve().parents[1] / "scripts/tuligo-update.py"
spec = importlib.util.spec_from_file_location("tuligo_update", script)
updater = importlib.util.module_from_spec(spec)
spec.loader.exec_module(updater)


class UpdateTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.home = Path(self.temp.name)
        self.root = self.home / "my agent/skills/tuligo"
        self.publish("0.2.9")
        network = patch.object(updater, "fetch", side_effect=lambda url: self.urls[url])
        self.fetch = network.start()
        self.addCleanup(network.stop)

    def publish(self, number, kind="skill", extra=None):
        buf = io.BytesIO()
        with ZipFile(buf, "w") as z:
            folder = "" if kind == "skill" else "skills/tuligo/"
            z.writestr(folder + "SKILL.md", f"---\nname: tuligo\n---\n{number}")
            if folder:
                info = json.dumps({"name": "tuligo", "version": number})
                z.writestr(f".{kind}-plugin/plugin.json", info)
                if kind == "codex":
                    z.writestr("plugin.json", info)
            if extra:
                z.writestr(extra, "untrusted")
        name = f"tuligo-{kind}-{number}.zip"
        data = buf.getvalue()
        self.url = f"{updater.RELEASES}/download/v{number}/{name}"
        self.urls = {self.url: data,
                     updater.RELEASES + "/latest/download/SHA256SUMS.txt":
                     f"{updater.digest(data)}  {name}\n".encode()}

    def test_install_dry_run_numeric_upgrade_and_no_downgrade(self):
        self.assertEqual(updater.sync(self.root, "skill", True)["status"], "available")
        self.assertFalse(self.root.exists())
        updater.sync(self.root, "skill")
        self.publish("0.2.10")
        self.assertEqual(updater.sync(self.root, "skill")["installed"], "0.2.10")
        self.assertIn("0.2.10", (self.root / "SKILL.md").read_text())
        self.fetch.reset_mock()
        self.publish("0.2.8")
        self.assertEqual(updater.sync(self.root, "skill")["installed"], "0.2.10")
        self.assertEqual(self.fetch.call_count, 1)

    def test_clients_and_local_changes(self):
        for kind in ("codex", "qoder", "skill"):
            self.publish("0.3.0", kind)
            root = self.home / kind
            updater.sync(root, kind)
            (root / "notes.md").write_text("local")
            self.publish("0.3.1", kind)
            with self.assertRaisesRegex(ValueError, "local edits"):
                updater.sync(root, kind)
            self.assertEqual((root / "notes.md").read_text(), "local")
        with self.assertRaisesRegex(ValueError, "Unmanaged"):
            updater.sync(self.home, "skill")

    def test_corrupt_unavailable_and_unsafe_releases_keep_previous_skill(self):
        updater.sync(self.root, "skill")
        self.publish("0.3.0")
        self.urls[self.url] += b"broken"
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            updater.sync(self.root, "skill")
        self.publish("0.3.0", extra="../escape")
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            updater.sync(self.root, "skill")
        self.fetch.side_effect = TimeoutError("offline")
        with self.assertRaises(TimeoutError):
            updater.sync(self.root, "skill")
        self.assertEqual(updater.installed(self.root, "skill"), "0.2.9")

    def test_swap_failure_restores_original(self):
        updater.sync(self.root, "skill")
        self.publish("0.3.0")
        rename = Path.rename

        def fail_new(path, target):
            if path.name == "next":
                raise PermissionError("locked")
            return rename(path, target)

        with patch.object(Path, "rename", fail_new), self.assertRaises(PermissionError):
            updater.sync(self.root, "skill")
        self.assertEqual(updater.installed(self.root, "skill"), "0.2.9")

    def test_scheduler_is_scoped_and_reversible(self):
        # Never touch the developer's actual scheduler or home.
        with patch.object(Path, "home", return_value=self.home), patch.object(subprocess, "run") as run:
            run.return_value = subprocess.CompletedProcess([], 0, b"# other job\n", b"")
            task = updater.schedule(self.root, "skill", True)
            command = run.call_args
            self.assertIn("sync", str(command))
            self.assertIn(task, str(command))
            self.assertEqual(updater.schedule(self.root, "skill", False), task)
            self.assertNotIn("sync", str(run.call_args))
