"""A small SFTP + exec server for CI, built on paramiko.

It stands in for a Linux Bedrock host so the Windows builds can be tested
end to end on a GitHub runner. Paths are POSIX on the wire. On Windows,
"/c/Users/x" maps to "C:\\Users\\x", the same form Git Bash uses, so the
`cd ... && unzip ...` commands the apps send over exec run in Git Bash on
the same files the SFTP side sees.

Every successful login is appended to the --log file as
"AUTH_OK <user> <password>" so a test can check which password an app sent.
--delay adds a pause to every SFTP request to imitate a slow link: a UI that
does network work on its main thread stops responding under it.
"""

import argparse
import os
import shutil
import socket
import subprocess
import sys
import threading
import time

import paramiko
from paramiko import (
    SFTP_FAILURE,
    SFTP_NO_SUCH_FILE,
    SFTP_OK,
    SFTP_PERMISSION_DENIED,
    SFTPAttributes,
    SFTPHandle,
    SFTPServer,
    SFTPServerInterface,
)

WINDOWS = os.name == "nt"
ARGS = None
LOG_LOCK = threading.Lock()


def log(line):
    with LOG_LOCK:
        with open(ARGS.log, "a", encoding="utf-8") as f:
            f.write(line + "\n")
    print(line, flush=True)


def to_local(path):
    """POSIX wire path -> local filesystem path."""
    path = path.replace("\\", "/")
    if not path.startswith("/"):
        path = ARGS.home.rstrip("/") + "/" + path
    norm = os.path.normpath(path).replace("\\", "/")
    if WINDOWS:
        parts = norm.lstrip("/").split("/", 1)
        if len(parts[0]) == 1 and parts[0].isalpha():
            rest = parts[1] if len(parts) > 1 else ""
            return parts[0].upper() + ":\\" + rest.replace("/", "\\")
        return "C:\\" + norm.lstrip("/").replace("/", "\\")
    return norm


def to_wire(local):
    """Local filesystem path -> POSIX wire path."""
    if WINDOWS:
        local = os.path.abspath(local)
        drive, rest = os.path.splitdrive(local)
        rest = rest.replace("\\", "/")
        return "/" + drive[0].lower() + (rest if rest.startswith("/") else "/" + rest)
    return os.path.abspath(local)


def slow():
    if ARGS.delay:
        time.sleep(ARGS.delay)


def errno_result(e):
    return SFTPServer.convert_errno(e.errno)


class Handle(SFTPHandle):
    def stat(self):
        slow()
        try:
            return SFTPAttributes.from_stat(os.fstat(self.readfile.fileno()))
        except OSError as e:
            return errno_result(e)

    def chattr(self, attr):
        return SFTP_OK


class Sftp(SFTPServerInterface):
    def canonicalize(self, path):
        if path in ("", "."):
            return ARGS.home
        return to_wire(to_local(path))

    def list_folder(self, path):
        slow()
        local = to_local(path)
        try:
            out = []
            for name in os.listdir(local):
                attr = SFTPAttributes.from_stat(os.stat(os.path.join(local, name)))
                attr.filename = name
                out.append(attr)
            return out
        except OSError as e:
            return errno_result(e)

    def stat(self, path):
        slow()
        try:
            return SFTPAttributes.from_stat(os.stat(to_local(path)))
        except OSError as e:
            return errno_result(e)

    lstat = stat

    def open(self, path, flags, attr):
        slow()
        local = to_local(path)
        try:
            binflag = getattr(os, "O_BINARY", 0)
            fd = os.open(local, flags | binflag, 0o666)
        except OSError as e:
            return errno_result(e)
        if flags & os.O_CREAT and attr is not None:
            attr._flags &= ~attr.FLAG_PERMISSIONS
        if flags & os.O_WRONLY:
            mode = "ab" if flags & os.O_APPEND else "wb"
        elif flags & os.O_RDWR:
            mode = "a+b" if flags & os.O_APPEND else "r+b"
        else:
            mode = "rb"
        try:
            f = os.fdopen(fd, mode)
        except OSError as e:
            return errno_result(e)
        h = Handle(flags)
        h.filename = local
        h.readfile = f
        h.writefile = f
        return h

    def remove(self, path):
        slow()
        try:
            os.remove(to_local(path))
        except OSError as e:
            return errno_result(e)
        return SFTP_OK

    def rename(self, old, new):
        slow()
        if os.path.exists(to_local(new)):
            return SFTP_FAILURE
        try:
            os.rename(to_local(old), to_local(new))
        except OSError as e:
            return errno_result(e)
        return SFTP_OK

    def posix_rename(self, old, new):
        slow()
        try:
            os.replace(to_local(old), to_local(new))
        except OSError as e:
            return errno_result(e)
        return SFTP_OK

    def mkdir(self, path, attr):
        slow()
        try:
            os.mkdir(to_local(path))
        except OSError as e:
            return errno_result(e)
        return SFTP_OK

    def rmdir(self, path):
        slow()
        try:
            os.rmdir(to_local(path))
        except OSError as e:
            return errno_result(e)
        return SFTP_OK

    def chattr(self, path, attr):
        return SFTP_OK


