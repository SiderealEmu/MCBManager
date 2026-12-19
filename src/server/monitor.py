"""Server monitoring functionality."""

import platform
import subprocess
import sys
import time
from pathlib import Path
from typing import Optional

from ..config import config
from .filesystem import server_fs
from .status import BedrockServerStatus, ServerStatusQuery

# In SFTP mode, a positive "server files exist" answer is reused for this long
# so the poll doesn't stat the remote folder every few seconds.
SERVER_EXISTS_CACHE_SECONDS = 60.0


def _get_subprocess_startupinfo():
    """Get subprocess startupinfo to hide console window on Windows."""
    if sys.platform == "win32":
        startupinfo = subprocess.STARTUPINFO()
        startupinfo.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startupinfo.wShowWindow = subprocess.SW_HIDE
        return startupinfo
    return None


class ServerMonitor:
    """Monitors Minecraft Bedrock server status."""

    BEDROCK_PROCESS_NAMES = ["bedrock_server", "bedrock_server.exe", "bedrock-server"]

    def __init__(self):
        self._is_running = False
        self._process_name: Optional[str] = None
        self._server_exists: Optional[bool] = None
        self._server_exists_checked_at = 0.0
        self._server_exists_signature: Optional[tuple] = None
        self._last_query_status: Optional[BedrockServerStatus] = None

    def check_status(self) -> bool:
        """Check if the Bedrock server is running.

        This can block on the network or on a subprocess, so call it from a
        background thread. The UI should read is_running and
        last_known_server_exists instead.
        """
        self._refresh_server_exists()

        is_running = False

        # In SFTP mode, infer running status from Bedrock status query.
        if config.connection_type == "sftp":
            try:
                status = ServerStatusQuery().query()
                self._last_query_status = status
                is_running = status.online
            except Exception:
                is_running = False
            self._is_running = is_running
            self._process_name = None
            return self._is_running

        self._last_query_status = None
        self._process_name = None
        system = platform.system()

        try:
            if system == "Windows":
                is_running = self._check_windows()
            else:  # macOS, Linux and others
                is_running = self._check_unix()
        except Exception:
            is_running = False

        self._is_running = is_running
        return self._is_running

    def _refresh_server_exists(self) -> None:
        """Update the cached server_exists() answer (may block on SFTP)."""
        signature = (
            config.connection_type,
            config.server_path,
            config.sftp_host,
            config.sftp_remote_path,
        )
        now = time.monotonic()
        if (
            config.connection_type == "sftp"
            and self._server_exists
            and signature == self._server_exists_signature
            and now - self._server_exists_checked_at < SERVER_EXISTS_CACHE_SECONDS
        ):
            return

        try:
            exists = self.server_exists()
        except Exception:
            exists = False

        self._server_exists = exists
        self._server_exists_checked_at = now
        self._server_exists_signature = signature

    def _check_windows(self) -> bool:
        """Check for running server on Windows."""
        try:
            output = subprocess.check_output(
                ["tasklist", "/FI", "IMAGENAME eq bedrock_server.exe"],
                stderr=subprocess.DEVNULL,
                text=True,
                startupinfo=_get_subprocess_startupinfo(),
                creationflags=subprocess.CREATE_NO_WINDOW
                if sys.platform == "win32"
                else 0,
            )
            if "bedrock_server.exe" in output.lower():
                self._process_name = "bedrock_server.exe"
                return True
        except subprocess.SubprocessError:
            pass
        return False

    def _check_unix(self) -> bool:
        """Check for running server on Unix-like systems."""
        try:
            output = subprocess.check_output(
                ["pgrep", "-l", "-f", "bedrock_server"],
                stderr=subprocess.DEVNULL,
                text=True,
            )
            if output.strip():
                self._process_name = "bedrock_server"
                return True
        except subprocess.SubprocessError:
            pass

        # Fallback: check with ps
        try:
            output = subprocess.check_output(
                ["ps", "aux"], stderr=subprocess.DEVNULL, text=True
            )
            for name in self.BEDROCK_PROCESS_NAMES:
                if name in output:
                    self._process_name = name
                    return True
        except subprocess.SubprocessError:
            pass

        return False

    @property
    def is_running(self) -> bool:
        """Get the last known running status."""
        return self._is_running

    @property
    def last_known_server_exists(self) -> Optional[bool]:
        """Result of the last server_exists() check, or None before the first poll."""
        return self._server_exists

    @property
    def last_query_status(self) -> Optional[BedrockServerStatus]:
        """Bedrock status from the last SFTP-mode poll, if any."""
        return self._last_query_status

    @property
    def process_name(self) -> Optional[str]:
        """Get the detected process name."""
        return self._process_name

    def get_server_executable(self) -> Optional[Path]:
        """Get the path to the server executable."""
        if config.connection_type == "sftp":
            return None

        if not config.is_server_configured():
            return None

        server_path = Path(config.server_path)

        # Check for different executable names
        for name in self.BEDROCK_PROCESS_NAMES:
            exe_path = server_path / name
            if exe_path.exists():
                return exe_path

        return None

    def server_exists(self) -> bool:
        """Check if the server executable exists."""
        if config.connection_type == "sftp":
            # SFTP servers may not expose or run the executable from the same host.
            return (
                server_fs.exists("server.properties")
                or server_fs.exists("behavior_packs")
                or server_fs.exists("resource_packs")
            )

        return self.get_server_executable() is not None

    def get_status_text(self) -> str:
        """Get a human-readable status string."""
        if not config.is_server_configured():
            return "Not Configured"

        if not self.server_exists():
            return "Server Not Found"

        self.check_status()

        if self._is_running:
            return "Running"
        else:
            return "Stopped"
