"""Version and build information shown in the app.

Release builds get a generated ``src/_build_info.py`` (written by
``scripts/write_build_info.py`` in the build workflow). When running from a
source checkout, the git commit is read instead. Anything else shows "dev".
"""

import subprocess
from pathlib import Path

from . import __version__

try:  # Written at build time; not committed.
    from ._build_info import BUILD_COMMIT, BUILD_DATE, BUILD_NUMBER  # type: ignore
except ImportError:  # pragma: no cover - depends on environment
    BUILD_NUMBER = ""
    BUILD_COMMIT = ""
    BUILD_DATE = ""


def _git_commit() -> str:
    """Short commit hash of a source checkout, or "" if unavailable."""
    repo_root = Path(__file__).resolve().parent.parent
    if not (repo_root / ".git").exists():
        return ""
    try:
        result = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=repo_root,
            capture_output=True,
            text=True,
            timeout=2,
        )
    except (OSError, subprocess.SubprocessError):
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


def _resolve_commit() -> str:
    return BUILD_COMMIT or _git_commit()


APP_VERSION = __version__
COMMIT = _resolve_commit()


def build_label() -> str:
    """Short build label, e.g. "build 42 (1b022da)", "build 1b022da" or "dev build"."""
    if BUILD_NUMBER and COMMIT:
        return f"build {BUILD_NUMBER} ({COMMIT})"
    if BUILD_NUMBER:
        return f"build {BUILD_NUMBER}"
    if COMMIT:
        return f"dev build ({COMMIT})"
    return "dev build"


def version_label() -> str:
    """Version plus build, e.g. "v1.5.1 · build 42 (1b022da)"."""
    return f"v{APP_VERSION} \u00b7 {build_label()}"


def full_version_text() -> str:
    """Multi-part text for the Settings/About area."""
    text = f"Version {APP_VERSION}, {build_label()}"
    if BUILD_DATE:
        text += f"\nBuilt {BUILD_DATE}"
    return text
