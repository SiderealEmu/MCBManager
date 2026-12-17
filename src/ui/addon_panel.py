"""Addon panel UI component."""

import threading
from collections import deque
import queue
from pathlib import Path
from tkinter import messagebox
from typing import Callable, Dict, List, Optional, Tuple

import customtkinter as ctk
from PIL import Image

from ..addon import Addon, AddonManager, PackType
from ..server import ServerMonitor, server_fs
from .import_dialog import ImportDialog

# Global image cache to avoid reloading/resizing images
_image_cache: Dict[str, ctk.CTkImage] = {}


def get_cached_icon(icon_path: Path, size: tuple = (40, 40)) -> Optional[ctk.CTkImage]:
    """Get a cached icon image, loading it if necessary."""
    cache_key = f"{icon_path}_{size[0]}x{size[1]}"
    if cache_key not in _image_cache:
        try:
            img = Image.open(icon_path)
            img = img.resize(size, Image.Resampling.LANCZOS)
            _image_cache[cache_key] = ctk.CTkImage(img, size=size)
        except Exception:
            return None
    return _image_cache.get(cache_key)


class AddonPanel(ctk.CTkFrame):
    """Panel for managing addons."""

    def __init__(
        self,
        parent,
        addon_manager: AddonManager,
        server_monitor: ServerMonitor,
        on_refresh: Optional[Callable] = None,
    ):
        super().__init__(parent)

        self.addon_manager = addon_manager
        self.server_monitor = server_monitor
        self.on_refresh = on_refresh
        self.selected_world: Optional[str] = None
        self.search_query: str = ""
        self.show_default_packs: bool = False
        self._behavior_packs: List[Addon] = []
        self._resource_packs: List[Addon] = []
        self._development_behavior_packs: List[Addon] = []
        self._development_resource_packs: List[Addon] = []
        self._search_debounce_id: Optional[str] = None
        self._dev_behavior_tab_name = "Development Behavior Packs"
        self._dev_resource_tab_name = "Development Resource Packs"

        # Collapse state for sections (per tab)
        self._behavior_missing_deps_collapsed: bool = False
        self._behavior_enabled_collapsed: bool = False
        self._behavior_disabled_collapsed: bool = False
        self._resource_missing_deps_collapsed: bool = False
        self._resource_enabled_collapsed: bool = False
        self._resource_disabled_collapsed: bool = False

        # Cache for installed UUIDs (refreshed when pack lists change)
        self._installed_uuids: set = set()
        self._addon_cards_by_uuid: Dict[str, List["AddonCard"]] = {}
        self._delete_queue = deque()
        self._delete_state_by_uuid: Dict[str, str] = {}
        self._delete_queue_lock = threading.Lock()
        self._delete_worker_thread: Optional[threading.Thread] = None
        self.development_behavior_tab: Optional[ctk.CTkFrame] = None
        self.development_behavior_scroll: Optional[ctk.CTkScrollableFrame] = None
        self.development_resource_tab: Optional[ctk.CTkFrame] = None
        self.development_resource_scroll: Optional[ctk.CTkScrollableFrame] = None
        self._dev_normal_conflict_keys: set = set()
        # World file edits (enable, disable, load order) run here, one at a
        # time and in click order, so SFTP round trips never block the UI.
        self._world_op_queue: "queue.Queue" = queue.Queue()
        threading.Thread(
            target=self._world_op_worker, name="mcb-world-op", daemon=True
        ).start()
        # pack_id -> selected subpack folder for the selected world
        self._behavior_subpacks: Dict[str, str] = {}
        self._resource_subpacks: Dict[str, str] = {}

        self._create_widgets()

    def _run_world_op(
        self,
        work: Callable[[AddonManager], object],
        on_done: Callable[[object, Optional[BaseException]], None],
    ) -> None:
        """Run a world-file change in the background, then call on_done on the UI thread."""
        self._world_op_queue.put((self.addon_manager, work, on_done))

    def _world_op_worker(self) -> None:
        """Background loop that runs queued world-file changes in order."""
        while True:
            manager, work, on_done = self._world_op_queue.get()
            try:
                result, error = work(manager), None
            except Exception as exc:  # reported to on_done
                result, error = None, exc
            self._run_on_ui_thread(
                lambda cb=on_done, r=result, e=error: cb(r, e)
            )

    def _get_delete_state(self, addon_uuid: str) -> Optional[str]:
        """Get queue/deletion state for an addon UUID."""
        with self._delete_queue_lock:
            return self._delete_state_by_uuid.get(addon_uuid)

    def _set_delete_state(self, addon_uuid: str, state: Optional[str]) -> None:
        """Set or clear queue/deletion state for an addon UUID."""
        with self._delete_queue_lock:
            if state is None:
                self._delete_state_by_uuid.pop(addon_uuid, None)
            else:
                self._delete_state_by_uuid[addon_uuid] = state

    def _run_on_ui_thread(self, callback: Callable) -> None:
        """Schedule a callback on the Tk main thread."""
        try:
            self.after(0, callback)
        except Exception:
            pass

    def _queue_addon_deletion(
        self, addon: Addon, show_already_queued_warning: bool = True
    ) -> bool:
        """Queue an addon for background deletion."""
        existing_state = self._get_delete_state(addon.uuid)
        if existing_state:
            if show_already_queued_warning:
                messagebox.showinfo(
                    "Already Queued",
                    f"'{addon.name}' is already {existing_state}.",
                )
            return False

        should_start_worker = False
        with self._delete_queue_lock:
            self._delete_state_by_uuid[addon.uuid] = "queued"
            self._delete_queue.append(addon)
            should_start_worker = (
                self._delete_worker_thread is None
                or not self._delete_worker_thread.is_alive()
            )
            if should_start_worker:
                self._delete_worker_thread = threading.Thread(
                    target=self._process_delete_queue_worker, daemon=True
                )

        self._update_filtered_lists()
        if should_start_worker and self._delete_worker_thread is not None:
            self._delete_worker_thread.start()
        return True

    def _process_delete_queue_worker(self) -> None:
        """Process queued addon deletions in background."""
        while True:
            with self._delete_queue_lock:
                if not self._delete_queue:
                    return
                addon = self._delete_queue.popleft()
                self._delete_state_by_uuid[addon.uuid] = "deleting"
            self._run_on_ui_thread(
                lambda addon_uuid=addon.uuid: self._set_delete_state_visual(
                    addon_uuid, "deleting"
                )
            )

            success = False
            error_message = "Failed to delete addon."
            try:
                # Disable from all worlds first
                for world in self.addon_manager.get_worlds():
                    self.addon_manager.disable_addon(addon, world)

                success = self.addon_manager.delete_addon(addon)
            except Exception as exc:
                success = False
                error_message = str(exc) or error_message

            self._run_on_ui_thread(
                lambda a=addon, ok=success, err=error_message: self._on_delete_complete(
                    a, ok, err
                )
            )

    def _on_delete_complete(
        self, addon: Addon, success: bool, error_message: str
    ) -> None:
        """Handle completion of a background addon delete operation."""
        self._set_delete_state(addon.uuid, None)

        if success:
            # Avoid a full app-level refresh here to keep deletion completion responsive.
            self.refresh()
        else:
            self._update_filtered_lists()
            messagebox.showerror(
                "Delete Failed", f"Failed to delete '{addon.name}'.\n\n{error_message}"
            )

    def _register_addon_card(self, card: "AddonCard") -> None:
        """Register a rendered addon card for targeted status updates."""
        addon_uuid = card.addon.uuid
        if addon_uuid not in self._addon_cards_by_uuid:
            self._addon_cards_by_uuid[addon_uuid] = [card]
        else:
            self._addon_cards_by_uuid[addon_uuid].append(card)

    def show_downloaded_icons(self) -> None:
        """Show pack icons that finished downloading after the list was drawn."""
        for cards in self._addon_cards_by_uuid.values():
            for card in cards:
                try:
                    card.load_icon_if_ready()
                except Exception:
                    pass

    def _set_delete_state_visual(self, addon_uuid: str, state: Optional[str]) -> None:
        """Update deletion state on visible cards without rebuilding the full list."""
        for card in self._addon_cards_by_uuid.get(addon_uuid, []):
            card.set_deletion_state(state)

    def _is_server_running(self) -> bool:
        """Return whether the server was running at the last status poll.

        The server panel polls every few seconds in the background. Checking
        again here meant a status query (SFTP) or a process listing (local) on
        the UI thread for every click, which froze the window.
        """
        return self.server_monitor.is_running

    def _show_server_running_warning(self) -> None:
        """Show a warning that the server must be stopped."""
        messagebox.showwarning(
            "Server Running",
            "Cannot modify addons while the server is running.\n\n"
            "Please stop the server first, then try again.",
        )

    def _create_widgets(self) -> None:
        """Create panel widgets."""
        # Configure grid
        self.grid_columnconfigure(0, weight=1)
        self.grid_rowconfigure(3, weight=1)

        # Header with title and buttons
        header_frame = ctk.CTkFrame(self, fg_color="transparent")
        header_frame.grid(row=0, column=0, sticky="ew", padx=10, pady=(2, 5))
        header_frame.grid_columnconfigure(1, weight=1)

        title_label = ctk.CTkLabel(
            header_frame,
            text="Installed Addons",
            font=ctk.CTkFont(size=18, weight="bold"),
        )
        title_label.grid(row=0, column=0, sticky="w")

        # Import button
        self.import_btn = ctk.CTkButton(
            header_frame,
            text="Import Addon",
            width=120,
            command=self._show_import_dialog,
        )
        self.import_btn.grid(row=0, column=2, padx=(5, 0))

        # Refresh button
        self.refresh_btn = ctk.CTkButton(
            header_frame,
            text="Refresh",
            width=80,
            fg_color="gray",
            command=self._refresh,
        )
        self.refresh_btn.grid(row=0, column=3, padx=(5, 0))

        # World selector
        world_frame = ctk.CTkFrame(self, fg_color="transparent")
        world_frame.grid(row=1, column=0, sticky="ew", padx=10, pady=5)

        world_label = ctk.CTkLabel(
            world_frame, text="World:", font=ctk.CTkFont(weight="bold")
        )
        world_label.pack(side="left", padx=(0, 10))

        self.world_selector = ctk.CTkComboBox(
            world_frame,
            values=["No worlds found"],
            width=250,
            command=self._on_world_change,
        )
        self.world_selector.pack(side="left")

        # Search bar
        search_frame = ctk.CTkFrame(self, fg_color="transparent")
        search_frame.grid(row=2, column=0, sticky="ew", padx=10, pady=5)

        search_label = ctk.CTkLabel(
            search_frame, text="Search:", font=ctk.CTkFont(weight="bold")
        )
        search_label.pack(side="left", padx=(0, 10))

        self.search_entry = ctk.CTkEntry(
            search_frame,
            placeholder_text="Filter addons by name...",
            width=300,
        )
        self.search_entry.pack(side="left", fill="x", expand=True)
        self.search_entry.bind("<KeyRelease>", self._on_search_change)

        clear_btn = ctk.CTkButton(
            search_frame,
            text="Clear",
            width=60,
            fg_color="gray",
            command=self._clear_search,
        )
        clear_btn.pack(side="left", padx=(10, 0))

        # Show default packs checkbox
        self.show_default_var = ctk.BooleanVar(value=False)
        self.show_default_checkbox = ctk.CTkCheckBox(
            search_frame,
            text="Show default packs",
            variable=self.show_default_var,
            command=self._on_show_default_toggle,
            width=20,
        )
        self.show_default_checkbox.pack(side="right", padx=(10, 0))

        # Tabview for Behavior/Resource packs
        self.tabview = ctk.CTkTabview(self)
        self.tabview.grid(row=3, column=0, sticky="nsew", padx=10, pady=(5, 10))

        self.behavior_tab = self.tabview.add("Behavior Packs")
        self.resource_tab = self.tabview.add("Resource Packs")

        # Configure tabs
        self.behavior_tab.grid_columnconfigure(0, weight=1)
        self.behavior_tab.grid_rowconfigure(0, weight=1)
        self.resource_tab.grid_columnconfigure(0, weight=1)
        self.resource_tab.grid_rowconfigure(0, weight=1)

        # Scrollable frames for pack lists
        self.behavior_scroll = ctk.CTkScrollableFrame(self.behavior_tab)
        self.behavior_scroll.grid(row=0, column=0, sticky="nsew")
        self.behavior_scroll.grid_columnconfigure(0, weight=1)

        self.resource_scroll = ctk.CTkScrollableFrame(self.resource_tab)
        self.resource_scroll.grid(row=0, column=0, sticky="nsew")
        self.resource_scroll.grid_columnconfigure(0, weight=1)

        # Button frames for each tab (to hold Enable All and Delete All buttons)
        behavior_btn_frame = ctk.CTkFrame(self.behavior_tab, fg_color="transparent")
        self.behavior_tab.grid_rowconfigure(1, weight=0)
        behavior_btn_frame.grid(row=1, column=0, pady=(5, 5), padx=10, sticky="e")

        self.behavior_enable_all_btn = ctk.CTkButton(
            behavior_btn_frame,
            text="Enable All Custom Packs",
            fg_color="#4CAF50",
            hover_color="#388E3C",
            command=self._enable_all_behavior_packs,
        )
        self.behavior_enable_all_btn.pack(side="left", padx=(0, 10))

        self.behavior_delete_all_btn = ctk.CTkButton(
            behavior_btn_frame,
            text="Delete All Custom Packs",
            fg_color="#D32F2F",
            hover_color="#B71C1C",
            command=self._delete_all_behavior_packs,
        )
        self.behavior_delete_all_btn.pack(side="left")

        resource_btn_frame = ctk.CTkFrame(self.resource_tab, fg_color="transparent")
        self.resource_tab.grid_rowconfigure(1, weight=0)
        resource_btn_frame.grid(row=1, column=0, pady=(5, 5), padx=10, sticky="e")

        self.resource_enable_all_btn = ctk.CTkButton(
            resource_btn_frame,
            text="Enable All Custom Packs",
            fg_color="#4CAF50",
            hover_color="#388E3C",
            command=self._enable_all_resource_packs,
        )
        self.resource_enable_all_btn.pack(side="left", padx=(0, 10))

        self.resource_delete_all_btn = ctk.CTkButton(
            resource_btn_frame,
            text="Delete All Custom Packs",
            fg_color="#D32F2F",
            hover_color="#B71C1C",
            command=self._delete_all_resource_packs,
        )
        self.resource_delete_all_btn.pack(side="left")

        # Empty state messages
        self.behavior_empty_msg = "No behavior packs installed"
        self.resource_empty_msg = "No resource packs installed"
        self.development_behavior_empty_msg = "No development behavior packs installed"
        self.development_resource_empty_msg = "No development resource packs installed"

    def refresh(self) -> None:
        """Refresh the addon lists."""
        # Update world selector
        worlds = self.addon_manager.get_worlds()
        if worlds:
            self.world_selector.configure(values=worlds)
            if not self.selected_world or self.selected_world not in worlds:
                self.selected_world = worlds[0]
                self.world_selector.set(self.selected_world)
        else:
            self.world_selector.configure(values=["No worlds found"])
            self.world_selector.set("No worlds found")
            self.selected_world = None

        # Store all packs
        self._behavior_packs = self.addon_manager.get_behavior_packs()
        self._resource_packs = self.addon_manager.get_resource_packs()
        self._development_behavior_packs = (
            self.addon_manager.get_development_behavior_packs()
        )
        self._development_resource_packs = (
            self.addon_manager.get_development_resource_packs()
        )
        self._sync_development_tabs()

        # Update pack lists with filtering
        self._update_filtered_lists()

    def _create_development_tab(self, tab_name: str) -> Tuple[ctk.CTkFrame, ctk.CTkScrollableFrame]:
        """Create a development tab frame with a scrollable addon list."""
        tab = self.tabview.add(tab_name)
        tab.grid_columnconfigure(0, weight=1)
        tab.grid_rowconfigure(0, weight=1)

        scroll = ctk.CTkScrollableFrame(tab)
        scroll.grid(row=0, column=0, sticky="nsew")
        scroll.grid_columnconfigure(0, weight=1)
        return tab, scroll

    def _sync_development_tabs(self) -> None:
        """Show development tabs only when their directories contain addons."""
        selected_tab = None
        try:
            selected_tab = self.tabview.get()
        except Exception:
            selected_tab = None

        if self._development_behavior_packs:
            if self.development_behavior_tab is None:
                (
                    self.development_behavior_tab,
                    self.development_behavior_scroll,
                ) = self._create_development_tab(self._dev_behavior_tab_name)
        elif self.development_behavior_tab is not None:
            if selected_tab == self._dev_behavior_tab_name:
                try:
                    self.tabview.set("Behavior Packs")
                except Exception:
                    pass
            self.tabview.delete(self._dev_behavior_tab_name)
            self.development_behavior_tab = None
            self.development_behavior_scroll = None

        if self._development_resource_packs:
            if self.development_resource_tab is None:
                (
                    self.development_resource_tab,
                    self.development_resource_scroll,
                ) = self._create_development_tab(self._dev_resource_tab_name)
        elif self.development_resource_tab is not None:
            if selected_tab == self._dev_resource_tab_name:
                try:
                    self.tabview.set("Resource Packs")
                except Exception:
                    pass
            self.tabview.delete(self._dev_resource_tab_name)
            self.development_resource_tab = None
            self.development_resource_scroll = None

    def _filter_packs(self, packs: List[Addon]) -> List[Addon]:
        """Filter packs based on search query and default pack visibility."""
        filtered = packs

        # Filter out default packs unless show_default_packs is enabled
        if not self.show_default_packs:
            filtered = [pack for pack in filtered if not pack.is_default]

        # Apply search filter
        if self.search_query:
            query = self.search_query.lower()
            filtered = [
                pack
                for pack in filtered
                if query in pack.name.lower()
                or (pack.description and query in pack.description.lower())
            ]

        return filtered

    def _update_filtered_lists(self) -> None:
        """Update pack lists with current search filter."""
        self._dev_normal_conflict_keys = self._compute_dev_normal_conflict_keys()

        # Update installed UUIDs cache
        all_addons = (
            self._behavior_packs
            + self._resource_packs
            + self._development_behavior_packs
            + self._development_resource_packs
        )
        self._installed_uuids = {addon.uuid for addon in all_addons}
        self._addon_cards_by_uuid = {}
        behavior_positions, resource_positions = (
            self._get_selected_world_pack_positions()
        )

        filtered_behavior = self._filter_packs(self._behavior_packs)
        filtered_resource = self._filter_packs(self._resource_packs)
        filtered_development_behavior = self._filter_packs(
            self._development_behavior_packs
        )
        filtered_development_resource = self._filter_packs(
            self._development_resource_packs
        )

        self._update_pack_list(
            self.behavior_scroll,
            self.behavior_empty_msg,
            filtered_behavior,
            PackType.BEHAVIOR,
            world_pack_positions=behavior_positions,
        )
        self._update_pack_list(
            self.resource_scroll,
            self.resource_empty_msg,
            filtered_resource,
            PackType.RESOURCE,
            world_pack_positions=resource_positions,
        )
        if self.development_behavior_scroll is not None:
            self._update_pack_list(
                self.development_behavior_scroll,
                self.development_behavior_empty_msg,
                filtered_development_behavior,
                PackType.BEHAVIOR,
                world_pack_positions=behavior_positions,
            )
        if self.development_resource_scroll is not None:
            self._update_pack_list(
                self.development_resource_scroll,
                self.development_resource_empty_msg,
                filtered_development_resource,
                PackType.RESOURCE,
                world_pack_positions=resource_positions,
            )

    @staticmethod
    def _addon_conflict_key(addon: Addon) -> str:
        """Return conflict key used for dev-vs-normal duplicate detection."""
        return f"{addon.pack_type.value}:{addon.uuid}"

    def _compute_dev_normal_conflict_keys(self) -> set:
        """Detect addons installed in both normal and development directories."""
        normal = {
            self._addon_conflict_key(addon)
            for addon in (self._behavior_packs + self._resource_packs)
            if addon.uuid
        }
        development = {
            self._addon_conflict_key(addon)
            for addon in (
                self._development_behavior_packs + self._development_resource_packs
            )
            if addon.uuid
        }
        return normal.intersection(development)

    def _find_duplicate_counterpart(self, addon: Addon) -> Optional[Addon]:
        """Find the opposite-location duplicate for an addon, if present."""
        if not addon.uuid:
            return None

        if addon.pack_type == PackType.BEHAVIOR:
            opposite_list = (
                self._behavior_packs
                if addon.is_development
                else self._development_behavior_packs
            )
        else:
            opposite_list = (
                self._resource_packs
                if addon.is_development
                else self._development_resource_packs
            )

        for candidate in opposite_list:
            if candidate.uuid == addon.uuid:
                return candidate
        return None

    def _get_selected_world_pack_positions(
        self,
    ) -> Tuple[Dict[str, int], Dict[str, int]]:
        """Get enabled pack position maps for the selected world."""
        self._behavior_subpacks = {}
        self._resource_subpacks = {}
        if not self.selected_world:
            return {}, {}

        behavior_positions = self._read_world_pack_positions(
            self.selected_world,
            "world_behavior_packs.json",
            subpacks_out=self._behavior_subpacks,
        )
        resource_positions = self._read_world_pack_positions(
            self.selected_world,
            "world_resource_packs.json",
            subpacks_out=self._resource_subpacks,
        )
        return behavior_positions, resource_positions

    def _read_world_pack_positions(
        self,
        world_name: str,
        filename: str,
        subpacks_out: Optional[Dict[str, str]] = None,
    ) -> Dict[str, int]:
        """Return pack_id -> load-order index for a world's pack file.

        Reads the addon manager's cache, so it doesn't wait on SFTP. When
        subpacks_out is given, it is filled with pack_id -> selected subpack
        folder for entries that select one.
        """
        try:
            packs = self.addon_manager.get_world_pack_entries(world_name, filename)
        except Exception:
            return {}

        positions: Dict[str, int] = {}
        for idx, pack in enumerate(packs):
            if not isinstance(pack, dict):
                continue
            pack_id = pack.get("pack_id")
            if pack_id:
                positions[pack_id] = idx
                subpack = pack.get("subpack")
                if subpacks_out is not None and subpack:
                    subpacks_out[pack_id] = str(subpack)
        return positions

    def _on_search_change(self, event=None) -> None:
        """Handle search entry change with debouncing."""
        # Cancel any pending search
        if self._search_debounce_id is not None:
            self.after_cancel(self._search_debounce_id)

        # Schedule the actual search after a short delay
        self._search_debounce_id = self.after(150, self._execute_search)

    def _execute_search(self) -> None:
        """Execute the search after debounce delay."""
        self._search_debounce_id = None
        self.search_query = self.search_entry.get().strip()
        self._update_filtered_lists()

    def _clear_search(self) -> None:
        """Clear the search entry."""
        self.search_entry.delete(0, "end")
        self.search_query = ""
        self._update_filtered_lists()

    def _on_show_default_toggle(self) -> None:
        """Handle show default packs checkbox toggle."""
        self.show_default_packs = self.show_default_var.get()
        self._update_filtered_lists()

    def _update_pack_list(
        self,
        scroll_frame: ctk.CTkScrollableFrame,
        empty_message: str,
        packs: List[Addon],
        pack_type: PackType,
        world_pack_positions: Optional[Dict[str, int]] = None,
        server_wide: bool = False,
    ) -> None:
        """Update a pack list frame."""
        # Temporarily disable scrolling updates for smoother rebuilding
        scroll_frame.configure(width=scroll_frame.winfo_width())

        # Clear existing widgets
        for widget in scroll_frame.winfo_children():
            widget.destroy()

        if not packs:
            # Show appropriate message based on whether filtering is active
            if self.search_query:
                message = "No addons match your search"
            elif not self.show_default_packs and (
                self._behavior_packs
                or self._resource_packs
                or self._development_behavior_packs
                or self._development_resource_packs
            ):
                message = "No custom addons installed (default packs hidden)"
            else:
                message = empty_message

            empty_label = ctk.CTkLabel(scroll_frame, text=message, text_color="gray")
            empty_label.pack(pady=50)
            return

        # Separate packs into categories: missing deps, enabled, disabled.
        world_pack_positions = world_pack_positions or {}

        missing_deps_packs = []
        enabled_packs = []
        disabled_packs = []

        for pack in packs:
            position = None if server_wide else world_pack_positions.get(pack.uuid)
            is_enabled = True if server_wide else position is not None

            if pack.has_missing_dependencies(self._installed_uuids):
                missing_deps_packs.append((pack, is_enabled))
            elif is_enabled:
                enabled_packs.append((pack, position))
            else:
                disabled_packs.append(pack)

        if server_wide:
            enabled_packs.sort(key=lambda x: x[0].name.lower())
        else:
            # Sort enabled packs by position (load order)
            enabled_packs.sort(key=lambda x: x[1])
        total_beta_api = sum(
            1 for pack in packs if pack.has_minecraft_beta_dependencies()
        )
        total_missing_deps = len(missing_deps_packs)
        total_enabled = len(packs) if server_wide else len(enabled_packs)
        global_enabled_count = (
            len(world_pack_positions) if not server_wide else total_enabled
        )
        total_disabled = 0 if server_wide else len(disabled_packs)

        # Get collapse states for this pack type
        if pack_type == PackType.BEHAVIOR:
            missing_deps_collapsed = self._behavior_missing_deps_collapsed
            enabled_collapsed = self._behavior_enabled_collapsed
            disabled_collapsed = self._behavior_disabled_collapsed
        else:
            missing_deps_collapsed = self._resource_missing_deps_collapsed
            enabled_collapsed = self._resource_enabled_collapsed
            disabled_collapsed = self._resource_disabled_collapsed

        row = 0

        # Summary header showing total counts
        summary_frame = ctk.CTkFrame(scroll_frame, fg_color="transparent")
        summary_frame.grid(row=row, column=0, sticky="ew", pady=(5, 10), padx=5)

        summary_parts = [
            f"Total: {len(packs)}",
            f"Enabled: {total_enabled}",
            f"Disabled: {total_disabled}",
        ]
        if server_wide:
            summary_parts.append("Scope: Server-wide")
        if total_beta_api > 0:
            summary_parts.append(f"Minecraft Beta API: {total_beta_api}")
        if total_missing_deps > 0:
            summary_parts.append(f"Missing Deps: {total_missing_deps}")

        summary_label = ctk.CTkLabel(
            summary_frame,
            text="  |  ".join(summary_parts),
            font=ctk.CTkFont(size=11),
            text_color="gray",
        )
        summary_label.pack(side="left")
        row += 1

        # Section for packs with missing dependencies (at top, highlighted)
        if missing_deps_packs:
            missing_header = self._create_collapsible_header(
                scroll_frame,
                f"Missing Dependencies ({total_missing_deps})",
                missing_deps_collapsed,
                lambda: self._toggle_section(pack_type, "missing_deps"),
                header_color="#D32F2F",
            )
            missing_header.grid(row=row, column=0, sticky="ew", pady=(5, 5), padx=5)
            row += 1

            if not missing_deps_collapsed:
                for pack, is_enabled in sorted(
                    missing_deps_packs, key=lambda x: x[0].name.lower()
                ):
                    card = AddonCard(
                        scroll_frame,
                        pack,
                        self.selected_world,
                        self.addon_manager,
                        on_toggle=self._on_addon_toggle,
                        on_delete=self._on_addon_delete,
                        on_delete_duplicate=self._on_delete_duplicate,
                        installed_uuids=self._installed_uuids,
                        deletion_state=self._get_delete_state(pack.uuid),
                        is_enabled=is_enabled,
                        is_server_wide=server_wide,
                        has_location_conflict=(
                            self._addon_conflict_key(pack)
                            in self._dev_normal_conflict_keys
                        ),
                    )
                    self._register_addon_card(card)
                    card.grid(row=row, column=0, sticky="ew", pady=5, padx=5)
                    row += 1

        # Create section header for enabled packs if any exist
        if enabled_packs:
            enabled_title = (
                f"Enabled ({total_enabled}) - Server Wide"
                if server_wide
                else f"Enabled ({total_enabled}) - Load Order"
            )
            enabled_header = self._create_collapsible_header(
                scroll_frame,
                enabled_title,
                enabled_collapsed,
                lambda: self._toggle_section(pack_type, "enabled"),
            )
            enabled_header.grid(
                row=row,
                column=0,
                sticky="ew",
                pady=(15 if missing_deps_packs else 5, 5),
                padx=5,
            )
            row += 1

            if not enabled_collapsed:
                for pack, position in enabled_packs:
                    card = AddonCard(
                        scroll_frame,
                        pack,
                        self.selected_world,
                        self.addon_manager,
                        on_toggle=self._on_addon_toggle,
                        on_delete=self._on_addon_delete,
                        on_delete_duplicate=self._on_delete_duplicate,
                        on_move_up=None if server_wide else self._on_move_up,
                        on_move_down=None if server_wide else self._on_move_down,
                        position=None if server_wide else position,
                        total_enabled=global_enabled_count,
                        subpack=(
                            None
                            if server_wide
                            else self._get_world_subpacks(pack_type).get(pack.uuid)
                        ),
                        on_subpack_change=(
                            None if server_wide else self._on_subpack_change
                        ),
                        installed_uuids=self._installed_uuids,
                        deletion_state=self._get_delete_state(pack.uuid),
                        is_enabled=True,
                        is_server_wide=server_wide,
                        has_location_conflict=(
                            self._addon_conflict_key(pack)
                            in self._dev_normal_conflict_keys
                        ),
                    )
                    self._register_addon_card(card)
                    card.grid(row=row, column=0, sticky="ew", pady=5, padx=5)
                    row += 1

        # Section for disabled packs
        if disabled_packs and not server_wide:
            disabled_header = self._create_collapsible_header(
                scroll_frame,
                f"Disabled ({total_disabled})",
                disabled_collapsed,
                lambda: self._toggle_section(pack_type, "disabled"),
            )
            disabled_header.grid(row=row, column=0, sticky="ew", pady=(15, 5), padx=5)
            row += 1

            if not disabled_collapsed:
                for pack in sorted(disabled_packs, key=lambda x: x.name.lower()):
                    card = AddonCard(
                        scroll_frame,
                        pack,
                        self.selected_world,
                        self.addon_manager,
                        on_toggle=self._on_addon_toggle,
                        on_delete=self._on_addon_delete,
                        on_delete_duplicate=self._on_delete_duplicate,
                        installed_uuids=self._installed_uuids,
                        deletion_state=self._get_delete_state(pack.uuid),
                        is_enabled=False,
                        is_server_wide=False,
                        has_location_conflict=(
                            self._addon_conflict_key(pack)
                            in self._dev_normal_conflict_keys
                        ),
                    )
                    self._register_addon_card(card)
                    card.grid(row=row, column=0, sticky="ew", pady=5, padx=5)
                    row += 1

        # Force layout update after all widgets are created
        scroll_frame.update_idletasks()

    def _create_collapsible_header(
        self,
        parent,
        text: str,
        is_collapsed: bool,
        on_click: Callable,
        header_color: Optional[str] = None,
    ) -> ctk.CTkFrame:
        """Create a clickable collapsible section header."""
        header_frame = ctk.CTkFrame(parent, fg_color="transparent", cursor="hand2")

        # Collapse/expand indicator
        indicator = "\u25b6" if is_collapsed else "\u25bc"  # Right or down triangle
        indicator_label = ctk.CTkLabel(
            header_frame,
            text=indicator,
            font=ctk.CTkFont(size=10),
            width=15,
            text_color=header_color,
        )
        indicator_label.pack(side="left", padx=(0, 5))

        # Section title
        title_label = ctk.CTkLabel(
            header_frame,
            text=text,
            font=ctk.CTkFont(size=12, weight="bold"),
            anchor="w",
            text_color=header_color,
        )
        title_label.pack(side="left")

        # Make the entire header clickable
        def handle_click(event):
            on_click()

        header_frame.bind("<Button-1>", handle_click)
        indicator_label.bind("<Button-1>", handle_click)
        title_label.bind("<Button-1>", handle_click)

        return header_frame

    def _toggle_section(self, pack_type: PackType, section: str) -> None:
        """Toggle the collapsed state of a section."""
        if pack_type == PackType.BEHAVIOR:
            if section == "missing_deps":
                self._behavior_missing_deps_collapsed = (
                    not self._behavior_missing_deps_collapsed
                )
            elif section == "enabled":
                self._behavior_enabled_collapsed = not self._behavior_enabled_collapsed
            else:
                self._behavior_disabled_collapsed = (
                    not self._behavior_disabled_collapsed
                )
        else:
            if section == "missing_deps":
                self._resource_missing_deps_collapsed = (
                    not self._resource_missing_deps_collapsed
                )
            elif section == "enabled":
                self._resource_enabled_collapsed = not self._resource_enabled_collapsed
            else:
                self._resource_disabled_collapsed = (
                    not self._resource_disabled_collapsed
                )

        # Refresh the lists to apply the change
        self._update_filtered_lists()

    def _on_world_change(self, world: str) -> None:
        """Handle world selection change."""
        if world != "No worlds found":
            self.selected_world = world
            self.refresh()

    def _on_addon_toggle(self, addon: Addon, enabled: bool) -> None:
        """Handle addon enable/disable toggle."""
        delete_state = self._get_delete_state(addon.uuid)
        if delete_state:
            messagebox.showwarning(
                "Deletion Pending",
                f"'{addon.name}' is currently {delete_state} and cannot be modified.",
            )
            self.refresh()
            return

        if self._is_server_running():
            self._show_server_running_warning()
            self.refresh()  # Reset the toggle switch
            return

        if not self.selected_world:
            messagebox.showwarning("Warning", "Please select a world first.")
            return

        # Check for missing dependencies when trying to enable
        if enabled and addon.has_missing_dependencies(self._installed_uuids):
            missing = addon.get_missing_dependencies(self._installed_uuids)
            messagebox.showwarning(
                "Missing Dependencies",
                f"Cannot enable '{addon.name}' because it has {len(missing)} missing "
                f"dependenc{'y' if len(missing) == 1 else 'ies'}.\n\n"
                "Please install the required dependencies first.",
            )
            self.refresh()  # Reset the toggle switch
            return

        world = self.selected_world
        action = "enable" if enabled else "disable"

        def work(manager: AddonManager) -> bool:
            if enabled:
                return manager.enable_addon(addon, world)
            return manager.disable_addon(addon, world)

        def done(success, error) -> None:
            self.refresh()
            if not success:
                messagebox.showerror("Error", f"Failed to {action} addon.")

        self._run_world_op(work, done)

    def _get_world_subpacks(self, pack_type: PackType) -> Dict[str, str]:
        """Return pack_id -> selected subpack folder for the selected world."""
        if pack_type == PackType.BEHAVIOR:
            return self._behavior_subpacks
        return self._resource_subpacks

    def _on_subpack_change(self, addon: Addon, subpack: Optional[str]) -> None:
        """Handle a subpack selection change for an enabled addon."""
        delete_state = self._get_delete_state(addon.uuid)
        if delete_state:
            messagebox.showwarning(
                "Deletion Pending",
                f"'{addon.name}' is currently {delete_state} and cannot be modified.",
            )
            self.refresh()
            return

        if self._is_server_running():
            self._show_server_running_warning()
            self.refresh()  # Reset the selector
            return

        if not self.selected_world:
            messagebox.showwarning("Warning", "Please select a world first.")
            self.refresh()
            return

        world = self.selected_world

        def done(success, error) -> None:
            self.refresh()
            if not success:
                messagebox.showerror(
                    "Error", f"Failed to change the subpack for '{addon.name}'."
                )

        self._run_world_op(
            lambda manager: manager.set_addon_subpack(addon, world, subpack), done
        )

    def _on_addon_delete(self, addon: Addon) -> None:
        """Handle addon deletion."""
        if self._is_server_running():
            self._show_server_running_warning()
            return

        existing_state = self._get_delete_state(addon.uuid)
        if existing_state:
            messagebox.showinfo(
                "Already Queued",
                f"'{addon.name}' is already {existing_state}.",
            )
            return

        result = messagebox.askyesno(
            "Queue Delete",
            f"Are you sure you want to delete '{addon.name}'?\n\n"
            "This will queue the deletion in the background.\n"
            "You can queue other deletions while this runs.\n\n"
            "IMPORTANT: If an addon has lots of files, deletion can take a while and the "
            "command issued by MCBManager will most likely timeout.\n"
            "If your server-management application has a built-in trash function, use that instead.",
        )

        if result:
            self._queue_addon_deletion(addon)

    def _on_delete_duplicate(self, addon: Addon) -> None:
        """Delete the duplicate copy from the opposite directory."""
        if self._is_server_running():
            self._show_server_running_warning()
            return

        counterpart = self._find_duplicate_counterpart(addon)
        if counterpart is None:
            messagebox.showinfo(
                "Duplicate Not Found",
                "No opposite-location duplicate was found for this addon.",
            )
            self.refresh()
            return

        location_text = (
            "development directory"
            if counterpart.is_development
            else "normal directory"
        )
        result = messagebox.askyesno(
            "Delete Duplicate",
            f"Delete duplicate copy '{counterpart.name}' from the {location_text}?\n\n"
            "The selected addon copy will be kept.",
        )
        if not result:
            return

        self._queue_addon_deletion(counterpart)

    def _on_move_up(self, addon: Addon) -> None:
        """Handle move up button click (increase priority)."""
        if self._get_delete_state(addon.uuid):
            return

        if self._is_server_running():
            self._show_server_running_warning()
            return

        if not self.selected_world:
            return

        world = self.selected_world
        self._run_world_op(
            lambda manager: manager.move_addon_priority(addon, world, -1),
            lambda success, error: self.refresh() if success else None,
        )

    def _on_move_down(self, addon: Addon) -> None:
        """Handle move down button click (decrease priority)."""
        if self._get_delete_state(addon.uuid):
            return

        if self._is_server_running():
            self._show_server_running_warning()
            return

        if not self.selected_world:
            return

        world = self.selected_world
        self._run_world_op(
            lambda manager: manager.move_addon_priority(addon, world, +1),
            lambda success, error: self.refresh() if success else None,
        )

    def _show_import_dialog(self) -> None:
        """Show the import addon dialog."""
        from ..config import config

        if self._is_server_running():
            self._show_server_running_warning()
            return

        dialog = ImportDialog(self.winfo_toplevel())
        self.winfo_toplevel().wait_window(dialog)

        if dialog.imported:
            # Auto-enable imported packs if setting is enabled
            if config.auto_enable_after_import and self.selected_world:
                self._auto_enable_imported_packs(dialog.imported_packs)
            else:
                self._refresh()

    def _auto_enable_imported_packs(self, imported_packs: list) -> None:
        """Automatically enable imported packs in the selected world."""
        # Refresh in background first, then enable imported packs from the updated list.
        self._request_data_refresh(
            on_complete=lambda packs=imported_packs: (
                self._auto_enable_imported_packs_after_refresh(packs)
            )
        )

    def _auto_enable_imported_packs_after_refresh(self, imported_packs: list) -> None:
        """Enable imported packs after a refresh has completed."""

        if not imported_packs or not self.selected_world:
            self.refresh()
            return

        # Get all packs
        all_packs = (
            self.addon_manager.get_behavior_packs()
            + self.addon_manager.get_resource_packs()
            + self.addon_manager.get_development_behavior_packs()
            + self.addon_manager.get_development_resource_packs()
        )

        world = self.selected_world

        def work(manager: AddonManager) -> None:
            # imported_packs is List[Tuple[folder_name, PackType]]
            for folder_name, pack_type in imported_packs:
                # Find the addon by matching folder name
                for addon in all_packs:
                    if addon.folder_name == folder_name and addon.pack_type == pack_type:
                        if not manager.is_addon_enabled_in_world(addon, world):
                            manager.enable_addon(addon, world)
                        break

        self._run_world_op(work, lambda result, error: self.refresh())

    def _request_data_refresh(
        self, on_complete: Optional[Callable[[], None]] = None
    ) -> None:
        """Request a data refresh, using parent background refresh when available."""
        if self.on_refresh:
            try:
                self.on_refresh(on_complete=on_complete)
            except TypeError:
                self.on_refresh()
                if on_complete:
                    try:
                        on_complete()
                    except Exception:
                        pass
            return

        self.addon_manager.refresh()
        self.refresh()
        if on_complete:
            try:
                on_complete()
            except Exception:
                pass

    def _refresh(self) -> None:
        """Refresh data from parent."""
        self._request_data_refresh()

    def _delete_all_behavior_packs(self) -> None:
        """Delete all custom (non-default) behavior packs."""
        self._delete_all_packs(PackType.BEHAVIOR)

    def _delete_all_resource_packs(self) -> None:
        """Delete all custom (non-default) resource packs."""
        self._delete_all_packs(PackType.RESOURCE)

    def _enable_all_behavior_packs(self) -> None:
        """Enable all custom (non-default) behavior packs."""
        self._enable_all_packs(PackType.BEHAVIOR)

    def _enable_all_resource_packs(self) -> None:
        """Enable all custom (non-default) resource packs."""
        self._enable_all_packs(PackType.RESOURCE)

    def _enable_all_packs(self, pack_type: PackType) -> None:
        """Enable all custom packs of the specified type."""
        if self._is_server_running():
            self._show_server_running_warning()
            return

        if not self.selected_world:
            messagebox.showwarning("Warning", "Please select a world first.")
            return

        # Get packs of the specified type, excluding defaults
        if pack_type == PackType.BEHAVIOR:
            all_packs = self._behavior_packs
            pack_type_name = "behavior"
        else:
            all_packs = self._resource_packs
            pack_type_name = "resource"

        # Filter to only custom (non-default) packs that are not already enabled
        custom_packs = [pack for pack in all_packs if not pack.is_default]
        disabled_packs = [
            pack
            for pack in custom_packs
            if not self.addon_manager.is_addon_enabled_in_world(
                pack, self.selected_world
            )
        ]

        if not custom_packs:
            messagebox.showinfo(
                "No Custom Packs",
                f"There are no custom {pack_type_name} packs to enable.",
            )
            return

        if not disabled_packs:
            messagebox.showinfo(
                "All Enabled",
                f"All custom {pack_type_name} packs are already enabled.",
            )
            return

        world = self.selected_world

        def work(manager: AddonManager) -> Tuple[int, int]:
            enabled_count = 0
            failed_count = 0
            for pack in disabled_packs:
                if manager.enable_addon(pack, world):
                    enabled_count += 1
                else:
                    failed_count += 1
            return enabled_count, failed_count

        def done(result, error) -> None:
            enabled_count, failed_count = result or (0, len(disabled_packs))
            self._refresh()

            if failed_count == 0:
                messagebox.showinfo(
                    "Enable Complete",
                    f"Successfully enabled {enabled_count} {pack_type_name} pack(s).",
                )
            else:
                messagebox.showwarning(
                    "Enable Partially Complete",
                    f"Enabled {enabled_count} pack(s), but {failed_count} failed to enable.",
                )

        self._run_world_op(work, done)

    def _delete_all_packs(self, pack_type: PackType) -> None:
        """Delete all custom packs of the specified type."""
        if self._is_server_running():
            self._show_server_running_warning()
            return

        # Get packs of the specified type, excluding defaults
        if pack_type == PackType.BEHAVIOR:
            all_packs = self._behavior_packs
            pack_type_name = "behavior"
        else:
            all_packs = self._resource_packs
            pack_type_name = "resource"

        # Filter to only custom (non-default) packs
        custom_packs = [pack for pack in all_packs if not pack.is_default]

        if not custom_packs:
            messagebox.showinfo(
                "No Custom Packs",
                f"There are no custom {pack_type_name} packs to delete.",
            )
            return

        # Confirm deletion
        result = messagebox.askyesno(
            "Confirm Delete All",
            f"Are you sure you want to delete all {len(custom_packs)} custom {pack_type_name} pack(s)?\n\n"
            "This will remove them from the server and cannot be undone.\n"
            "Default packs will not be deleted.\n\n"
            "IMPORTANT: If addons have lots of files, deletion can take a while and the "
            "command issued by MCBManager will most likely timeout.\n"
            "If your server-management application has a built-in trash function, use that instead.",
        )

        if not result:
            return

        queued_count = 0
        for pack in custom_packs:
            if self._queue_addon_deletion(pack, show_already_queued_warning=False):
                queued_count += 1

        if queued_count > 0:
            messagebox.showinfo(
                "Delete Queued",
                f"Queued {queued_count} custom {pack_type_name} pack(s) for background deletion.",
            )
        else:
            messagebox.showinfo(
                "Nothing Queued",
                f"No additional {pack_type_name} packs were queued for deletion.",
            )


