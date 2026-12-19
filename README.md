# MCBManager

![MCBManager](assets/MCBManager.png)

A fast, good-looking desktop app for managing addons on a **Minecraft Bedrock Dedicated Server**. Import, enable, order and delete behavior and resource packs, on a local server folder or over SFTP. No more unzipping addons by hand or copying `pack_id`s and versions into world JSON files: drop your addons in and MCBManager handles the rest.

> **2.0 is a full rewrite.** The Python/Tk app has been replaced by a native [Tauri](https://tauri.app) app: a Rust backend with a React interface. Downloads are about 8 MB, it starts instantly and it uses far less memory. Your existing settings in `~/.minecraft_addon_manager/config.json` carry over.

## IMPORTANT NOTE

MCBManager does its best to detect and import addons, but not all addons are packaged the same way. If an addon doesn't import correctly, please report it on the [Issues page](https://github.com/SiderealEmu/MCBManager/issues).

## Features

- **Import anything:** `.mcaddon`, `.mcpack`, `.zip`, pack folders, or a folder full of addon files. Several at once, or drag them straight onto the window.
  - Nested `.mcpack`s inside `.mcaddon`s are unpacked automatically.
  - Generic or placeholder pack names (`BP`, `pack.name`, …) get sensible folder names.
  - Re-importing a newer version **updates the pack in place** and bumps the version in every world that uses it.
- **Per-world enable/disable** with optimistic, instant toggles.
- **World packs:** packs stored inside a world folder (`worlds/<world>/behavior_packs`, as worlds exported from the game carry them) are listed for that world.
- **Per-world subpacks:** pick which subpack (for example a texture resolution or memory tier) each world loads.
- **Drag-and-drop load order:** reorder enabled packs to control which addon takes precedence.
- **Problem detection** (warnings, never locks): missing dependencies, Minecraft beta API usage, addons that need a newer server version, and packs installed in both normal and development folders.
- **Development packs:** separate views for `development_behavior_packs` / `development_resource_packs`, plus an option to import straight into them.
- **Bulk operations:** multi-select, enable/disable/delete selected, enable or delete all custom packs.
- **Default pack handling:** hide the packs that shipped with your server; bulk actions never touch them.
- **Live server status:** native Bedrock ping (version, players, latency, MOTD) and local process detection. Changes are locked while the server runs, so files aren't modified while in use.
- **Server overview:** worlds, enabled pack counts, and all `server.properties` values.
- **Local or SFTP:** key, agent or password auth, resumable uploads, and large packs uploaded as a single archive and extracted remotely. Passwords are stored in your OS keychain.
- Search, Minecraft `§` color codes rendered in names, dark/light/system themes, keyboard shortcuts, update checks.

### Future plans

- Manage multiple servers
- Addon performance metrics

### Pipe dreams

If this takes off, I'll look at turning MCBManager into a full Bedrock server launcher: spinning up servers, managing users and worlds, logging, statistics and more.

## Download

Get the latest release for your platform from the [Releases](https://github.com/SiderealEmu/MCBManager/releases) page:

| Platform | File |
| --- | --- |
| Windows | `MCBManager_x.y.z_x64-setup.exe` (installer) or `.msi` |
| macOS | `MCBManager_x.y.z_aarch64.dmg` (Apple Silicon) or `_x64.dmg` (Intel) |
| Linux | `.AppImage`, `.deb` or `.rpm` |

**Windows:** SmartScreen may warn on first run. Click *More info* → *Run anyway*.
**macOS:** the app isn't notarized yet. Right-click the app → *Open* the first time.
**Linux:** `chmod +x MCBManager_*.AppImage && ./MCBManager_*.AppImage`. The AppImage needs FUSE 2 (`libfuse2`, or `libfuse2t64` on Ubuntu 24.04 / Linux Mint 22); on Debian, Ubuntu or Mint the `.deb` installs everything it needs instead.

## Upgrading from 1.x

1.5.1 checks for updates on startup and will offer 2.0. It opens the release page; download the file for your platform from the table above and install it.

- Your settings carry over: the connection, server path, default packs and theme are read from the same `~/.minecraft_addon_manager/config.json`, and the saved SFTP password is read from the same OS keychain entry.
- **macOS:** the first time 2.0 reads that password, macOS asks whether MCBManager may use it, because 1.x saved it. Enter your Mac login password and click **Always Allow**; it won't ask again.
- 2.0 is installed as a normal app, so the old single-file `MCBManager.exe` / `MCBManager-linux.bin` / `.dmg` can simply be deleted once 2.0 is running.
- The version and build you're running are shown under the app name in the sidebar and in **Settings → About**.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl/⌘ + K` | Search packs |
| `Ctrl/⌘ + I` | Import addons |
| `F5` / `Ctrl/⌘ + R` | Refresh |
| `Ctrl/⌘ + ,` | Settings |
| `Esc` | Close panel / dialog |

## Building from source

Requirements: [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (stable), and the [Tauri system dependencies](https://v2.tauri.app/start/prerequisites/) for your OS.

On Debian/Ubuntu:

```bash
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libsecret-1-dev libdbus-1-dev
```

On immutable distros (Bazzite, Silverblue, SteamOS…), install those inside a distrobox/toolbox container rather than on the host.

```bash
git clone https://github.com/SiderealEmu/MCBManager.git
cd MCBManager
npm install
npm run dev        # run the app with hot reload
npm run build      # produce installers in src-tauri/target/release/bundle
```

Other useful commands:

```bash
npm run dev:web                                # UI only, in a browser, with a mock backend
npm run typecheck                              # TypeScript checks
cargo test --manifest-path src-tauri/Cargo.toml  # backend tests
```

### Project layout

```
src/               React + TypeScript UI (Tailwind CSS, Motion, dnd-kit)
src/dev/mock.ts    Fake backend used by `npm run dev:web`
src-tauri/src/     Rust backend
  config.rs        Settings (same file/keys as 1.x) + OS keychain
  fs.rs            Local and SFTP server file access
  library.rs       Pack scanning, world pack lists, load order
  importer.rs      .mcaddon/.mcpack/.zip/folder import
  status.rs        Bedrock RakNet ping, server.properties, process detection
  lib.rs           App state and the commands the UI calls
```

## Getting started

1. Launch MCBManager.
2. Connect your server: pick the local server folder, or enter SFTP details and the remote server path.
3. If packs are already installed, tell MCBManager whether they came with the server (they'll be hidden as defaults) or are your own.
4. Drop in addons and start enabling them per world.

## Configuration

Settings are stored in `~/.minecraft_addon_manager/config.json`. The SFTP password is kept in the OS credential store (Keychain, Windows Credential Manager, or Secret Service).

## Support

If you find MCBManager useful, consider supporting development:

[![Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/siderealemu)

## License

MIT
