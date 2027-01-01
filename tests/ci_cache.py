"""Check the workflow's Cargo cache boundaries with PyYAML."""

from pathlib import Path
import unittest

import yaml


class CargoCacheTest(unittest.TestCase):
    def test_cache_boundaries(self):
        workflow = Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml"
        jobs = yaml.safe_load(workflow.read_text())["jobs"]
        downloads = {"~/.cargo/registry", "~/.cargo/git"}
        for job, targets in (
            ("test", [downloads | {"target"}]),
            ("linux", [downloads | {"target"}]),
            ("windows", [downloads | {"target/debug"}, {"target/release"}]),
        ):
            with self.subTest(job=job):
                steps = jobs[job]["steps"]
                caches = [s["with"] for s in steps if s.get("uses", "").startswith("actions/cache@")]
                self.assertEqual([set(c["path"].splitlines()) for c in caches], targets)
                for cache in caches:
                    for field in ("github.job", "runner.os", "hashFiles('Cargo.lock')"):
                        self.assertIn(field, cache["key"])
                if job == "windows":
                    release = next(s for s in steps if s.get("run", "").startswith("cargo build"))
                    self.assertIn(release["env"]["RUSTFLAGS"], caches[1]["key"])
                    self.assertNotEqual(caches[0]["key"], caches[1]["key"])


if __name__ == "__main__":
    unittest.main()
