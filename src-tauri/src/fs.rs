//! Server file access: one interface over a local folder or an SFTP server.
//! All paths passed in are server-relative and use `/` separators.

use crate::error::{AppError, AppResult};
use ssh2::{OpenFlags, OpenType, RenameFlags, Session, Sftp};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Folders with more files than this are zipped and extracted remotely over SFTP.
pub const SFTP_ARCHIVE_THRESHOLD: usize = 15;

#[derive(Debug, Clone)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

pub enum TransferEvent {
    Log(String),
    Progress { label: String, current: u64, total: u64 },
}

pub type Events<'a> = &'a dyn Fn(TransferEvent);

pub trait ServerFs: Send {
    fn exists(&mut self, rel: &str) -> bool;
    fn is_dir(&mut self, rel: &str) -> bool;
    fn list(&mut self, rel: &str) -> AppResult<Vec<DirEntry>>;
    fn read(&mut self, rel: &str) -> AppResult<Vec<u8>>;
    fn write(&mut self, rel: &str, data: &[u8]) -> AppResult<()>;
    fn mkdirs(&mut self, rel: &str) -> AppResult<()>;
    fn delete_tree(&mut self, rel: &str) -> AppResult<()>;
    fn upload_dir(&mut self, local: &Path, rel: &str, ev: Events) -> AppResult<()>;
    /// Absolute local path (local mode only).
    fn local_path(&self, rel: &str) -> Option<PathBuf>;
    /// Absolute path as shown to the user.
    fn display_path(&self, rel: &str) -> String;

    fn read_text(&mut self, rel: &str) -> AppResult<String> {
        let bytes = self.read(rel)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    fn read_json(&mut self, rel: &str) -> AppResult<serde_json::Value> {
        Ok(crate::json::parse_lenient(&self.read_text(rel)?)?)
    }
    fn write_json(&mut self, rel: &str, value: &serde_json::Value) -> AppResult<()> {
        let text = serde_json::to_string_pretty(value)?;
        self.write(rel, text.as_bytes())
    }
}

/// Join relative path parts with `/`.
pub fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim_matches('/'))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// Normalize a relative path and refuse anything that escapes the server root.
pub fn normalize(rel: &str) -> AppResult<String> {
    let cleaned = rel.replace('\\', "/");
    let mut parts = Vec::new();
    for part in cleaned.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(AppError::new("invalid_path", format!("Refusing path outside the server: {rel}"))),
            p => parts.push(p),
        }
    }
    Ok(parts.join("/"))
}

pub fn count_files(dir: &Path, stop_after: Option<usize>) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                count += 1;
                if stop_after.is_some_and(|s| count > s) {
                    return count;
                }
            }
        }
    }
    count
}

/// All files under `dir` as (absolute path, relative `/` path).
pub fn walk_files(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let p = e.path();
            if p.is_dir() {
                stack.push((p, rel));
            } else {
                out.push((p, rel));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

// ---------------------------------------------------------------- local ----

pub struct LocalFs {
    root: PathBuf,
}

impl LocalFs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    fn abs(&self, rel: &str) -> AppResult<PathBuf> {
        let rel = normalize(rel)?;
        let mut p = self.root.clone();
        for part in rel.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        Ok(p)
    }
}

impl ServerFs for LocalFs {
    fn exists(&mut self, rel: &str) -> bool {
        self.abs(rel).map(|p| p.exists()).unwrap_or(false)
    }
    fn is_dir(&mut self, rel: &str) -> bool {
        self.abs(rel).map(|p| p.is_dir()).unwrap_or(false)
    }
    fn list(&mut self, rel: &str) -> AppResult<Vec<DirEntry>> {
        let base = normalize(rel)?;
        let mut out = Vec::new();
        for e in std::fs::read_dir(self.abs(rel)?)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            out.push(DirEntry {
                path: join(&[&base, &name]),
                is_dir: e.path().is_dir(),
                name,
            });
        }
        Ok(out)
    }
    fn read(&mut self, rel: &str) -> AppResult<Vec<u8>> {
        Ok(std::fs::read(self.abs(rel)?)?)
    }
    fn write(&mut self, rel: &str, data: &[u8]) -> AppResult<()> {
        let path = self.abs(rel)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write-then-rename so a crash never leaves a half-written world file.
        let tmp = path.with_extension("mcbtmp");
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
    fn mkdirs(&mut self, rel: &str) -> AppResult<()> {
        Ok(std::fs::create_dir_all(self.abs(rel)?)?)
    }
    fn delete_tree(&mut self, rel: &str) -> AppResult<()> {
        let rel = normalize(rel)?;
        if rel.is_empty() {
            return Err(AppError::new("invalid_path", "Refusing to delete the server root."));
        }
        let path = self.abs(&rel)?;
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }
    fn upload_dir(&mut self, local: &Path, rel: &str, ev: Events) -> AppResult<()> {
        let dest = self.abs(rel)?;
        let files = walk_files(local);
        let total = files.len() as u64;
        ev(TransferEvent::Log(format!("Copying {total} files locally")));
        for (i, (src, relf)) in files.iter().enumerate() {
            let target = relf.split('/').fold(dest.clone(), |p, s| p.join(s));
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(src, &target)?;
            ev(TransferEvent::Progress { label: "Copying files".into(), current: i as u64 + 1, total });
        }
        std::fs::create_dir_all(&dest)?;
        Ok(())
    }
    fn local_path(&self, rel: &str) -> Option<PathBuf> {
        self.abs(rel).ok()
    }
    fn display_path(&self, rel: &str) -> String {
        self.abs(rel).map(|p| p.display().to_string()).unwrap_or_default()
    }
}

// ----------------------------------------------------------------- sftp ----

#[derive(Debug, Clone)]
pub struct SftpSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub key_file: String,
    pub remote_path: String,
    pub timeout_secs: u64,
}

