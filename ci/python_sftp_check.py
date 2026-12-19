"""Drive the Python app's SFTP layer against the CI server, as the GUI would.

Run with the app checkout as the working directory, after seed_server.py.
Covers: password from the credential store, small direct uploads, a large
upload that goes up as one zip and is unzipped over exec, reads, listing,
and deleting.
"""

import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path.cwd()))

from src.config import config  # noqa: E402
from src.server.filesystem import server_fs  # noqa: E402

failures = []


def check(name, cond, detail=""):
    print(("PASS " if cond else "FAIL ") + name + (f": {detail}" if detail and not cond else ""))
    if not cond:
        failures.append(name)


expected = sys.argv[1]
check("password read from credential store", config.sftp_password == expected,
      f"got {config.sftp_password!r}")

ok, msg = server_fs.validate_sftp_connection(
    config.sftp_host, config.sftp_port, config.sftp_username, config.sftp_password,
    config.sftp_key_file, config.sftp_remote_path, timeout=10,
)
check("validate_sftp_connection", ok, msg)

check("server.properties visible", server_fs.exists("server.properties"))
names = sorted(e.name for e in server_fs.list_dir("development_behavior_packs"))
check("list_dir", names == ["ci_data_pack"], str(names))

server_fs.write_text("worlds/Bedrock level/world_behavior_packs.json", "[]")
check("write/read text", server_fs.read_text("worlds/Bedrock level/world_behavior_packs.json") == "[]")

with tempfile.TemporaryDirectory() as tmp:
    small = Path(tmp) / "small"
    (small / "sub dir").mkdir(parents=True)
    (small / "manifest.json").write_text("{}", encoding="utf-8")
    (small / "sub dir" / "a.txt").write_text("hello", encoding="utf-8")
    logs = server_fs.copy_dir_from_local(small, "behavior_packs/ci_small")
    print("\n".join("  " + l for l in logs))
    check("small upload keeps nested path",
          server_fs.read_text("behavior_packs/ci_small/sub dir/a.txt") == "hello")
    check("no backslashes in remote names",
          all("\\" not in e.name for e in server_fs.list_dir("behavior_packs/ci_small")))

    big = Path(tmp) / "big"
    count = server_fs.SFTP_ARCHIVE_FILE_THRESHOLD + 5
    for i in range(count):
        d = big / "textures" / f"d{i % 3}"
        d.mkdir(parents=True, exist_ok=True)
        (d / f"f{i}.txt").write_bytes(b"x" * (50_000 + i))
    (big / "manifest.json").write_text("{}", encoding="utf-8")
    start = time.monotonic()
    logs = server_fs.copy_dir_from_local(big, "behavior_packs/ci_big")
    print("\n".join("  " + l for l in logs))
    print(f"  large upload took {time.monotonic() - start:.1f}s")
    joined = "\n".join(logs).lower()
    check("large upload used remote archive", "archive" in joined or "zip" in joined, joined[:400])
    path = "behavior_packs/ci_big/textures/d1/f4.txt"
    check("large upload contents", server_fs.exists(path)
          and len(server_fs.get_local_file_copy(path).read_bytes()) == 50_004)
    check("archive cleaned up", not any(e.name.endswith(".zip")
                                        for e in server_fs.list_dir("behavior_packs")))

check("delete_tree", server_fs.delete_tree("behavior_packs/ci_big")
      and not server_fs.exists("behavior_packs/ci_big"))
server_fs.delete_tree("behavior_packs/ci_small")
server_fs.close()

if failures:
    print(f"\n{len(failures)} check(s) failed: {failures}")
    sys.exit(1)
print("\nAll Python SFTP checks passed")
