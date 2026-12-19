"""Prepare a fake Bedrock server folder and an MCBManager 1.5.1-style config.

Writes ~/.minecraft_addon_manager/config.json pointing at the CI SFTP server,
and stores the password with Python `keyring` under the same service and
account names 1.5.1 uses, so each app has to find it in the OS credential
store (Windows Credential Manager, macOS Keychain or Secret Service on the runner).

Usage: seed_server.py <server_dir> <remote_path> <port> <user> <password>
"""

import json
import os
import sys
from pathlib import Path

import keyring

server_dir, remote_path, port, user, password = sys.argv[1:6]
root = Path(server_dir)

(root / "worlds" / "Bedrock level").mkdir(parents=True, exist_ok=True)
(root / "server.properties").write_text(
    "server-name=CI Server\nlevel-name=Bedrock level\nserver-port=19132\n",
    encoding="utf-8",
)
(root / "worlds" / "Bedrock level" / "levelname.txt").write_text("Bedrock level", encoding="utf-8")

packs = [("development_behavior_packs", "data", 0), ("development_resource_packs", "resources", 0)]
# Installed packs show as cards in the add-on list. Several of them make a UI
# that does slow work per card visibly hang.
packs += [("behavior_packs", "data", i) for i in range(1, 7)]
packs += [("resource_packs", "resources", i) for i in range(1, 4)]
for folder, mtype, n in packs:
    pack = root / folder / f"ci_{mtype}_pack" if n == 0 else root / folder / f"ci_{mtype}_pack_{n}"
    pack.mkdir(parents=True, exist_ok=True)
    uuid = f"11111111-1111-4111-8{n:03d}-11111111111" + ("1" if mtype == "data" else "2")
    (pack / "manifest.json").write_text(
        json.dumps(
            {
                "format_version": 2,
                "header": {
                    "name": f"CI {mtype} pack {n}",
                    "description": "Seeded by the Windows CI workflow",
                    "uuid": uuid,
                    "version": [1, 0, 0],
                    "min_engine_version": [1, 21, 0],
                },
                "modules": [
                    {
                        "type": mtype,
                        "uuid": uuid[:-1] + "9",
                        "version": [1, 0, 0],
                    }
                ],
            },
            indent=2,
        ),
        encoding="utf-8",
    )

cfg_dir = Path.home() / ".minecraft_addon_manager"
cfg_dir.mkdir(parents=True, exist_ok=True)
(cfg_dir / "config.json").write_text(
    json.dumps(
        {
            "connection_type": "sftp",
            "server_path": "",
            "sftp_host": "127.0.0.1",
            "sftp_port": int(port),
            "sftp_username": user,
            "sftp_key_file": "",
            "sftp_remote_path": remote_path,
            "sftp_timeout": 10,
            # TEST-NET address: status queries get no answer and time out, as
            # they do when the Bedrock server is down or firewalled (issue #7).
            "sftp_status_host": "192.0.2.1",
            "theme": "dark",
            "default_packs_detected": True,
            "default_pack_uuids": [],
            "check_for_updates": False,
        },
        indent=2,
    ),
    encoding="utf-8",
)

if os.environ.get("MCB_SEED_NO_KEYRING") == "1":
    # The caller stores the password itself (see unix-test.yml on macOS).
    print("password not stored; MCB_SEED_NO_KEYRING=1")
else:
    keyring.set_password("MCBManager", "sftp_password", password)
    assert keyring.get_password("MCBManager", "sftp_password") == password
    print(f"keyring backend: {keyring.get_keyring()!r}")
print(f"seeded {root} and {cfg_dir / 'config.json'}")
