"""Test user-only Firefox registration under an isolated temporary HOME."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class Registration(unittest.TestCase):
    def test_lifecycle(self):
        root = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as home:
            installer = root / "scripts/browser-install"
            if len(sys.argv) == 2:
                km = Path(sys.argv[1]).resolve()
                command = [km.with_name("km-firefox")]
            else:
                km = Path(home) / "km"
                km.touch(mode=0o700)
                command = [installer, km]

            def run(*args, ok=True):
                result = subprocess.run([*command, *args], env=dict(os.environ, HOME=home),
                                        capture_output=True, text=True, timeout=5)
                self.assertEqual(result.returncode == 0, ok, result.stderr)
                return result.stdout

            path = Path(home) / ".mozilla/native-messaging-hosts/org.kernmantle.browser.json"
            run()
            run()
            host = json.loads(path.read_text())
            self.assertEqual(host["path"], str(km))
            extension = json.loads((root / "browser/firefox/manifest.json").read_text())
            self.assertEqual(host["allowed_extensions"], [extension["browser_specific_settings"]["gecko"]["id"]])
            run("--remove")
            self.assertFalse(path.exists())
            run("--remove")
            for content in ('{"name":"unrelated"}', 'invalid'):
                path.write_text(content)
                run(ok=False)
                run("--remove", ok=False)
                self.assertEqual(path.read_text(), content)
            path.unlink()
            path.symlink_to(Path(home) / "other")
            run(ok=False)
            run("--remove", ok=False)
            self.assertTrue(path.is_symlink())


if __name__ == "__main__":
    unittest.main(argv=sys.argv[:1])
