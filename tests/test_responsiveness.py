"""Regression tests for the UI freezes in issues #2, #5 and #7.

None of these need a display: they check that the code the UI thread calls
never waits on the network, and that background queries can't hang forever.
"""

import json
import socket
import struct
import threading
import time

import pytest

from src.addon.manager import AddonManager
from src.addon.models import Addon, PackType
from src.config import config
from src.server import status as status_module
from src.server.status import (
    BedrockServerStatus,
    ServerStatusQuery,
    get_cached_server_version,
    parse_version,
)


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

RAKNET_MAGIC = bytes.fromhex("00ffff00fefefefefdfdfdfd12345678")


def start_fake_bedrock_server(version="1.21.50"):
    """Answer RakNet unconnected pings on a free UDP port, like a Bedrock server."""
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    motd = (
        f"MCPE;Test Server;766;{version};2;10;1;Bedrock level;Survival;1;{port};{port};"
    ).encode()

    def loop():
        while True:
            try:
                data, addr = sock.recvfrom(2048)
            except OSError:
                return
            pong = (
                b"\x1c" + data[1:9] + b"\x00" * 8 + RAKNET_MAGIC
                + struct.pack(">H", len(motd)) + motd
            )
            sock.sendto(pong, addr)

    threading.Thread(target=loop, daemon=True).start()
    return sock, port


@pytest.fixture(autouse=True)
def reset_status_cache(monkeypatch):
    monkeypatch.setattr(status_module, "_cached_version", None)
    monkeypatch.setattr(status_module, "_cached_version_parts", None)
    monkeypatch.setattr(status_module, "_last_result", None)
    config._config["last_known_server_version"] = None
    yield


@pytest.fixture
def no_network(monkeypatch):
    """Fail the test if anything tries a Bedrock status query."""
    import mcstatus

    class Forbidden:
        def __init__(self, *args, **kwargs):
            raise AssertionError("status query made where none is allowed")

    monkeypatch.setattr(mcstatus, "BedrockServer", Forbidden)


@pytest.fixture
def local_server(tmp_path, monkeypatch):
    """A local Bedrock server folder with one world and three behavior packs."""
    root = tmp_path / "bds"
    (root / "worlds" / "Bedrock level").mkdir(parents=True)
    for index in range(3):
        pack = root / "behavior_packs" / f"pack{index}"
        pack.mkdir(parents=True)
        (pack / "manifest.json").write_text(
            json.dumps(
                {
                    "format_version": 2,
                    "header": {
                        "name": f"Pack {index}",
                        "uuid": f"uuid-{index}",
                        "version": [1, 0, 0],
                        "min_engine_version": [1, 20, 0],
                    },
                    "modules": [{"type": "data", "uuid": f"m-{index}", "version": [1, 0, 0]}],
                }
            )
        )
    (root / "bedrock_server").write_text("")
    monkeypatch.setitem(config._config, "connection_type", "local")
    monkeypatch.setitem(config._config, "server_path", str(root))
    return root


# ---------------------------------------------------------------------------
# Version parsing (issue #2: string min_engine_version crashed startup)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "value, expected",
    [
        ([1, 20, 0], [1, 20, 0]),
        ("1.20.0", [1, 20, 0]),
        ("1.21", [1, 21, 0]),
        (["1", "20", "30"], [1, 20, 30]),
        ("1.20.0-beta", [1, 20, 0]),
        (2, [2, 0, 0]),
        (None, None),
        ("", None),
        ({"bad": 1}, None),
    ],
)
def test_parse_version(value, expected):
    assert parse_version(value) == expected


def test_string_min_engine_version_does_not_crash(no_network):
    manifest = {
        "header": {
            "name": "Actions & Stuff",
            "uuid": "abc",
            "version": "1.0.0",
            "min_engine_version": "1.21.0",
        }
    }
    addon = Addon.from_manifest_data(manifest, PackType.BEHAVIOR, "behavior_packs/as")
    assert addon is not None
    assert addon.min_engine_version == [1, 21, 0]
    assert addon.version == [1, 0, 0]

    config._config["last_known_server_version"] = "1.20.80"
    assert addon.is_compatible is False
    config._config["last_known_server_version"] = "1.21.50"
    assert addon.is_compatible is True


# ---------------------------------------------------------------------------
# No network from code the UI thread runs (issues #5 and #7)
# ---------------------------------------------------------------------------


def test_is_compatible_never_queries_the_server(no_network):
    addon = Addon.from_manifest_data(
        {"header": {"name": "x", "uuid": "u", "min_engine_version": [1, 20, 0]}},
        PackType.BEHAVIOR,
        "behavior_packs/x",
    )
    # No cached version at all: assume compatible, without asking the server.
    assert addon.is_compatible is True


