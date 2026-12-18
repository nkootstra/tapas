"""Installed under the fixture command name in each disposable PATH."""

import json
import os
from pathlib import Path
import sys
import time

tool = Path(sys.argv[0])
args = sys.argv[1:]
with (tool.parent / "calls").open("a") as log:
    print(json.dumps([tool.name, *args]), file=log)

if tool.name == "git":
    os.execv(os.environ["FIXTURE_GIT"], ["git", *args])
if tool.name == "uv":
    if args not in (["pip", "list"], ["pip", "list", "--format", "json"],
                    ["pip", "list", "--format", "freeze"]):
        sys.exit(64)
    os.execv(os.environ["FIXTURE_UV"], ["uv", *args])
if tool.name == "pytest" and "FIXTURE_PYTEST" in os.environ:
    if args not in ([], ["-q"]):
        sys.exit(64)
    pytest = os.environ["FIXTURE_PYTEST"]
    os.execv(pytest, [pytest, *args])
if tool.name == "pytest" and args == ["-q"]:
    print("""F
=================================== FAILURES ===================================
__________________________________ test_total __________________________________
    def test_total():
>       assert total == 42
E       assert 41 == 42

test_sum.py:7: AssertionError
=========================== short test summary info ============================
FAILED test_sum.py::test_total - assert 41 == 42
1 failed in 0.01s""")
    sys.exit(1)
if tool.name == "docker" and args == ["logs", "--follow", "worker"]:
    print("worker ready", flush=True)
    time.sleep(0.15)
    print("warning: retry", file=sys.stderr)
    print("worker stopped")
    sys.exit(0)
sys.exit(64)
