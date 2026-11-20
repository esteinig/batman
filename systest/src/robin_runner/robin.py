# SPDX-License-Identifier: AGPL-3.0-or-later
"""Starting, watching and stopping ROBIN.

The runner drives whichever ROBIN is given as a command, for example `robin` from a ROBIN fork
installed in the current environment, or `conda run --no-capture-output -n robin-fork robin`.
ROBIN runs `robin workflow <watch folder>` headless and keeps watching until it is stopped; the
runner stops it once its output has been quiet for a while after the last chunk.

ROBIN asks for a research-use acknowledgment on start. The runner never answers it: the operator
reads ROBIN's disclaimer and sets `ROBIN_RESEARCH_ACK` themselves, otherwise ROBIN exits at once
and the runner reports that.
"""

from __future__ import annotations

import contextlib
import os
import signal
import subprocess
import sys
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import IO

from robin_runner.errors import RunnerError
from robin_runner.replay import Clock, SystemClock

#: ROBIN's workflow for batman: the four classifiers, MGMT, copy number, fusions and coverage.
DEFAULT_WORKFLOW = "mgmt,cnv,fusion,target,sturgeon,nanodx,pannanodx,random_forest"


@dataclass(frozen=True)
class RobinConfig:
    """How to call ROBIN."""

    #: The command that runs ROBIN's CLI, e.g. `["robin"]`.
    command: Sequence[str] = ("robin",)
    workflow: str = DEFAULT_WORKFLOW
    target_panel: str = "rCNS2"
    center: str = "batman-systest"
    reference: Path | None = None
    #: Further `robin workflow` options, passed as given.
    extra: Sequence[str] = field(default_factory=tuple)

    def workflow_args(self, watch_dir: Path, work_dir: Path) -> list[str]:
        """The full `robin workflow` command line."""
        args = [
            *self.command,
            "workflow",
            str(watch_dir),
            "--work-dir",
            str(work_dir),
            "--workflow",
            self.workflow,
            "--target-panel",
            self.target_panel,
            "--center",
            self.center,
            "--no-gui",
            "--no-progress",
        ]
        if self.reference is not None:
            args += ["--reference", str(self.reference)]
        return args + list(self.extra)


def robin_version(config: RobinConfig) -> str:
    """`robin --version`, or why it could not be read."""
    try:
        done = subprocess.run(
            [*config.command, "--version"],
            capture_output=True,
            text=True,
            timeout=300,
            check=False,
            stdin=subprocess.DEVNULL,
        )
    except (OSError, subprocess.TimeoutExpired) as e:
        return f"unknown ({e})"
    text = (done.stdout or done.stderr).strip().splitlines()
    return text[-1] if text else f"unknown (exit {done.returncode})"


class RobinProcess:
    """A running `robin workflow`."""

    def __init__(self, args: list[str], log: Path) -> None:
        self.args = args
        self.log = log
        log.parent.mkdir(parents=True, exist_ok=True)
        self._log: IO[bytes] = log.open("wb")
        posix = sys.platform != "win32"
        try:
            self.proc = subprocess.Popen(
                args,
                stdin=subprocess.DEVNULL,
                stdout=self._log,
                stderr=subprocess.STDOUT,
                start_new_session=posix,
            )
        except OSError as e:
            self._log.close()
            raise RunnerError(f"could not start ROBIN ({args[0]}): {e}") from e

    def exited(self) -> int | None:
        """The exit code, if ROBIN has exited."""
        return self.proc.poll()

    def check_running(self, during: str) -> None:
        """Fails with the end of ROBIN's log if it has exited."""
        code = self.exited()
        if code is not None:
            raise RunnerError(
                f"ROBIN exited with code {code} {during}; end of {self.log}:\n{self.tail()}"
            )

    def tail(self, lines: int = 20) -> str:
        """The last lines of ROBIN's log."""
        self._log.flush()
        try:
            text = self.log.read_text(errors="replace")
        except OSError:
            return ""
        return "\n".join(text.splitlines()[-lines:])

    def stop(self, grace_s: float = 120.0) -> int:
        """Stops ROBIN like Ctrl-C, then harder if it does not exit; returns the exit code."""
        if self.proc.poll() is None:
            self._signal(signal.SIGINT)
            try:
                self.proc.wait(timeout=grace_s)
            except subprocess.TimeoutExpired:
                self._signal(signal.SIGTERM)
                try:
                    self.proc.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    self.proc.kill()
                    self.proc.wait()
        self._log.close()
        return self.proc.returncode

    def _signal(self, sig: signal.Signals) -> None:
        if sys.platform == "win32":
            self.proc.terminate()
            return
        with contextlib.suppress(ProcessLookupError):
            os.killpg(self.proc.pid, sig)


def latest_change(root: Path) -> float:
    """The latest modification time of any file under `root` (0 if none)."""
    latest = 0.0
    if not root.exists():
        return latest
    for p in root.rglob("*"):
        try:
            if p.is_file():
                latest = max(latest, p.stat().st_mtime)
        except OSError:
            continue
    return latest


def wait_until_quiet(
    robin: RobinProcess,
    work_dir: Path,
    *,
    quiet_s: float,
    timeout_s: float,
    poll_s: float = 10.0,
    clock: Clock | None = None,
) -> float:
    """Waits until nothing under `work_dir` has changed for `quiet_s` seconds since the call.

    The quiet time counts from the later of the call (the last chunk) and ROBIN's last output.
    Returns the seconds waited. Fails if ROBIN exits meanwhile or `timeout_s` passes.
    """
    clock = clock or SystemClock()
    start = clock.monotonic()
    since = clock.now().timestamp()
    while True:
        robin.check_running("while the analysis was finishing")
        waited = clock.monotonic() - start
        idle = clock.now().timestamp() - max(since, latest_change(work_dir))
        if idle >= quiet_s:
            return waited
        if waited >= timeout_s:
            raise RunnerError(
                f"ROBIN's output did not settle within {timeout_s / 60:.0f} min of the last chunk"
            )
        clock.sleep(min(poll_s, max(quiet_s - idle, 0.1)))
