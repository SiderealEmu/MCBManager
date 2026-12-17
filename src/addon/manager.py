"""Addon management functionality."""

import json
import threading
from typing import Dict, List, Optional, Set

from ..server import server_fs
from .models import Addon, PackType, load_json_text_with_comments


class AddonManager:
    """Manages addon discovery, enabling, and disabling."""

    def __init__(self):
        self._behavior_packs: List[Addon] = []
        self._resource_packs: List[Addon] = []
        self._development_behavior_packs: List[Addon] = []
        self._development_resource_packs: List[Addon] = []
        # Filled by refresh(), which runs off the UI thread, so the UI can read
        # worlds and load order without waiting on SFTP.
        self._worlds: Optional[List[str]] = None
        self._world_pack_cache: Dict[str, list] = {}
        self._cache_lock = threading.RLock()

    def refresh(self) -> None:
        """Refresh the list of installed addons.

        Reads the whole server over the filesystem layer, which may be SFTP.
        Call it from a background thread.
        """
        with self._cache_lock:
            self._world_pack_cache = {}
            self._worlds = None
        self._worlds = self._scan_worlds()

        self._behavior_packs = self._scan_packs(
            PackType.BEHAVIOR, "behavior_packs"
        )
        self._resource_packs = self._scan_packs(
            PackType.RESOURCE, "resource_packs"
        )
        self._development_behavior_packs = self._scan_packs(
            PackType.BEHAVIOR, "development_behavior_packs"
        )
        self._development_resource_packs = self._scan_packs(
            PackType.RESOURCE, "development_resource_packs"
        )
        self._disable_conflicting_duplicates_in_world_json()
        self._update_enabled_status()

    def prefetch_icons(self) -> None:
        """Download pack icons so addon cards can show them without waiting.

        Slow over SFTP (a few round trips per pack), so the app calls this in
        the background after the list is already on screen.
        """
        for addon in (
            self._behavior_packs
            + self._resource_packs
            + self._development_behavior_packs
            + self._development_resource_packs
        ):
            if not addon.icon_path:
                continue
            try:
                server_fs.get_local_file_copy(addon.icon_path)
            except Exception:
                pass

    # ------------------------------------------------------------------
    # World pack files (world_behavior_packs.json / world_resource_packs.json)
    # ------------------------------------------------------------------

    def _read_world_packs(self, pack_file: str) -> Optional[list]:
        """Read a world pack file, using the cache when possible.

        Returns a copy of the list, an empty list when the file is missing, or
        None when the file exists but can't be read.
        """
        with self._cache_lock:
            cached = self._world_pack_cache.get(pack_file)
            if cached is not None:
                return self._copy_entries(cached)

        if not server_fs.exists(pack_file):
            packs: list = []
        else:
            try:
                packs = server_fs.read_json(pack_file)
            except (json.JSONDecodeError, OSError, TypeError, ValueError):
                return None
            except Exception:
                return None
            if not isinstance(packs, list):
                return None

        with self._cache_lock:
            self._world_pack_cache[pack_file] = self._copy_entries(packs)
        return self._copy_entries(packs)

    @staticmethod
    def _copy_entries(packs: list) -> list:
        """Copy a pack list so callers can edit entries without touching the cache."""
        return [dict(p) if isinstance(p, dict) else p for p in packs]

    def _write_world_packs(self, pack_file: str, packs: list) -> None:
        """Write a world pack file and keep the cache in step."""
        try:
            server_fs.write_json(pack_file, packs)
        except Exception:
            # The file may or may not have changed: read it again next time.
            with self._cache_lock:
                self._world_pack_cache.pop(pack_file, None)
            raise
        with self._cache_lock:
            self._world_pack_cache[pack_file] = self._copy_entries(packs)

    def get_world_pack_entries(self, world_name: str, filename: str) -> list:
        """Return a copy of a world's pack list (cached after the first read)."""
        pack_file = server_fs.join("worlds", world_name, filename)
        return self._read_world_packs(pack_file) or []

    def get_world_pack_positions(self, world_name: str, filename: str) -> Dict[str, int]:
        """Return pack_id -> load-order index for a world's pack file."""
        pack_file = server_fs.join("worlds", world_name, filename)
        packs = self._read_world_packs(pack_file) or []

        positions: Dict[str, int] = {}
        for idx, pack in enumerate(packs):
            if not isinstance(pack, dict):
                continue
            pack_id = pack.get("pack_id")
            if pack_id:
                positions[pack_id] = idx
        return positions

    def _world_exists(self, world_name: str) -> bool:
        """Check a world folder exists, using the scanned list when there is one."""
        if self._worlds is not None:
            return world_name in self._worlds
        world_dir = server_fs.join("worlds", world_name)
        return server_fs.exists(world_dir) and server_fs.is_dir(world_dir)

    def _scan_packs(self, pack_type: PackType, pack_dir: str) -> List[Addon]:
        """Scan a pack directory for installed addons."""
        packs = []

        if not server_fs.exists(pack_dir) or not server_fs.is_dir(pack_dir):
            return packs

        for item in server_fs.list_dir(pack_dir):
            if not item.is_dir:
                continue

            # One listing per pack instead of an exists() round trip per file.
            try:
                names = {entry.name for entry in server_fs.list_dir(item.path)}
            except Exception:
                continue

            manifest_path = server_fs.join(item.path, "manifest.json")
            if "manifest.json" not in names:
                continue

            try:
                manifest_data = load_json_text_with_comments(server_fs.read_text(manifest_path))
            except (json.JSONDecodeError, Exception):
                continue

            icon_path = None
            for icon_name in ["pack_icon.png", "pack_icon.jpg"]:
                if icon_name in names:
                    icon_path = server_fs.join(item.path, icon_name)
                    break

            addon = Addon.from_manifest_data(
                manifest=manifest_data,
                pack_type=pack_type,
                pack_path=item.path,
                icon_path=icon_path,
            )
            if addon:
                packs.append(addon)

        return sorted(packs, key=lambda x: x.name.lower())

    def _update_enabled_status(self) -> None:
        """Update the enabled status of all packs based on world configuration."""
        enabled_behavior_uuids = self._get_enabled_pack_uuids(
            "world_behavior_packs.json"
        )
        enabled_resource_uuids = self._get_enabled_pack_uuids(
            "world_resource_packs.json"
        )

        for pack in self._behavior_packs:
            pack.enabled = pack.uuid in enabled_behavior_uuids

        for pack in self._resource_packs:
            pack.enabled = pack.uuid in enabled_resource_uuids

        for pack in self._development_behavior_packs:
            pack.enabled = pack.uuid in enabled_behavior_uuids
        for pack in self._development_resource_packs:
            pack.enabled = pack.uuid in enabled_resource_uuids

    def _disable_conflicting_duplicates_in_world_json(self) -> None:
        """Disable duplicate UUID conflicts by removing them from world pack JSON files."""
        behavior_duplicates = self._get_duplicate_uuid_set(
            self._behavior_packs, self._development_behavior_packs
        )
        resource_duplicates = self._get_duplicate_uuid_set(
            self._resource_packs, self._development_resource_packs
        )

        if not behavior_duplicates and not resource_duplicates:
            return

        for world_name in self.get_worlds():
            world_path = server_fs.join("worlds", world_name)

            if behavior_duplicates:
                behavior_file = server_fs.join(
                    world_path, "world_behavior_packs.json"
                )
                self._remove_pack_ids_from_world_file(
                    behavior_file, behavior_duplicates
                )

            if resource_duplicates:
                resource_file = server_fs.join(
                    world_path, "world_resource_packs.json"
                )
                self._remove_pack_ids_from_world_file(
                    resource_file, resource_duplicates
                )

    @staticmethod
    def _get_duplicate_uuid_set(
        normal_packs: List[Addon], development_packs: List[Addon]
    ) -> Set[str]:
        """Get UUIDs present in both normal and development pack lists."""
        normal_uuids = {pack.uuid for pack in normal_packs if pack.uuid}
        development_uuids = {pack.uuid for pack in development_packs if pack.uuid}
        return normal_uuids.intersection(development_uuids)

    def _has_dev_normal_uuid_conflict(self, addon: Addon) -> bool:
        """Return True when addon UUID exists in both normal and development dirs."""
        if not addon.uuid:
            return False

        if addon.pack_type == PackType.BEHAVIOR:
            duplicate_uuids = self._get_duplicate_uuid_set(
                self._behavior_packs, self._development_behavior_packs
            )
        else:
            duplicate_uuids = self._get_duplicate_uuid_set(
                self._resource_packs, self._development_resource_packs
            )

        return addon.uuid in duplicate_uuids

    def _remove_pack_ids_from_world_file(self, pack_file: str, blocked_uuids: Set[str]) -> None:
        """Remove blocked UUID entries from a world pack JSON file."""
        if not blocked_uuids:
            return

        packs = self._read_world_packs(pack_file)
        if not packs:
            return

        filtered = []
        changed = False
        for pack in packs:
            if isinstance(pack, dict) and pack.get("pack_id") in blocked_uuids:
                changed = True
                continue
            filtered.append(pack)

        if not changed:
            return

        try:
            self._write_world_packs(pack_file, filtered)
        except Exception:
            pass

    def _get_enabled_pack_uuids(self, filename: str) -> Set[str]:
        """Get the set of enabled pack UUIDs from a world pack file."""
        uuids = set()

        for world_name in self.get_worlds():
            pack_file = server_fs.join("worlds", world_name, filename)
            for pack in self._read_world_packs(pack_file) or []:
                if isinstance(pack, dict) and pack.get("pack_id"):
                    uuids.add(pack["pack_id"])

        return uuids

    def get_worlds(self) -> List[str]:
        """Get list of available world names (from the last refresh when there was one)."""
        if self._worlds is not None:
            return list(self._worlds)
        return self._scan_worlds()

    def _scan_worlds(self) -> List[str]:
        """List world folders on the server."""
        worlds = []

        if not server_fs.exists("worlds") or not server_fs.is_dir("worlds"):
            return worlds

        for world_dir in server_fs.list_dir("worlds"):
            if world_dir.is_dir:
                worlds.append(world_dir.name)

        return sorted(worlds)

    def get_behavior_packs(self) -> List[Addon]:
        """Get all installed behavior packs."""
        return self._behavior_packs.copy()

    def get_resource_packs(self) -> List[Addon]:
        """Get all installed resource packs."""
        return self._resource_packs.copy()

    def get_development_behavior_packs(self) -> List[Addon]:
        """Get development behavior packs."""
        return self._development_behavior_packs.copy()

    def get_development_resource_packs(self) -> List[Addon]:
        """Get development resource packs."""
        return self._development_resource_packs.copy()

    def enable_addon(self, addon: Addon, world_name: str) -> bool:
        """Enable an addon for a specific world."""
        if self._has_dev_normal_uuid_conflict(addon):
            if addon.pack_type == PackType.BEHAVIOR:
                filename = "world_behavior_packs.json"
            else:
                filename = "world_resource_packs.json"
            removed = self._remove_pack_from_world(addon, world_name, filename)
            addon.enabled = False
            return removed

        if addon.pack_type == PackType.BEHAVIOR:
            filename = "world_behavior_packs.json"
        else:
            filename = "world_resource_packs.json"

        return self._add_pack_to_world(addon, world_name, filename)

    def disable_addon(self, addon: Addon, world_name: str) -> bool:
        """Disable an addon for a specific world."""
        if addon.pack_type == PackType.BEHAVIOR:
            filename = "world_behavior_packs.json"
        else:
            filename = "world_resource_packs.json"

        return self._remove_pack_from_world(addon, world_name, filename)

    def _add_pack_to_world(self, addon: Addon, world_name: str, filename: str) -> bool:
        """Add a pack entry to a world's pack file."""
        if not self._world_exists(world_name):
            return False

        pack_file = server_fs.join("worlds", world_name, filename)
        packs = self._read_world_packs(pack_file) or []

        for pack in packs:
            if isinstance(pack, dict) and pack.get("pack_id") == addon.uuid:
                return True

        packs.append(addon.to_pack_entry())

        try:
            self._write_world_packs(pack_file, packs)
            addon.enabled = True
            return True
        except Exception:
            return False

    def _remove_pack_from_world(
        self, addon: Addon, world_name: str, filename: str
    ) -> bool:
        """Remove a pack entry from a world's pack file."""
        if not self._world_exists(world_name):
            return False

        pack_file = server_fs.join("worlds", world_name, filename)
        packs = self._read_world_packs(pack_file)
        if packs is None:
            return False

        remaining = [
            p for p in packs if not (isinstance(p, dict) and p.get("pack_id") == addon.uuid)
        ]
        if len(remaining) == len(packs):
            addon.enabled = False
            return True

        try:
            self._write_world_packs(pack_file, remaining)
            addon.enabled = False
            return True
        except Exception:
            return False

    def is_addon_enabled_in_world(self, addon: Addon, world_name: str) -> bool:
        """Check if an addon is enabled in a specific world."""
        if addon.pack_type == PackType.BEHAVIOR:
            filename = "world_behavior_packs.json"
        else:
            filename = "world_resource_packs.json"

        return addon.uuid in self.get_world_pack_positions(world_name, filename)

    def get_addon_position(self, addon: Addon, world_name: str) -> Optional[int]:
        """Get the load order position of an addon in a world.

        Returns 0-indexed position (0 = highest priority), or None if not enabled.
        """
        if addon.pack_type == PackType.BEHAVIOR:
            filename = "world_behavior_packs.json"
        else:
            filename = "world_resource_packs.json"

        return self.get_world_pack_positions(world_name, filename).get(addon.uuid)

    def get_enabled_pack_count(self, world_name: str, pack_type: PackType) -> int:
        """Get the total count of enabled packs for a world."""
        filename = (
            "world_behavior_packs.json"
            if pack_type == PackType.BEHAVIOR
            else "world_resource_packs.json"
        )

        pack_file = server_fs.join("worlds", world_name, filename)
        return len(self._read_world_packs(pack_file) or [])

    def move_addon_priority(self, addon: Addon, world_name: str, direction: int) -> bool:
        """Move an addon's priority position.

        Args:
            addon: The addon to move
            world_name: The world to modify
            direction: -1 to move up (higher priority), +1 to move down (lower priority)

        Returns:
            True if move was successful, False otherwise
        """
        filename = (
            "world_behavior_packs.json"
            if addon.pack_type == PackType.BEHAVIOR
            else "world_resource_packs.json"
        )

        pack_file = server_fs.join("worlds", world_name, filename)
        packs = self._read_world_packs(pack_file)
        if not packs:
            return False

        current_index = None
        for i, pack in enumerate(packs):
            if isinstance(pack, dict) and pack.get("pack_id") == addon.uuid:
                current_index = i
                break

        if current_index is None:
            return False

        new_index = current_index + direction
        if new_index < 0 or new_index >= len(packs):
            return False

        packs[current_index], packs[new_index] = packs[new_index], packs[current_index]

        try:
            self._write_world_packs(pack_file, packs)
            return True
        except Exception:
            return False

    @staticmethod
    def _world_pack_filename(addon: Addon) -> str:
        """Return the world pack JSON filename for an addon's pack type."""
        return (
            "world_behavior_packs.json"
            if addon.pack_type == PackType.BEHAVIOR
            else "world_resource_packs.json"
        )

    def get_addon_subpack(self, addon: Addon, world_name: str) -> Optional[str]:
        """Get the subpack folder selected for an addon in a world.

        Returns None when the addon is not enabled in the world or has no
        subpack selected (Minecraft then loads the pack without a subpack).
        """
        packs = self.get_world_pack_entries(
            world_name, self._world_pack_filename(addon)
        )
        for pack in packs:
            if isinstance(pack, dict) and pack.get("pack_id") == addon.uuid:
                subpack = pack.get("subpack")
                return str(subpack) if subpack else None
        return None

    def set_addon_subpack(
        self, addon: Addon, world_name: str, subpack: Optional[str]
    ) -> bool:
        """Select a subpack for an addon that is enabled in a world.

        Args:
            addon: The enabled addon.
            world_name: The world to modify.
            subpack: Subpack folder name from the manifest, or None to clear
                the selection.

        Returns:
            True if the world file now has the requested selection.
        """
        if subpack:
            valid_folders = {folder for folder, _ in addon.get_subpack_options()}
            if subpack not in valid_folders:
                return False

        pack_file = server_fs.join(
            "worlds", world_name, self._world_pack_filename(addon)
        )
        packs = self._read_world_packs(pack_file)
        if not packs:
            return False

        found = False
        changed = False
        for pack in packs:
            if not isinstance(pack, dict) or pack.get("pack_id") != addon.uuid:
                continue
            found = True
            if subpack:
                if pack.get("subpack") != subpack:
                    pack["subpack"] = subpack
                    changed = True
            elif "subpack" in pack:
                del pack["subpack"]
                changed = True

        if not found:
            return False
        if not changed:
            return True

        try:
            self._write_world_packs(pack_file, packs)
            return True
        except Exception:
            return False

    def delete_addon(self, addon: Addon) -> bool:
        """Delete an addon from the server."""
        success = server_fs.delete_tree(addon.path)
        if not success:
            return False

        if addon.pack_type == PackType.BEHAVIOR:
            if addon.is_development:
                self._development_behavior_packs = [
                    p for p in self._development_behavior_packs if p.path != addon.path
                ]
            else:
                self._behavior_packs = [
                    p for p in self._behavior_packs if p.path != addon.path
                ]
        else:
            if addon.is_development:
                self._development_resource_packs = [
                    p for p in self._development_resource_packs if p.path != addon.path
                ]
            else:
                self._resource_packs = [
                    p for p in self._resource_packs if p.path != addon.path
                ]

        return True
