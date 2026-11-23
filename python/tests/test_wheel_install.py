"""Smoke test the installed wheel."""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

import pytest


def test_wheel_builds_and_installs():
    """Build a wheel, install it in a temp venv, run foci-trace-analyze --help."""
    try:
        import build  # noqa: F401
    except ImportError:
        pytest.skip("build module not available")

    repo_root = Path(__file__).resolve().parents[2]

    with tempfile.TemporaryDirectory() as tmpdir:
        tmppath = Path(tmpdir)

        # Build wheel
        dist_dir = tmppath / "dist"
        subprocess.run(
            [sys.executable, "-m", "build", "--wheel", "--outdir", str(dist_dir)],
            cwd=repo_root,
            check=True,
            capture_output=True,
        )

        # Find the wheel
        wheels = list(dist_dir.glob("*.whl"))
        assert len(wheels) == 1, f"Expected one wheel, found {len(wheels)}"
        wheel = wheels[0]

        # Create and activate a venv
        venv_dir = tmppath / "venv"
        subprocess.run(
            [sys.executable, "-m", "venv", str(venv_dir)],
            check=True,
            capture_output=True,
        )

        # Find the venv python
        if sys.platform == "win32":
            venv_python = venv_dir / "Scripts" / "python.exe"
        else:
            venv_python = venv_dir / "bin" / "python"

        # Install the wheel
        subprocess.run(
            [str(venv_python), "-m", "pip", "install", str(wheel)],
            check=True,
            capture_output=True,
        )

        # Find the installed script
        if sys.platform == "win32":
            script_name = "foci-trace-analyze.exe"
            script_path = venv_dir / "Scripts" / script_name
        else:
            script_name = "foci-trace-analyze"
            script_path = venv_dir / "bin" / script_name

        # Verify it exists
        assert script_path.exists(), f"Expected {script_path} to exist"

        # Run --help
        result = subprocess.run(
            [str(script_path), "--help"],
            capture_output=True,
            text=True,
        )

        assert result.returncode == 0, f"foci-trace-analyze --help failed: {result.stderr}"
        assert "usage:" in result.stdout.lower() or "analyze" in result.stdout.lower()