struct Conn {
    session: Session,
    sftp: Sftp,
}

pub struct SftpFs {
    settings: SftpSettings,
    conn: Option<Conn>,
    exec_available: Option<bool>,
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn connect(s: &SftpSettings) -> AppResult<Conn> {
    if s.host.trim().is_empty() {
        return Err(AppError::new("sftp", "SFTP host is required."));
    }
    if s.username.trim().is_empty() {
        return Err(AppError::new("sftp", "SFTP username is required."));
    }
    let timeout = Duration::from_secs(s.timeout_secs.clamp(3, 60));
    let addr = (s.host.trim(), s.port)
        .to_socket_addrs()
        .map_err(|e| AppError::new("sftp", format!("Could not resolve {}: {e}", s.host)))?
        .next()
        .ok_or_else(|| AppError::new("sftp", format!("Could not resolve {}", s.host)))?;
    let tcp = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| AppError::new("sftp", format!("Could not reach {}:{} ({e})", s.host, s.port)))?;
    let mut session = Session::new()?;
    session.set_tcp_stream(tcp);
    session.set_timeout(timeout.as_millis() as u32);
    session.handshake().map_err(|e| AppError::new("sftp", format!("SSH handshake failed: {}", e.message())))?;

    let user = s.username.trim();
    let password = (!s.password.is_empty()).then_some(s.password.as_str());

    // Same order as 1.x (paramiko): explicit key, agent, default keys, password.
    let mut keys: Vec<PathBuf> = Vec::new();
    if !s.key_file.trim().is_empty() {
        keys.push(PathBuf::from(s.key_file.trim()));
    }
    if let Some(home) = dirs::home_dir() {
        for k in ["id_ed25519", "id_ecdsa", "id_rsa"] {
            let p = home.join(".ssh").join(k);
            if p.exists() {
                keys.push(p);
            }
        }
    }
    if let Some(first) = keys.first().cloned() {
        if !session.authenticated() {
            let _ = session.userauth_pubkey_file(user, None, &first, None);
        }
        if !session.authenticated() && password.is_some() {
            let _ = session.userauth_pubkey_file(user, None, &first, password);
        }
    }
    if !session.authenticated() {
        let _ = session.userauth_agent(user);
    }
    for k in keys.iter().skip(1) {
        if session.authenticated() {
            break;
        }
        let _ = session.userauth_pubkey_file(user, None, k, None);
    }
    if !session.authenticated() {
        if let Some(pw) = password {
            let _ = session.userauth_password(user, pw);
        }
    }
    if !session.authenticated() {
        return Err(AppError::new(
            "sftp_auth",
            "Authentication failed. Check the username, password or private key.",
        ));
    }

