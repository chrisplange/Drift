"""Runs blender_headless.py and says whether it passed, by its own verdict as well as its exit
code:

    python integrations/blender/tests/run_headless.py

with a Python that has the ``bpy`` module (``pip install bpy``). Blender can end a script without
an error, or crash after the script is done, so neither one says enough alone:

- No verdict: the test failed, whatever the exit code.
- The verdict, and then another exit code than 0: Blender crashed on quitting. That fails too. No
  Blender the add-on supports does so by itself, so it is something the add-on left behind, and
  whoever quits Blender with it on would see the crash.
"""

import os
import subprocess
import sys

VERDICT = "Drift profiles: headless test passed"
TEST = os.path.join(os.path.dirname(os.path.abspath(__file__)), "blender_headless.py")


def judge(said_passed, code):
    """What is wrong, or None."""
    if not said_passed:
        return "the headless test didn't pass: it ended without its verdict (exit code {})".format(
            code
        )
    if code != 0:
        return "the headless test passed, then Blender crashed on quitting (exit code {})".format(
            code
        )
    return None


def run(test=TEST):
    """Run a test script, showing what it says as it goes."""
    # (What Python still holds is lost when Blender crashes: the verdict has to be out by then.)
    env = dict(os.environ, PYTHONUNBUFFERED="1")
    said_passed = False
    with subprocess.Popen(
        [sys.executable, test], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env
    ) as job:
        for line in job.stdout:
            line = line.decode("utf-8", "replace").rstrip()
            print(line, flush=True)
            said_passed |= line == VERDICT
    return judge(said_passed, job.returncode)


if __name__ == "__main__":
    wrong = run()
    if wrong:
        # (GitHub shows such a line on the pull request.)
        sys.exit("::error title=Blender add-on::" + wrong)