def test_import_version_check_never_queries_the_server(no_network):
    from src.addon.importer import AddonImporter

    config._config["last_known_server_version"] = "1.20.0"
    ok, warning = AddonImporter.check_version_compatibility("1.21.0")
    assert ok is False and "1.21.0" in warning


def test_successful_query_feeds_the_cache():
    sock, port = start_fake_bedrock_server("1.21.50")
    try:
        result = ServerStatusQuery("127.0.0.1", port).query()
    finally:
        sock.close()
    assert result.online and result.version == "1.21.50"
    assert get_cached_server_version() == [1, 21, 50]


# ---------------------------------------------------------------------------
# A hanging status query can't hang its caller (issue #7)
# ---------------------------------------------------------------------------


def test_hanging_query_returns_by_deadline(monkeypatch):
    import mcstatus

    release = threading.Event()

    class HangingServer:
        def __init__(self, *args, **kwargs):
            pass

        def status(self):
            release.wait(30)
            raise TimeoutError

    monkeypatch.setattr(mcstatus, "BedrockServer", HangingServer)
    monkeypatch.setattr(status_module, "QUERY_DEADLINE_SECONDS", 0.5)

    try:
        start = time.monotonic()
        result = ServerStatusQuery("127.0.0.1", 1).query()
        assert time.monotonic() - start < 2
        assert result.online is False

        # While the first query is still stuck, a second one returns at once
        # instead of starting another stuck thread.
        start = time.monotonic()
        second = ServerStatusQuery("127.0.0.1", 1).query()
        assert time.monotonic() - start < 0.2
        assert second.online is False
    finally:
        release.set()


# ---------------------------------------------------------------------------
# World pack files are read once and kept in step with writes
# ---------------------------------------------------------------------------


def test_world_files_are_cached_and_written(local_server, monkeypatch):
    manager = AddonManager()
    manager.refresh()
    assert manager.get_worlds() == ["Bedrock level"]
    packs = manager.get_behavior_packs()
    assert len(packs) == 3

    world_file = local_server / "worlds" / "Bedrock level" / "world_behavior_packs.json"
    for pack in packs:
        assert manager.enable_addon(pack, "Bedrock level")

    on_disk = [p["pack_id"] for p in json.loads(world_file.read_text())]
    assert on_disk == ["uuid-0", "uuid-1", "uuid-2"]

    assert manager.move_addon_priority(packs[2], "Bedrock level", -1)
    on_disk = [p["pack_id"] for p in json.loads(world_file.read_text())]
    assert on_disk == ["uuid-0", "uuid-2", "uuid-1"]

    # Reads for the UI now come from memory, not the server.
    from src.server import filesystem

    def fail(*args, **kwargs):
        raise AssertionError("server read during UI update")

    with monkeypatch.context() as patch:
        patch.setattr(filesystem.server_fs, "read_json", fail)
        patch.setattr(filesystem.server_fs, "exists", fail)
        positions = manager.get_world_pack_positions(
            "Bedrock level", "world_behavior_packs.json"
        )
        assert positions == {"uuid-0": 0, "uuid-2": 1, "uuid-1": 2}
        assert manager.is_addon_enabled_in_world(packs[1], "Bedrock level")
        assert manager.get_worlds() == ["Bedrock level"]

    assert manager.disable_addon(packs[0], "Bedrock level")
    on_disk = [p["pack_id"] for p in json.loads(world_file.read_text())]
    assert on_disk == ["uuid-2", "uuid-1"]


def test_monitor_caches_server_exists(local_server):
    from src.server.monitor import ServerMonitor

    monitor = ServerMonitor()
    assert monitor.last_known_server_exists is None
    monitor.check_status()
    assert monitor.last_known_server_exists is True


def test_subpack_selection_goes_through_the_cache(local_server):
    pack_dir = local_server / "behavior_packs" / "pack0"
    manifest = json.loads((pack_dir / "manifest.json").read_text())
    manifest["subpacks"] = [{"folder_name": "low", "name": "Low"}]
    (pack_dir / "manifest.json").write_text(json.dumps(manifest))

    manager = AddonManager()
    manager.refresh()
    pack = next(p for p in manager.get_behavior_packs() if p.uuid == "uuid-0")
    assert manager.enable_addon(pack, "Bedrock level")
    assert manager.set_addon_subpack(pack, "Bedrock level", "low")
    assert manager.get_addon_subpack(pack, "Bedrock level") == "low"

    world_file = local_server / "worlds" / "Bedrock level" / "world_behavior_packs.json"
    assert json.loads(world_file.read_text())[0]["subpack"] == "low"

    # Editing a returned entry must not change the cache.
    entries = manager.get_world_pack_entries("Bedrock level", "world_behavior_packs.json")
    entries[0]["subpack"] = "tampered"
    assert manager.get_addon_subpack(pack, "Bedrock level") == "low"
