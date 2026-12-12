import os
import subprocess
import sys
import unittest
from pathlib import Path

from scraper.config import REQUIRED, Config, ConfigError, load

WORKER = Path(__file__).resolve().parent.parent
SECRET = "s3cr3t-value-do-not-leak"


def full():
    return {k: SECRET + k for k in REQUIRED}


class ConfigTest(unittest.TestCase):
    def test_all_present(self):
        c = load(full())
        self.assertIsInstance(c, Config)
        self.assertEqual(c.reddit_user_agent, SECRET + "REDDIT_USER_AGENT")

    def test_values_are_trimmed(self):
        e = full()
        e["DATABASE_URL"] = "  x  "
        self.assertEqual(load(e).database_url, "x")

    def test_each_missing_variable_is_named(self):
        for name in REQUIRED:
            e = full()
            del e[name]
            with self.assertRaises(ConfigError) as cm:
                load(e)
            self.assertEqual(cm.exception.missing, [name])

    def test_blank_counts_as_missing_and_all_are_listed(self):
        e = full()
        e["REDDIT_CLIENT_ID"] = "   "
        e["DATABASE_URL"] = ""
        with self.assertRaises(ConfigError) as cm:
            load(e)
        self.assertEqual(cm.exception.missing, ["DATABASE_URL", "REDDIT_CLIENT_ID"])

    def test_empty_environment_lists_everything(self):
        with self.assertRaises(ConfigError) as cm:
            load({})
        self.assertEqual(cm.exception.missing, list(REQUIRED))

    def test_messages_and_repr_never_contain_values(self):
        e = full()
        del e["REDDIT_CLIENT_ID"]
        with self.assertRaises(ConfigError) as cm:
            load(e)
        self.assertNotIn(SECRET, str(cm.exception))
        c = load(full())
        self.assertNotIn(SECRET, repr(c))
        self.assertNotIn(SECRET, str(c))

    def test_reads_process_environment_by_default(self):
        old = dict(os.environ)
        try:
            for k in REQUIRED:
                os.environ.pop(k, None)
            with self.assertRaises(ConfigError):
                load()
            os.environ.update(full())
            load()
        finally:
            os.environ.clear()
            os.environ.update(old)


class EntryPointTest(unittest.TestCase):
    def run_main(self, env):
        return subprocess.run(
            [sys.executable, "-m", "scraper"],
            cwd=WORKER, env={**env, "PYTHONPATH": str(WORKER)},
            capture_output=True, text=True,
        )

    def test_refuses_to_start_with_plain_message(self):
        r = self.run_main({})
        self.assertEqual(r.returncode, 78)
        self.assertIn("missing required configuration", r.stderr)
        self.assertIn("REDDIT_CLIENT_SECRET", r.stderr)
        self.assertNotIn("Traceback", r.stderr)

    def test_starts_when_complete_and_does_not_echo_values(self):
        r = self.run_main(full())
        self.assertEqual(r.returncode, 0)
        self.assertNotIn(SECRET, r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