    // Long remote operations (unzip, rm -rf) need more room than the connect timeout.
    session.set_timeout(180_000);
    let sftp = session.sftp()?;
    let root = remote_root(&s.remote_path);
    let stat = sftp
        .stat(Path::new(&root))
        .map_err(|_| AppError::new("sftp", format!("Remote path {root} does not exist.")))?;
    if !stat.is_dir() {
        return Err(AppError::new("sftp", "Remote path exists but is not a directory."));
    }
    Ok(Conn { session, sftp })
}

fn remote_root(p: &str) -> String {
    let t = p.trim();
    if t.is_empty() { "/".into() } else { t.to_string() }
}

/// Test a connection without keeping it open.
pub fn test_sftp(s: &SftpSettings) -> AppResult<()> {
    if s.remote_path.trim().is_empty() {
        return Err(AppError::new("sftp", "Remote server path is required."));
    }
    connect(s).map(|_| ())
}

impl SftpFs {
    pub fn new(settings: SftpSettings) -> Self {
        Self { settings, conn: None, exec_available: None }
    }

    fn abs(&self, rel: &str) -> AppResult<String> {
        let rel = normalize(rel)?;
        let root = remote_root(&self.settings.remote_path);
        Ok(if rel.is_empty() {
            root
        } else if root == "/" {
            format!("/{rel}")
        } else {
            format!("{}/{}", root.trim_end_matches('/'), rel)
        })
    }

    fn conn(&mut self) -> AppResult<&Conn> {
        if self.conn.is_none() {
            self.conn = Some(connect(&self.settings)?);
        }
        Ok(self.conn.as_ref().expect("connected"))
    }

    /// Run an SFTP operation, reconnecting once if the session dropped.
    fn op<T, E: Into<AppError>>(&mut self, f: impl Fn(&Sftp) -> Result<T, E>) -> AppResult<T> {
        match f(&self.conn()?.sftp).map_err(Into::into) {
            Ok(v) => Ok(v),
            Err(e) if e.code == "sftp_session" || e.code == "io" => {
                self.conn = None;
                f(&self.conn()?.sftp).map_err(Into::into)
            }
            Err(e) => Err(e),
        }
    }

    fn exec(&mut self, cmd: &str) -> AppResult<i32> {
        match self.exec_once(cmd) {
            Err(e) if e.code == "sftp_session" || e.code == "io" => {
                self.conn = None;
                self.exec_once(cmd)
            }
            r => r,
        }
    }

    fn exec_once(&mut self, cmd: &str) -> AppResult<i32> {
        let session = self.conn()?.session.clone();
        let mut ch = session.channel_session()?;
        ch.exec(cmd)?;
        let mut sink = String::new();
        let _ = ch.read_to_string(&mut sink);
        let _ = ch.stderr().read_to_string(&mut sink);
        ch.wait_close()?;
        Ok(ch.exit_status()?)
    }

    fn can_exec(&mut self) -> bool {
        if let Some(v) = self.exec_available {
            return v;
        }
        let v = self.exec("command -v unzip >/dev/null 2>&1 && command -v rm >/dev/null 2>&1").map(|c| c == 0).unwrap_or(false);
        self.exec_available = Some(v);
        v
    }

    fn delete_recursive(&mut self, abs: &str) -> AppResult<()> {
        let entries = self.op(|s| s.readdir(Path::new(abs)))?;
        for (p, stat) in entries {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name == "." || name == ".." {
                continue;
            }
            let child = format!("{}/{}", abs.trim_end_matches('/'), name);
            if stat.is_dir() {
                self.delete_recursive(&child)?;
            } else {
                self.op(|s| s.unlink(Path::new(&child)))?;
            }
        }
        self.op(|s| s.rmdir(Path::new(abs)))
    }

