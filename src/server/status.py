"""Server status querying using mcstatus."""

import threading
import time
from dataclasses import dataclass
from typing import List, Optional

from ..config import config

# Per-attempt socket timeout handed to mcstatus.
QUERY_TIMEOUT_SECONDS = 3.0
# Hard ceiling on one status query, however mcstatus behaves. mcstatus retries
# and resolves DNS on its own, so its timeout alone does not bound the call.
QUERY_DEADLINE_SECONDS = 8.0
# How long a port read from server.properties is reused before reading again.
PORT_CACHE_SECONDS = 60.0

# Only one network query runs at a time. If one is stuck, later callers get the
# last result instead of piling up more stuck threads.
_query_slot = threading.Lock()

# Last version seen from a successful query, shared by every caller.
_cache_lock = threading.Lock()
_cached_version: Optional[str] = None
_cached_version_parts: Optional[List[int]] = None
_last_result = None  # Optional[BedrockServerStatus]


def parse_version(value) -> Optional[List[int]]:
    """Turn a version given as a list, tuple, string or number into [major, minor, patch].

    Manifests in the wild use "1.20.0", [1, 20, 0], ["1", "20", "0"] and other
    shapes. Returns None when nothing usable can be read.
    """
    if value is None:
        return None

    if isinstance(value, (int, float)) and not isinstance(value, bool):
        parts = [int(value)]
    elif isinstance(value, str):
        parts = []
        for piece in value.strip().split("."):
            digits = ""
            for char in piece.strip():
                if not char.isdigit():
                    break
                digits += char
            if not digits:
                break
            parts.append(int(digits))
    elif isinstance(value, (list, tuple)):
        parts = []
        for piece in value:
            try:
                parts.append(int(piece))
            except (TypeError, ValueError):
                parsed = parse_version(piece) if isinstance(piece, str) else None
                if not parsed:
                    break
                parts.append(parsed[0])
    else:
        return None

    if not parts:
        return None
    return (parts + [0, 0, 0])[:3]


def _remember_status(status: "BedrockServerStatus") -> None:
    """Store a query result so other callers can use it without the network."""
    global _cached_version, _cached_version_parts, _last_result
    with _cache_lock:
        _last_result = status
        if status.online and status.version:
            _cached_version = status.version
            _cached_version_parts = status.version_parts


def get_cached_server_version() -> Optional[List[int]]:
    """Return the server version without touching the network.

    Uses the last successful status query from this session, then the version
    saved in config from an earlier session. Safe to call from the UI thread.
    """
    with _cache_lock:
        if _cached_version_parts:
            return list(_cached_version_parts)

    return parse_version(config.last_known_server_version)


def get_cached_server_version_string() -> Optional[str]:
    """Return the version string from the cache, without the network."""
    with _cache_lock:
        if _cached_version:
            return _cached_version
    return config.last_known_server_version


@dataclass
class BedrockServerStatus:
    """Status information from a Bedrock server."""

    version: Optional[str] = None
    version_parts: Optional[List[int]] = None
    players_online: int = 0
    players_max: int = 0
    motd: Optional[str] = None
    map_name: Optional[str] = None
    gamemode: Optional[str] = None
    latency: Optional[float] = None
    online: bool = False
    error: Optional[str] = None

    @property
    def version_string(self) -> str:
        """Get version as display string."""
        return self.version if self.version else "Unknown"


