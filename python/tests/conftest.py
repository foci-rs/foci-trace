"""Pytest configuration and fixtures."""

import os
import shutil
import subprocess
from pathlib import Path

import pytest


@pytest.fixture(scope="session", autouse=True)
def build_foci_trace_binary() -> None:
    """Build the foci-trace binary once per test session and set FOCI_TRACE_BIN."""
    # Check if cargo is available
    if shutil.which("cargo") is None:
        pytest.skip("cargo not found in PATH; skipping tests that require foci-trace binary")

    # Find the workspace root (parent of python/ directory)
    test_dir = Path(__file__).parent
    workspace_root = test_dir.parent.parent

    # Build the binary
    result = subprocess.run(
        ["cargo", "build", "-p", "foci-trace", "--release"],
        cwd=workspace_root,
        capture_output=True,
        text=True,
    )

    if result.returncode != 0:
        pytest.fail(f"Failed to build foci-trace binary:\n{result.stderr}")

    # Set the environment variable for the session
    binary_path = workspace_root / "target" / "release" / "foci-trace"
    os.environ["FOCI_TRACE_BIN"] = str(binary_path)