class AddonCard(ctk.CTkFrame):
    """Card widget for displaying addon information."""

    def __init__(
        self,
        parent,
        addon: Addon,
        world: Optional[str],
        addon_manager: AddonManager,
        on_toggle: Optional[Callable] = None,
        on_delete: Optional[Callable] = None,
        on_delete_duplicate: Optional[Callable] = None,
        on_move_up: Optional[Callable] = None,
        on_move_down: Optional[Callable] = None,
        position: Optional[int] = None,
        total_enabled: int = 0,
        installed_uuids: Optional[set] = None,
        deletion_state: Optional[str] = None,
        is_enabled: bool = False,
        is_server_wide: bool = False,
        has_location_conflict: bool = False,
        subpack: Optional[str] = None,
        on_subpack_change: Optional[Callable] = None,
    ):
        super().__init__(parent)

        self.addon = addon
        self.world = world
        self.addon_manager = addon_manager
        self.on_toggle = on_toggle
        self.on_delete = on_delete
        self.on_delete_duplicate = on_delete_duplicate
        self.on_move_up = on_move_up
        self.on_move_down = on_move_down
        self.position = position
        self.total_enabled = total_enabled
        self.installed_uuids = installed_uuids or self._get_installed_uuids()
        self.deletion_state = deletion_state
        self.is_enabled = is_enabled
        self.is_server_wide = is_server_wide
        self.has_location_conflict = has_location_conflict
        self.subpack = subpack
        self.on_subpack_change = on_subpack_change
        self._subpack_choices: Dict[str, Optional[str]] = {}
        self.subpack_menu: Optional[ctk.CTkOptionMenu] = None
        self._has_issues = False
        self._has_missing_deps = False
        self._has_location_conflict = False
        self.info_container: Optional[ctk.CTkFrame] = None
        self.delete_status_label: Optional[ctk.CTkLabel] = None
        self.delete_duplicate_btn: Optional[ctk.CTkButton] = None

        self._create_widgets()

    def _create_widgets(self) -> None:
        """Create card widgets."""
        # Check version compatibility
        is_compatible = self.addon.is_compatible

        # Check for missing dependencies
        has_missing_deps = self.addon.has_missing_dependencies(self.installed_uuids)
        has_beta_api_deps = self.addon.has_minecraft_beta_dependencies()
        missing_deps_count = len(
            self.addon.get_missing_dependencies(self.installed_uuids)
        )
        self._has_missing_deps = has_missing_deps
        self._has_location_conflict = self.has_location_conflict

        # Determine if addon has critical issues (incompatible or missing dependencies).
        # Location conflicts are highlighted separately.
        has_issues = not is_compatible or has_missing_deps
        self._has_issues = has_issues
        is_delete_queued = self.deletion_state in {"queued", "deleting"}

        # Use pack layout for more stable rendering during scroll
        self.configure(height=70)
        self.pack_propagate(False)

        # Set border color for addons with issues
        if is_delete_queued:
            self.configure(border_width=2, border_color="#FFA000")
        elif self.has_location_conflict:
            self.configure(border_width=2, border_color="#D32F2F")
        elif has_issues:
            self.configure(border_width=2, border_color="#D32F2F")
        elif has_beta_api_deps:
            self.configure(border_width=2, border_color="#FF9800")

        # Main container using pack for stability
        main_container = ctk.CTkFrame(self, fg_color="transparent")
        main_container.pack(fill="both", expand=True, padx=5, pady=5)

        # Icon placeholder
        icon_frame = ctk.CTkFrame(main_container, width=50, height=50, corner_radius=5)
        icon_frame.pack(side="left", padx=(5, 10), pady=5)
        icon_frame.pack_propagate(False)
        self._icon_frame = icon_frame
        self._has_pack_icon = False

        # Try to load pack icon from cache
        # Icons are downloaded during the background refresh; never fetch
        # over SFTP while building the list.
        icon_file = (
            server_fs.peek_local_file_copy(self.addon.icon_path)
            if self.addon.icon_path
            else None
        )
        if icon_file:
            photo = get_cached_icon(icon_file)
            if photo:
                icon_label = ctk.CTkLabel(icon_frame, image=photo, text="")
                icon_label.place(relx=0.5, rely=0.5, anchor="center")
                self._has_pack_icon = True
            else:
                self._show_default_icon(icon_frame)
        else:
            self._show_default_icon(icon_frame)

        # Controls frame (pack on right side first)
        controls_frame = ctk.CTkFrame(main_container, fg_color="transparent")
        controls_frame.pack(side="right", padx=(10, 5), pady=5)

        # Info container in the middle (takes remaining space)
        info_container = ctk.CTkFrame(main_container, fg_color="transparent")
        info_container.pack(side="left", fill="both", expand=True, pady=5)
        self.info_container = info_container

        # Pack name with position indicator for enabled packs
        name_text = self.addon.name
        if self.position is not None:
            # Show position as 1-indexed for user display
            name_text = f"#{self.position + 1}  {self.addon.name}"

        # Use red text color for addons with issues
        name_color = (
            "#D32F2F"
            if self.has_location_conflict
            else "#D32F2F"
            if has_issues
            else "#FF9800"
            if has_beta_api_deps
            else None
        )

        name_label = ctk.CTkLabel(
            info_container,
            text=name_text,
            font=ctk.CTkFont(size=14, weight="bold"),
            anchor="w",
            text_color=name_color,
        )
        name_label.pack(anchor="sw", pady=(5, 0))

        # Pack info - show warnings for issues
        info_text = f"v{self.addon.version_string}"
        issue_messages: List[str] = []
        if self.has_location_conflict:
            issue_messages.append(
                "Duplicate install: delete one copy (development or normal directory)"
            )
        if not is_compatible:
            issue_messages.append(
                f"requires MC {self.addon.min_engine_version_string}"
            )
        if has_missing_deps:
            missing_text = (
                f"{missing_deps_count} missing dependency"
                if missing_deps_count == 1
                else f"{missing_deps_count} missing dependencies"
            )
            issue_messages.append(missing_text)

        if issue_messages:
            info_text += f" ({'; '.join(issue_messages)})"
        elif has_beta_api_deps:
            info_text += " (Needs Beta APIs)"
        elif self.addon.description:
            desc = self.addon.description[:50]
            if len(self.addon.description) > 50:
                desc += "..."
            info_text += f" - {desc}"

        info_color = (
            "#D32F2F"
            if self.has_location_conflict
            else "#D32F2F"
            if has_issues
            else "#FF9800"
            if has_beta_api_deps
            else "gray"
        )

        info_label = ctk.CTkLabel(
            info_container,
            text=info_text,
            font=ctk.CTkFont(size=11),
            text_color=info_color,
            anchor="w",
        )
        info_label.pack(anchor="nw", pady=(0, 5))

        if self.deletion_state == "queued":
            self.delete_status_label = ctk.CTkLabel(
                info_container,
                text="Queued for deletion",
                font=ctk.CTkFont(size=11, weight="bold"),
                text_color="#FFA000",
                anchor="w",
            )
            self.delete_status_label.pack(anchor="nw", pady=(0, 2))
        elif self.deletion_state == "deleting":
            self.delete_status_label = ctk.CTkLabel(
                info_container,
                text="Deleting in background...",
                font=ctk.CTkFont(size=11, weight="bold"),
                text_color="#FFA000",
                anchor="w",
            )
            self.delete_status_label.pack(anchor="nw", pady=(0, 2))

        # Priority controls (only for enabled packs with move callbacks)
        if self.position is not None and (self.on_move_up or self.on_move_down):
            priority_frame = ctk.CTkFrame(controls_frame, fg_color="transparent")
            priority_frame.pack(side="left", padx=(0, 15))

            # Up button (disabled if already at top)
            can_move_up = self.position > 0
            self.up_btn = ctk.CTkButton(
                priority_frame,
                text="\u25b2",  # Unicode up triangle
                width=30,
                height=24,
                font=ctk.CTkFont(size=10),
                command=self._on_move_up_click,
                state="normal" if can_move_up and not is_delete_queued else "disabled",
                fg_color="#555555" if can_move_up else "#333333",
            )
            self.up_btn.pack(side="left", padx=2)

            # Down button (disabled if already at bottom)
            can_move_down = self.position < self.total_enabled - 1
            self.down_btn = ctk.CTkButton(
                priority_frame,
                text="\u25bc",  # Unicode down triangle
                width=30,
                height=24,
                font=ctk.CTkFont(size=10),
                command=self._on_move_down_click,
                state="normal"
                if can_move_down and not is_delete_queued
                else "disabled",
                fg_color="#555555" if can_move_down else "#333333",
            )
            self.down_btn.pack(side="left", padx=2)

        # Subpack selector (only for packs enabled in the selected world)
        if (
            self.on_subpack_change
            and self.is_enabled
            and not self.is_server_wide
            and self.addon.has_subpacks
        ):
            self._create_subpack_menu(controls_frame, is_delete_queued)

        # Disable switch for addons with missing dependencies
        switch_state = (
            "disabled"
            if has_missing_deps
            or is_delete_queued
            or self.is_server_wide
            or self.has_location_conflict
            else "normal"
        )

        self.switch_var = ctk.BooleanVar(value=self.is_enabled)
        self.switch = ctk.CTkSwitch(
            controls_frame,
            text=(
                "Deleting..."
                if self.deletion_state == "deleting"
                else "Queued"
                if self.deletion_state == "queued"
                else "Always On"
                if self.is_server_wide
                else "Duplicate Install"
                if self.has_location_conflict
                else "Enabled"
                if not has_missing_deps
                else "Missing Deps"
            ),
            variable=self.switch_var,
            command=self._on_switch_toggle,
            width=40,
            state=switch_state,
        )
        self.switch.pack(side="left", padx=(0, 10))

        # Info button
        self.info_btn = ctk.CTkButton(
            controls_frame,
            text="Info",
            width=50,
            height=28,
            fg_color="#555555",
            hover_color="#666666",
            command=self._on_info_click,
            state="disabled" if is_delete_queued else "normal",
        )
        self.info_btn.pack(side="left", padx=(0, 5))

        if self.has_location_conflict:
            self.delete_duplicate_btn = ctk.CTkButton(
                controls_frame,
                text="Delete Duplicate",
                width=130,
                height=28,
                fg_color="#D32F2F",
                hover_color="#B71C1C",
                command=self._on_delete_duplicate_click,
                state="disabled" if is_delete_queued else "normal",
            )
            self.delete_duplicate_btn.pack(side="left", padx=(0, 5))

        # Delete button
        self.delete_btn = ctk.CTkButton(
            controls_frame,
            text="Queued"
            if self.deletion_state == "queued"
            else "Deleting"
            if self.deletion_state == "deleting"
            else "Delete",
            width=60,
            height=28,
            fg_color="#D32F2F",
            hover_color="#B71C1C",
            command=self._on_delete_click,
            state="disabled" if is_delete_queued else "normal",
        )
        self.delete_btn.pack(side="left")

    SUBPACK_NONE_LABEL = "No subpack"

    def _create_subpack_menu(self, parent: ctk.CTkFrame, is_delete_queued: bool) -> None:
        """Create the dropdown used to pick this world's subpack."""
        choices: Dict[str, Optional[str]] = {self.SUBPACK_NONE_LABEL: None}
        for folder, name in self.addon.get_subpack_options():
            label = name
            if label in choices:
                label = f"{name} ({folder})"
            choices[label] = folder

        current_label = self.SUBPACK_NONE_LABEL
        if self.subpack:
            for label, folder in choices.items():
                if folder == self.subpack:
                    current_label = label
                    break
            else:
                # World selects a subpack the manifest no longer declares.
                current_label = f"{self.subpack} (missing)"
                choices[current_label] = self.subpack

        self._subpack_choices = choices
        self.subpack_menu = ctk.CTkOptionMenu(
            parent,
            values=list(choices.keys()),
            width=150,
            height=28,
            dynamic_resizing=False,
            command=self._on_subpack_select,
            state="disabled" if is_delete_queued else "normal",
        )
        self.subpack_menu.set(current_label)
        self.subpack_menu.pack(side="left", padx=(0, 10))

    def _on_subpack_select(self, label: str) -> None:
        """Handle a subpack choice from the dropdown."""
        folder = self._subpack_choices.get(label)
        if folder == self.subpack:
            return
        if self.on_subpack_change:
            self.on_subpack_change(self.addon, folder)

    def _get_installed_uuids(self) -> set:
        """Get set of all installed addon UUIDs."""
        all_addons = (
            self.addon_manager.get_behavior_packs()
            + self.addon_manager.get_resource_packs()
            + self.addon_manager.get_development_behavior_packs()
            + self.addon_manager.get_development_resource_packs()
        )
        return {addon.uuid for addon in all_addons}

    def load_icon_if_ready(self) -> None:
        """Swap the placeholder for the pack icon once it has been downloaded."""
        if self._has_pack_icon or not self.addon.icon_path:
            return
        icon_file = server_fs.peek_local_file_copy(self.addon.icon_path)
        photo = get_cached_icon(icon_file) if icon_file else None
        if not photo:
            return
        for child in self._icon_frame.winfo_children():
            child.destroy()
        icon_label = ctk.CTkLabel(self._icon_frame, image=photo, text="")
        icon_label.place(relx=0.5, rely=0.5, anchor="center")
        self._has_pack_icon = True

    def _show_default_icon(self, frame: ctk.CTkFrame) -> None:
        """Show default pack icon."""
        pack_type_char = "B" if self.addon.pack_type == PackType.BEHAVIOR else "R"
        icon_label = ctk.CTkLabel(
            frame,
            text=pack_type_char,
            font=ctk.CTkFont(size=20, weight="bold"),
            text_color="gray",
        )
        icon_label.place(relx=0.5, rely=0.5, anchor="center")

    def _on_switch_toggle(self) -> None:
        """Handle switch toggle."""
        if self.is_server_wide:
            self.switch_var.set(True)
            return
        if self.has_location_conflict:
            self.switch_var.set(self.is_enabled)
            return
        if self.on_toggle:
            self.on_toggle(self.addon, self.switch_var.get())

    def _on_delete_click(self) -> None:
        """Handle delete button click."""
        if self.on_delete:
            self.on_delete(self.addon)

    def _on_delete_duplicate_click(self) -> None:
        """Handle delete duplicate button click."""
        if self.on_delete_duplicate:
            self.on_delete_duplicate(self.addon)

    def _on_move_up_click(self) -> None:
        """Handle move up button click."""
        if self.on_move_up:
            self.on_move_up(self.addon)

    def _on_move_down_click(self) -> None:
        """Handle move down button click."""
        if self.on_move_down:
            self.on_move_down(self.addon)

    def _on_info_click(self) -> None:
        """Handle info button click."""
        from .addon_details_dialog import AddonDetailsDialog

        dialog = AddonDetailsDialog(
            self.winfo_toplevel(), self.addon, self.addon_manager
        )
        self.winfo_toplevel().wait_window(dialog)

    def set_deletion_state(self, state: Optional[str]) -> None:
        """Update deletion state visuals without rebuilding all addon cards."""
        self.deletion_state = state
        is_delete_queued = state in {"queued", "deleting"}

        if is_delete_queued:
            self.configure(border_width=2, border_color="#FFA000")
        elif self._has_location_conflict:
            self.configure(border_width=2, border_color="#D32F2F")
        elif self._has_issues:
            self.configure(border_width=2, border_color="#D32F2F")
        elif self.addon.has_minecraft_beta_dependencies():
            self.configure(border_width=2, border_color="#FF9800")
        else:
            self.configure(border_width=0)

        if state is None:
            if self.delete_status_label is not None:
                self.delete_status_label.destroy()
                self.delete_status_label = None
        else:
            text = (
                "Deleting in background..."
                if state == "deleting"
                else "Queued for deletion"
            )
            if self.delete_status_label is None and self.info_container is not None:
                self.delete_status_label = ctk.CTkLabel(
                    self.info_container,
                    text=text,
                    font=ctk.CTkFont(size=11, weight="bold"),
                    text_color="#FFA000",
                    anchor="w",
                )
                self.delete_status_label.pack(anchor="nw", pady=(0, 2))
            elif self.delete_status_label is not None:
                self.delete_status_label.configure(text=text)

        switch_text = (
            "Deleting..."
            if state == "deleting"
            else "Queued"
            if state == "queued"
            else "Always On"
            if self.is_server_wide
            else "Duplicate Install"
            if self._has_location_conflict
            else "Missing Deps"
            if self._has_missing_deps
            else "Enabled"
            if self.switch_var.get()
            else "Disabled"
        )
        self.switch.configure(
            text=switch_text,
            state=(
                "disabled"
                if is_delete_queued
                or self._has_missing_deps
                or self.is_server_wide
                or self._has_location_conflict
                else "normal"
            ),
        )
        self.info_btn.configure(state="disabled" if is_delete_queued else "normal")
        if self.delete_duplicate_btn is not None:
            self.delete_duplicate_btn.configure(
                state="disabled" if is_delete_queued else "normal"
            )
        self.delete_btn.configure(
            text="Deleting"
            if state == "deleting"
            else "Queued"
            if state == "queued"
            else "Delete",
            state="disabled" if is_delete_queued else "normal",
        )

        if hasattr(self, "up_btn"):
            self.up_btn.configure(state="disabled" if is_delete_queued else "normal")
        if hasattr(self, "down_btn"):
            self.down_btn.configure(state="disabled" if is_delete_queued else "normal")