class ServerStatusQuery:
    """Queries Minecraft Bedrock server status using mcstatus."""

    def __init__(self, host: Optional[str] = None, port: Optional[int] = None):
        """Initialize the status query.

        Args:
            host: Server hostname or IP address.
            port: Server port. If None, will try to read from server.properties.
        """
        self.host = host or config.server_status_host
        self._port = port
        self._last_status: Optional[BedrockServerStatus] = None
        self._cached_port: Optional[int] = None
        self._cached_port_at = 0.0

    @property
    def port(self) -> int:
        """Get the server port."""
        if self._port is not None:
            return self._port

        # server.properties may live on an SFTP server, so don't re-read it on
        # every poll.
        now = time.monotonic()
        if (
            self._cached_port is not None
            and now - self._cached_port_at < PORT_CACHE_SECONDS
        ):
            return self._cached_port

        # Try to get port from server.properties
        from .properties import ServerProperties

        port = 19132  # Default Bedrock port
        try:
            props = ServerProperties()
            if props.load():
                port = props.server_port
        except Exception:
            pass

        self._cached_port = port
        self._cached_port_at = now
        return port

    def query(self) -> BedrockServerStatus:
        """Query the server for its current status.

        Blocks for at most QUERY_DEADLINE_SECONDS, even if mcstatus hangs.
        Never call this from the UI thread: use get_cached_server_version() there.

        Returns:
            BedrockServerStatus with server information, or error details if failed.
        """
        if not _query_slot.acquire(blocking=False):
            # Another query is still running (possibly stuck). Reuse what we have.
            with _cache_lock:
                previous = _last_result
            self._last_status = previous or BedrockServerStatus(
                online=False, error="Status query already in progress"
            )
            return self._last_status

        result: List[BedrockServerStatus] = []

        def run() -> None:
            try:
                result.append(self._query_blocking())
            finally:
                _query_slot.release()

        worker = threading.Thread(target=run, name="bedrock-status-query", daemon=True)
        worker.start()
        worker.join(QUERY_DEADLINE_SECONDS)

        if result:
            self._last_status = result[0]
        else:
            # The worker keeps the slot until mcstatus gives up, so stuck
            # queries can't stack up behind this one.
            self._last_status = BedrockServerStatus(
                online=False, error="Server not responding (timeout)"
            )

        _remember_status(self._last_status)
        return self._last_status

    def _query_blocking(self) -> "BedrockServerStatus":
        """Run the mcstatus query on the current thread."""
        try:
            from mcstatus import BedrockServer
        except ImportError:
            return BedrockServerStatus(
                online=False,
                error="mcstatus library not installed. Run: pip install mcstatus",
            )

        try:
            server = BedrockServer(self.host, self.port, timeout=QUERY_TIMEOUT_SECONDS)
            status = server.status()

            # Parse version into parts
            version_parts = None
            version_name = None
            if status.version and status.version.name:
                # Version format is typically "1.20.81"
                version_name = status.version.name
                version_parts = parse_version(version_name)

            return BedrockServerStatus(
                version=version_name,
                version_parts=version_parts,
                players_online=status.players.online if status.players else 0,
                players_max=status.players.max if status.players else 0,
                motd=status.motd.raw if status.motd else None,
                map_name=status.map_name,
                gamemode=status.gamemode,
                latency=status.latency,
                online=True,
            )

        except TimeoutError:
            return BedrockServerStatus(
                online=False, error="Server not responding (timeout)"
            )
        except ConnectionRefusedError:
            return BedrockServerStatus(
                online=False, error="Connection refused"
            )
        except OSError as e:
            # Network-related errors
            return BedrockServerStatus(
                online=False, error=f"Network error: {str(e)}"
            )
        except Exception as e:
            return BedrockServerStatus(
                online=False,
                error=f"Failed to query server: {type(e).__name__}: {str(e)}",
            )

    @property
    def last_status(self) -> Optional[BedrockServerStatus]:
        """Get the last queried status without making a new request."""
        return self._last_status

    def get_version(self) -> Optional[str]:
        """Query and return just the server version string.

        Returns:
            Version string like "1.20.81", or None if query failed.
        """
        status = self.query()
        return status.version if status.online else None

    def get_version_parts(self) -> Optional[List[int]]:
        """Query and return the server version as a list of integers.

        Returns:
            Version as [major, minor, patch], or None if query failed.
        """
        status = self.query()
        return status.version_parts if status.online else None


def get_server_version() -> Optional[List[int]]:
    """Query the server over the network for its version.

    Blocks for up to QUERY_DEADLINE_SECONDS: keep it off the UI thread, and
    prefer get_cached_server_version() where a recent value is good enough.

    Returns:
        Version as [major, minor, patch], or None if server is not running or query failed.
    """
    query = ServerStatusQuery()
    return query.get_version_parts()


def get_server_version_string() -> Optional[str]:
    """Convenience function to get the server version as a string.

    Returns:
        Version string like "1.20.81", or None if server is not running or query failed.
    """
    query = ServerStatusQuery()
    return query.get_version()
