"""Version and build information shown in the Python app.

Release builds are made from the Tauri app now, so this only covers
running the Python app from source: it shows the git commit it runs from.
"""

import subprocess
from pathlib import Path

from . import __version__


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


APP_VERSION = __version__
COMMIT = _git_commit()


def build_label() -> str:
    """Short build label, e.g. "dev build (1b022da)" or "dev build"."""
    return f"dev build ({COMMIT})" if COMMIT else "dev build"


def version_label() -> str:
    """Version plus build, e.g. "v1.5.1 · dev build (1b022da)"."""
    return f"v{APP_VERSION} \u00b7 {build_label()}"


def full_version_text() -> str:
    """Text for the Settings dialog."""
    return f"Version {APP_VERSION}, {build_label()}"
