"""Measure manual command wrappers against isolated native runs on Unix."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import venv

MANIFEST = Path(__file__).resolve().parents[1] / "tests/comparison/workloads.json"
PACKAGES = sorted([f"demo{i}" for i in range(1, 60)] + ["long-example-package-for-testing"])


def prepare_uv(repo, env, uv):
    # No package manager, downloads or installed distributions are needed.
    root = repo / ".venv"
    venv.EnvBuilder(symlinks=True).create(root)
    (site,) = (root / "lib").glob("python*/site-packages")
    for name in PACKAGES:
        metadata = site / f"{name.replace('-', '_')}-1.0.dist-info"
        metadata.mkdir()
        (metadata / "METADATA").write_text(
            f"Metadata-Version: 2.1\nName: {name}\nVersion: 1.0\n"
        )
    env.update(
        FIXTURE_UV=str(uv), UV_OFFLINE="1", UV_NO_CONFIG="1", UV_PYTHON_DOWNLOADS="never"
    )


def evaluate(case, stdout, stderr, status, native):
    errors = []
    for stream, output in (("stdout", stdout), ("stderr", stderr)):
        for fact in case.get(stream, []):
            if fact.encode() not in output:
                errors.append(f"missing {stream}: {fact}")
        for fact in case.get("forbidden", []):
            if fact.encode() in output:
                errors.append(f"unexpected {stream}: {fact}")
        if case.get("exact") and output != native[stream]:
            errors.append(f"changed {stream}")
    if case.get("package_table"):
        rows = [line.split() for line in native["stdout"].splitlines()[2:]]
        if stdout != native["stdout"] and [line.split() for line in stdout.splitlines()] != rows:
            errors.append("changed package rows")
        if stderr != native["stderr"]:
            errors.append("changed stderr")
    if status != case["exit"]:
        errors.append(f"expected exit {case['exit']}, received {status}")
    return errors


def prepare(root, case, executables):
    git = executables["git"]
    repo = root / "repo"
    repo.mkdir()
    env = dict(
        HOME=str(root),
        PATH=str(root),
        LC_ALL="C",
        TZ="UTC",
        TERM="dumb",
        NO_COLOR="1",
        COLUMNS="80",
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_TERMINAL_PROMPT="0",
        GIT_ALLOW_PROTOCOL="",
        GIT_PAGER="cat",
        TMPDIR=str(root),
    )
    if case["argv"][0] == "git":

        def setup(*args):
            subprocess.run(
                [git, *args],
                env=env,
                cwd=repo,
                check=True,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
            )

        setup("init", "-q", "-b", "main")
        for name in ("example.txt", "old name.txt"):
            (repo / name).write_text(name + "\n")
        setup("add", ".")
        setup(
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "initial",
        )
        if case["id"] in ("dirty", "porcelain"):
            (repo / "example.txt").write_text("changed\n")
        if case["id"] == "rename":
            setup("mv", "old name.txt", "new name.txt")
    if case["argv"][0] == "uv":
        prepare_uv(repo, env, executables["uv"])
    if "pytest_source" in case:
        shutil.copyfile(MANIFEST.with_name(case["pytest_source"]), repo / "test_sum.py")
        (repo / "pytest.ini").write_text("[pytest]\n")
        env.update(
            FIXTURE_PYTEST=str(executables["pytest"]),
            PYTEST_DISABLE_PLUGIN_AUTOLOAD="1",
            PYTHONNOUSERSITE="1",
        )
    tool = root / case["argv"][0]
    tool.write_text(
        f"#!{sys.executable} -I\n" + MANIFEST.with_name("child.py").read_text()
    )
    tool.chmod(0o700)
    env["FIXTURE_GIT"] = git
    return env, repo


def capture(argv, env, repo, ready_ack=None):
    start = time.monotonic()
    first = None
    streams = {"stdout": b"", "stderr": b""}
    with (
        subprocess.Popen(
            argv,
            cwd=repo,
            env=env,
            start_new_session=True,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as proc,
        selectors.DefaultSelector() as poll,
    ):
        for name in streams:
            poll.register(getattr(proc, name), selectors.EVENT_READ, name)
        try:
            while poll.get_map():
                remaining = 10 - (time.monotonic() - start)
                if remaining <= 0:
                    raise subprocess.TimeoutExpired(argv, 10)
                for key, _ in poll.select(remaining):
                    chunk = os.read(key.fd, 65536)
                    if chunk:
                        first = first or time.monotonic()
                        streams[key.data] += chunk
                        if ready_ack is not None and b"worker ready" in streams["stdout"]:
                            ready_ack.touch()
                            ready_ack = None
                    else:
                        poll.unregister(key.fd)
            status = proc.wait(timeout=10 - (time.monotonic() - start))
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            raise
    elapsed = time.monotonic() - start
    return (
        streams,
        status,
        round(elapsed * 1000, 3),
        round((first - start) * 1000, 3) if first else None,
    )


def run(case, binary, executables):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        env, repo = prepare(root, case, executables)
        prefix = [str(binary)] if binary else []
        ready_ack = root / "ready.ack" if case["id"] == "follow" else None
        streams, status, duration, first = capture(prefix + case["argv"], env, repo, ready_ack)
        trace = root / "calls"
        calls = (
            [json.loads(line) for line in trace.read_text().splitlines()]
            if trace.exists()
            else []
        )
        return (
            streams,
            dict(
                child_argv=calls,
                exit=status if status >= 0 else None,
                signal=-status if status < 0 else None,
                duration_ms=duration,
                first_byte_ms=first,
                stdout_bytes=len(streams["stdout"]),
                stderr_bytes=len(streams["stderr"]),
            ),
            status,
        )


def compare(case, tools, executables):
    results = {}
    for label, binary in tools.items():
        streams, row, status = run(case, binary, executables)
        total = row["stdout_bytes"] + row["stderr_bytes"]
        if label == "native":
            native, baseline = streams, total
        row["errors"] = evaluate(case, **streams, status=status, native=native)
        if label == "native" and case.get("package_table"):
            rows = [line.split() for line in streams["stdout"].splitlines()[2:]]
            if rows != [[name.encode(), b"1.0"] for name in PACKAGES]:
                row["errors"].append("unexpected native package inventory")
        row["same_argv"] = row["child_argv"] == [case["argv"]]
        row["saved_bytes"] = baseline - total
        row["exact"] = streams == native
        results[label] = row
    return results


def comparable_run(row):
    return row["same_argv"] and not row["errors"]


def paired(cases):
    included = []
    excluded = []
    totals = {"native": 0, "tapas": 0, "candidate": 0}
    for name, case in cases.items():
        if not all(comparable_run(case[label]) for label in totals):
            excluded.append(name)
            continue
        included.append(name)
        for label in totals:
            totals[label] += case[label]["stdout_bytes"] + case[label]["stderr_bytes"]
    native = totals["native"]
    return dict(
        included=included,
        excluded=excluded,
        native_bytes=native,
        tapas_bytes=totals["tapas"],
        candidate_bytes=totals["candidate"],
        tapas_reduction=(native - totals["tapas"]) / native if native else None,
        candidate_reduction=(native - totals["candidate"]) / native if native else None,
    )


def summarize(cases, label):
    comparable = [
        case[label]
        for case in cases.values()
        if comparable_run(case["native"]) and comparable_run(case[label])
    ]
    saved = sum(row["saved_bytes"] for row in comparable)
    baseline = saved + sum(
        row["stdout_bytes"] + row["stderr_bytes"] for row in comparable
    )
    return dict(
        comparable=len(comparable),
        workloads=len(cases),
        native_bytes=baseline,
        saved_bytes=saved,
        reduction=saved / baseline if baseline else None,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--candidate", type=Path, help="additional trusted wrapper")
    parser.add_argument("--uv", type=Path, help="trusted uv executable for offline package cases")
    parser.add_argument("--pytest", type=Path, help="trusted pytest executable for real test cases")
    args = parser.parse_args()
    git = shutil.which("git")
    if not git:
        parser.error("Git is required")
    tools = {"native": None, "tapas": args.binary.resolve(strict=True)}
    if args.candidate:
        tools["candidate"] = args.candidate.resolve(strict=True)
    manifest = json.loads(MANIFEST.read_text())
    executables = {"git": git}
    workloads = manifest["cases"].copy()
    for name, path in (("uv", args.uv), ("pytest", args.pytest)):
        if path:
            executables[name] = path.resolve(strict=True)
            workloads.extend(manifest[f"{name}_cases"])
    cases = {case["id"]: compare(case, tools, executables) for case in workloads}
    report = dict(
        version=manifest["version"],
        os=platform.system(),
        arch=platform.machine(),
        git=subprocess.check_output([git, "--version"], text=True).strip(),
        sha256={
            k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in tools.items() if v
        },
        cases=cases,
        summary={k: summarize(cases, k) for k in tools if k != "native"},
    )
    for name, path in executables.items():
        if name != "git":
            report["sha256"][name] = hashlib.sha256(path.read_bytes()).hexdigest()
    if args.candidate:
        report["paired"] = paired(cases)
    print(json.dumps(report, indent=2))
    return int(
        any(
            row["errors"] or not row["same_argv"]
            for case in cases.values()
            for row in case.values()
        )
    )


if __name__ == "__main__":
    sys.exit(main())
