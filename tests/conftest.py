"""Test setup: keep the app's config out of the real home folder."""

import os
import sys
import tempfile
from pathlib import Path

_home = tempfile.mkdtemp(prefix="mcbmanager-test-home-")
os.environ["HOME"] = _home
os.environ["USERPROFILE"] = _home

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
