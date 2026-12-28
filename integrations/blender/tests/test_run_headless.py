"""The headless test's runner goes by the verdict and the exit code, without Blender."""

import contextlib
import io
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import run_headless  # noqa: E402

PASSED = "print({!r})\n".format(run_headless.VERDICT)


class Runner(unittest.TestCase):
    def outcome(self, script):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "stand_in.py")
            with open(path, "w", encoding="utf-8") as f:
                f.write(script)
            with contextlib.redirect_stdout(io.StringIO()):
                return run_headless.run(path)

    def test_a_pass_passes(self):
        self.assertIsNone(self.outcome(PASSED))
        self.assertIsNone(self.outcome(PASSED + "print('Blender quit')"))

    def test_a_failure_fails(self):
        self.assertIn("without its verdict", self.outcome("assert False"))

    def test_no_verdict_fails_whatever_the_exit_code(self):
        self.assertIn("without its verdict", self.outcome("import os; os._exit(0)"))
        about = "print('Drift profiles: headless test passed?')"
        self.assertIn("without its verdict", self.outcome(about))

    def test_a_crash_after_the_verdict_fails_and_says_so(self):
        self.assertIn("crashed on quitting", self.outcome(PASSED + "import os; os.abort()"))

    def test_the_verdict_is_the_one_the_test_gives(self):
        with open(run_headless.TEST, encoding="utf-8") as f:
            self.assertIn('print("{}")'.format(run_headless.VERDICT), f.read())


if __name__ == "__main__":
    unittest.main()