    fn upload_file(&mut self, local: &Path, abs: &str, label: &str, ev: Events) -> AppResult<()> {
        let size = std::fs::metadata(local)?.len();
        let mut attempt = 0;
        loop {
            // Only resume a partial file this call wrote itself; anything already at
            // `abs` before the first attempt may be stale and is overwritten.
            match self.upload_file_once(local, abs, size, attempt > 0, label, ev) {
                Ok(()) => return Ok(()),
                Err(e) if attempt < 3 => {
                    attempt += 1;
                    ev(TransferEvent::Log(format!("Upload interrupted ({e}); reconnecting, attempt {attempt}/3")));
                    self.conn = None;
                    std::thread::sleep(Duration::from_millis(800));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Upload a file, resuming from whatever part already reached the server.
    fn upload_file_once(
        &mut self,
        local: &Path,
        abs: &str,
        size: u64,
        resume: bool,
        label: &str,
        ev: Events,
    ) -> AppResult<()> {
        let remote_size =
            if resume { self.op(|s| s.stat(Path::new(abs))).ok().and_then(|st| st.size).unwrap_or(0) } else { 0 };
        let start = if remote_size <= size { remote_size } else { 0 };
        if start == size && size > 0 {
            ev(TransferEvent::Progress { label: label.into(), current: size, total: size });
            return Ok(());
        }
        let flags = if start > 0 { OpenFlags::WRITE } else { OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::TRUNCATE };
        let mut remote = self.op(|s| s.open_mode(Path::new(abs), flags, 0o644, OpenType::File))?;
        let mut file = std::fs::File::open(local)?;
        if start > 0 {
            file.seek(SeekFrom::Start(start))?;
            remote.seek(SeekFrom::Start(start))?;
        }
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = start;
        let mut last = Instant::now();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            remote.write_all(&buf[..n])?;
            done += n as u64;
            if last.elapsed() > Duration::from_millis(120) {
                ev(TransferEvent::Progress { label: label.into(), current: done, total: size.max(1) });
                last = Instant::now();
            }
        }
        ev(TransferEvent::Progress { label: label.into(), current: size, total: size.max(1) });
        Ok(())
    }

    fn upload_direct(&mut self, local: &Path, rel: &str, ev: Events) -> AppResult<()> {
        let files = walk_files(local);
        let total = files.len() as u64;
        ev(TransferEvent::Log(format!("Uploading {total} files individually over SFTP")));
        self.mkdirs(rel)?;
        let mut made: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (i, (src, relf)) in files.iter().enumerate() {
            let target_rel = join(&[rel, relf]);
            if let Some((parent, _)) = target_rel.rsplit_once('/') {
                if made.insert(parent.to_string()) {
                    self.mkdirs(parent)?;
                }
            }
            let abs = self.abs(&target_rel)?;
            self.upload_file(src, &abs, "Uploading", &|_| {})?;
            ev(TransferEvent::Progress { label: "Uploading files".into(), current: i as u64 + 1, total });
        }
        Ok(())
    }

    fn upload_archive(&mut self, local: &Path, rel: &str, ev: Events) -> AppResult<bool> {
        let (parent_rel, folder) = match rel.rsplit_once('/') {
            Some((p, f)) => (p.to_string(), f.to_string()),
            None => (String::new(), rel.to_string()),
        };
        let tmp = tempfile::Builder::new().prefix("mcb_upload_").suffix(".zip").tempfile()?;
        ev(TransferEvent::Progress { label: "Compressing".into(), current: 0, total: 1 });
        crate::importer::zip_dir(local, tmp.path(), &folder)?;
        ev(TransferEvent::Progress { label: "Compressing".into(), current: 1, total: 1 });
        ev(TransferEvent::Log("Compressed pack for a single upload".into()));

        self.mkdirs(&parent_rel)?;
        let archive_name = format!(".mcb_{folder}.zip");
        let archive_abs = self.abs(&join(&[&parent_rel, &archive_name]))?;
        self.upload_file(tmp.path(), &archive_abs, "Uploading archive", ev)?;
        ev(TransferEvent::Log("Archive uploaded; extracting on the server".into()));

        let parent_abs = self.abs(&parent_rel)?;
        let cmd = format!(
            "cd {} && rm -rf -- {} && unzip -oq {} ; status=$?; rm -f -- {}; exit $status",
            shell_quote(&parent_abs),
            shell_quote(&folder),
            shell_quote(&archive_name),
            shell_quote(&archive_name)
        );
        let ok = self.exec(&cmd).map(|c| c == 0).unwrap_or(false);
        let _ = self.op(|s| s.unlink(Path::new(&archive_abs)));
        Ok(ok && self.exists(&join(&[rel, "manifest.json"])))
    }
}

impl ServerFs for SftpFs {
    fn exists(&mut self, rel: &str) -> bool {
        let Ok(abs) = self.abs(rel) else { return false };
        self.op(|s| s.stat(Path::new(&abs))).is_ok()
    }
    fn is_dir(&mut self, rel: &str) -> bool {
        let Ok(abs) = self.abs(rel) else { return false };
        self.op(|s| s.stat(Path::new(&abs))).map(|st| st.is_dir()).unwrap_or(false)
    }
    fn list(&mut self, rel: &str) -> AppResult<Vec<DirEntry>> {
        let base = normalize(rel)?;
        let abs = self.abs(rel)?;
        let entries = self.op(|s| s.readdir(Path::new(&abs)))?;
        Ok(entries
            .into_iter()
            .filter_map(|(p, st)| {
                let name = p.file_name()?.to_string_lossy().into_owned();
                if name == "." || name == ".." {
                    return None;
                }
                Some(DirEntry { path: join(&[&base, &name]), is_dir: st.is_dir(), name })
            })
            .collect())
    }
    fn read(&mut self, rel: &str) -> AppResult<Vec<u8>> {
        let abs = self.abs(rel)?;
        self.op(|s| -> AppResult<Vec<u8>> {
            let mut f = s.open(Path::new(&abs))?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            Ok(buf)
        })
    }
    fn write(&mut self, rel: &str, data: &[u8]) -> AppResult<()> {
        let rel = normalize(rel)?;
        if let Some((parent, _)) = rel.rsplit_once('/') {
            self.mkdirs(parent)?;
        }
        let abs = self.abs(&rel)?;
        let tmp = format!("{abs}.mcbtmp");
        self.op(|s| -> AppResult<()> {
            let mut f = s.create(Path::new(&tmp))?;
            f.write_all(data)?;
            Ok(())
        })?;
        // Write-then-rename like the local backend, so a dropped connection never
        // leaves a half-written world file. SFTP v3 servers refuse to rename over
        // an existing file, so fall back to unlink + rename, then a direct write.
        let flags = Some(RenameFlags::OVERWRITE | RenameFlags::ATOMIC | RenameFlags::NATIVE);
        if self.op(|s| s.rename(Path::new(&tmp), Path::new(&abs), flags)).is_ok() {
            return Ok(());
        }
        let _ = self.op(|s| s.unlink(Path::new(&abs)));
        if self.op(|s| s.rename(Path::new(&tmp), Path::new(&abs), None)).is_ok() {
            return Ok(());
        }
        let _ = self.op(|s| s.unlink(Path::new(&tmp)));
        self.op(|s| -> AppResult<()> {
            let mut f = s.create(Path::new(&abs))?;
            f.write_all(data)?;
            Ok(())
        })
    }
    fn mkdirs(&mut self, rel: &str) -> AppResult<()> {
        let rel = normalize(rel)?;
        let mut current = String::new();
        for part in rel.split('/').filter(|p| !p.is_empty()) {
            current = join(&[&current, part]);
            if !self.is_dir(&current) {
                let abs = self.abs(&current)?;
                if let Err(e) = self.op(|s| s.mkdir(Path::new(&abs), 0o755)) {
                    if !self.is_dir(&current) {
                        return Err(e);
                    }
                }
            }
        }
        Ok(())
    }
    fn delete_tree(&mut self, rel: &str) -> AppResult<()> {
        let rel = normalize(rel)?;
        if rel.is_empty() {
            return Err(AppError::new("invalid_path", "Refusing to delete the server root."));
        }
        let abs = self.abs(&rel)?;
        if !self.exists(&rel) {
            return Ok(());
        }
        if self.can_exec() {
            let _ = self.exec(&format!("rm -rf -- {}", shell_quote(&abs)));
            if !self.exists(&rel) {
                return Ok(());
            }
        }
        if self.is_dir(&rel) {
            self.delete_recursive(&abs)
        } else {
            self.op(|s| s.unlink(Path::new(&abs)))
        }
    }
    fn upload_dir(&mut self, local: &Path, rel: &str, ev: Events) -> AppResult<()> {
        let rel = normalize(rel)?;
        let count = count_files(local, Some(SFTP_ARCHIVE_THRESHOLD));
        if count > SFTP_ARCHIVE_THRESHOLD && self.can_exec() {
            ev(TransferEvent::Log(format!(
                "Pack has more than {SFTP_ARCHIVE_THRESHOLD} files; uploading as one archive"
            )));
            match self.upload_archive(local, &rel, ev) {
                Ok(true) => {
                    ev(TransferEvent::Log("Remote extraction complete".into()));
                    return Ok(());
                }
                Ok(false) => ev(TransferEvent::Log("Remote extraction unavailable; falling back to per-file upload".into())),
                Err(e) => ev(TransferEvent::Log(format!("Archive upload failed ({e}); falling back to per-file upload"))),
            }
            if self.exists(&rel) {
                self.delete_tree(&rel)?;
            }
        }
        self.upload_direct(local, &rel, ev)
    }
    fn local_path(&self, _rel: &str) -> Option<PathBuf> {
        None
    }
    fn display_path(&self, rel: &str) -> String {
        self.abs(rel).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_blocks_escape() {
        assert_eq!(normalize("a//b/./c").unwrap(), "a/b/c");
        assert!(normalize("a/../../etc").is_err());
        assert_eq!(join(&["", "worlds", "/x/"]), "worlds/x");
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn local_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut fs = LocalFs::new(dir.path());
        fs.write("worlds/w/world_behavior_packs.json", b"[]").unwrap();
        assert!(fs.is_dir("worlds/w"));
        assert_eq!(fs.list("worlds").unwrap()[0].name, "w");
        fs.delete_tree("worlds").unwrap();
        assert!(!fs.exists("worlds"));
        assert!(fs.delete_tree("").is_err());
    }

    /// Runs against a real SSH server. Set MCB_SFTP_TEST=host:port:user:password:/abs/root
    /// and run `cargo test -- --ignored sftp_roundtrip`.
    #[test]
    #[ignore]
    fn sftp_roundtrip() {
        let spec = std::env::var("MCB_SFTP_TEST").expect("MCB_SFTP_TEST not set");
        let parts: Vec<&str> = spec.splitn(5, ':').collect();
        let settings = SftpSettings {
            host: parts[0].into(),
            port: parts[1].parse().unwrap(),
            username: parts[2].into(),
            password: parts[3].into(),
            key_file: String::new(),
            remote_path: parts[4].into(),
            timeout_secs: 10,
        };
        test_sftp(&settings).unwrap();
        let mut fs = SftpFs::new(settings);

        // Writes create parents and replace existing files.
        fs.write("worlds/w/world_behavior_packs.json", b"[1]").unwrap();
        fs.write("worlds/w/world_behavior_packs.json", b"[]").unwrap();
        assert_eq!(fs.read_text("worlds/w/world_behavior_packs.json").unwrap(), "[]");
        assert!(!fs.exists("worlds/w/world_behavior_packs.json.mcbtmp"));

        // A large pack goes up as one archive and is unzipped remotely.
        let src = tempfile::tempdir().unwrap();
        std::fs::write(src.path().join("manifest.json"), b"{}").unwrap();
        for i in 0..(SFTP_ARCHIVE_THRESHOLD + 5) {
            let d = src.path().join("textures").join(format!("d{}", i % 3));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(format!("f{i}.txt")), vec![b'x'; 70_000 + i]).unwrap();
        }
        let logs = std::sync::Mutex::new(Vec::new());
        let ev = |e: TransferEvent| {
            if let TransferEvent::Log(l) = e {
                logs.lock().unwrap().push(l)
            }
        };
        fs.upload_dir(src.path(), "behavior_packs/big", &ev).unwrap();
        assert!(logs.lock().unwrap().iter().any(|l| l.contains("Remote extraction complete")), "{:?}", logs.lock());
        assert_eq!(fs.read("behavior_packs/big/textures/d1/f4.txt").unwrap().len(), 70_004);
        assert!(!fs.exists("behavior_packs/.mcb_big.zip"));

        // A stale partial file from an earlier run must not be "resumed".
        fs.write("behavior_packs/small/manifest.json", b"OLD").unwrap();
        let small = tempfile::tempdir().unwrap();
        std::fs::write(small.path().join("manifest.json"), b"NEW CONTENT").unwrap();
        fs.upload_dir(small.path(), "behavior_packs/small", &|_| {}).unwrap();
        assert_eq!(fs.read_text("behavior_packs/small/manifest.json").unwrap(), "NEW CONTENT");

        // Reconnects after the session is dropped.
        fs.conn = None;
        assert!(fs.is_dir("behavior_packs/big"));

        fs.delete_tree("behavior_packs").unwrap();
        fs.delete_tree("worlds").unwrap();
        assert!(!fs.exists("behavior_packs"));
        assert!(fs.delete_tree("").is_err());
    }
}
