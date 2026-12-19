# Windows CI helpers

Used by `.github/workflows/windows-test.yml`, which runs on a `windows-latest`
runner for every pull request and push to `main`, and on demand from the
Actions tab (or `gh workflow run windows-test.yml -f refs="branch-a,branch-b"`).
For each ref it checks out that has `src-tauri/`, it runs the type check,
`cargo test`, the ignored `sftp_roundtrip` test, `tauri build` (MSI + NSIS) and
a launch check. The helpers themselves are Python scripts; the app is not.

| File | Purpose |
| --- | --- |
| `sftp_server.py` | Paramiko SFTP + exec server standing in for a Linux Bedrock host. Logs every login, can add a delay per request. |
| `bin/unzip` | `unzip` for the exec side (Git for Windows has none). |
| `seed_server.py` | Fake Bedrock server folder, a 1.5.1-style `config.json`, and the SFTP password saved with Python `keyring` the way 1.5.1 does. |
| `start_servers.ps1` | Seeds once, starts a fast (2222) and a slow (2223, 0.5 s/request) server. Dot-source it in every step that needs them: the runner stops background processes when a step ends. |
| `run_smoke.ps1` / `smoke_launch.ps1` | Launch a built app three times against the slow server. Fails if the window is "Not Responding" for over 5 s, never appears, or the app never logs in with the saved password. Takes a screenshot per launch. |
| `smoke_unix.sh` / `unix_checks.sh` | Linux and macOS counterpart, used by `unix-test.yml`: SFTP round trip, then three launches against the slow server. Fails if the app exits, never logs in with the saved password, or (Linux) the window is blank. |
| `webview_probe.py` | Tauri only: lists the WebView2 processes after each launch, for diagnosing blank windows. |
| `dump_logs.ps1` | Prints server logs into the job log, and screenshots as base64 JPEG between `BEGIN-SCREENSHOT`/`END-SCREENSHOT` markers. |

Everything is also uploaded as the `windows-tauri-*` artifacts.