def find_shell():
    if not WINDOWS:
        return shutil.which("bash") or "/bin/sh"
    for c in (
        r"C:\Program Files\Git\bin\bash.exe",
        r"C:\Program Files\Git\usr\bin\bash.exe",
    ):
        if os.path.exists(c):
            return c
    return shutil.which("bash")


class Server(paramiko.ServerInterface):
    def __init__(self):
        self.exec_event = threading.Event()
        self.command = None

    def get_allowed_auths(self, username):
        return "password"

    def check_auth_password(self, username, password):
        if username == ARGS.user and password == ARGS.password:
            log(f"AUTH_OK {username} {password}")
            return paramiko.AUTH_SUCCESSFUL
        log(f"AUTH_FAIL {username} {password}")
        return paramiko.AUTH_FAILED

    def check_channel_request(self, kind, chanid):
        if kind == "session":
            return paramiko.OPEN_SUCCEEDED
        return paramiko.OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED_OR_UNKNOWN_CHANNEL_TYPE

    def check_channel_exec_request(self, channel, command):
        cmd = command.decode("utf-8", "replace")
        log(f"EXEC {cmd}")
        threading.Thread(target=run_exec, args=(channel, cmd), daemon=True).start()
        return True

    def check_channel_pty_request(self, *a):
        return False


def run_exec(channel, cmd):
    status = 127
    try:
        env = dict(os.environ)
        # ci/bin holds an `unzip` for hosts without one (Git for Windows).
        bin_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "bin")
        if not shutil.which("unzip"):
            env["PATH"] = bin_dir + os.pathsep + env.get("PATH", "")
        if WINDOWS:
            env["MSYS_NO_PATHCONV"] = "1"
        proc = subprocess.run(
            [find_shell(), "-c", cmd],
            capture_output=True,
            env=env,
            timeout=300,
        )
        status = proc.returncode
        if proc.stdout:
            channel.sendall(proc.stdout)
        if proc.stderr:
            channel.sendall_stderr(proc.stderr)
            log("EXEC_STDERR " + proc.stderr.decode("utf-8", "replace").strip())
        log(f"EXEC_STATUS {status}")
    except Exception as e:  # report and fail the command
        log(f"EXEC_ERROR {e!r}")
    finally:
        try:
            channel.send_exit_status(status)
            channel.shutdown_write()
            channel.close()
        except Exception:
            pass


def handle(sock, host_key):
    t = paramiko.Transport(sock)
    t.add_server_key(host_key)
    # Group-exchange key exchange needs a moduli file the server side of
    # paramiko does not have on Windows. Real OpenSSH servers have one, and
    # every client also offers fixed-group or ECDH exchanges, so leave it out.
    opts = t.get_security_options()
    opts.kex = [k for k in opts.kex if "group-exchange" not in k]
    t.set_subsystem_handler("sftp", SFTPServer, Sftp)
    try:
        t.start_server(server=Server())
    except Exception as e:
        log(f"NEGOTIATION_FAILED {e!r}")
        return
    log(
        f"CLIENT {t.remote_version} "
        f"cipher={t.remote_cipher} mac={t.remote_mac} hostkey={t.host_key_type}"
    )
    while t.is_active():
        time.sleep(0.5)


def main():
    global ARGS
    p = argparse.ArgumentParser()
    p.add_argument("--port", type=int, default=2222)
    p.add_argument("--user", default="mcb")
    p.add_argument("--password", default="ci-password")
    p.add_argument("--home", required=True, help="wire path that '.' resolves to")
    p.add_argument("--log", required=True)
    p.add_argument("--delay", type=float, default=0.0)
    ARGS = p.parse_args()

    host_key = paramiko.RSAKey.generate(2048)
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", ARGS.port))
    srv.listen(20)
    log(f"LISTENING {ARGS.port} shell={find_shell()}")
    while True:
        client, _ = srv.accept()
        threading.Thread(target=handle, args=(client, host_key), daemon=True).start()


if __name__ == "__main__":
    sys.exit(main())
