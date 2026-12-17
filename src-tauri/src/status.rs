//! Server status: Bedrock (RakNet) ping, server.properties and process detection.

use crate::fs::ServerFs;
use serde::Serialize;
use std::collections::BTreeMap;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

const RAKNET_MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub motd: String,
    pub version: String,
    pub protocol: i64,
    pub players: i64,
    pub max_players: i64,
    pub level_name: String,
    pub gamemode: String,
    pub latency_ms: u64,
}

/// Send a RakNet unconnected ping and parse the pong's advertisement string.
pub fn ping(host: &str, port: u16, timeout: Duration) -> Result<PingResult, String> {
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("Could not resolve {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("Could not resolve {host}"))?;
    let bind = if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let sock = UdpSocket::bind(bind).map_err(|e| e.to_string())?;
    sock.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    // Connecting lets ICMP "port unreachable" surface immediately as a refusal.
    sock.connect(addr).map_err(|e| e.to_string())?;

    let start = Instant::now();
    let mut packet = Vec::with_capacity(33);
    packet.push(0x01);
    packet.extend_from_slice(&(start.elapsed().as_millis() as u64).to_be_bytes());
    packet.extend_from_slice(&RAKNET_MAGIC);
    packet.extend_from_slice(&0x4d43_424d_u64.to_be_bytes());
    sock.send(&packet).map_err(|e| e.to_string())?;

    let mut buf = [0u8; 2048];
    loop {
        let n = sock.recv(&mut buf).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => "Server not responding".to_string(),
            std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::ConnectionReset => "Connection refused".to_string(),
            _ => e.to_string(),
        })?;
        if n < 35 || buf[0] != 0x1c {
            if start.elapsed() > timeout {
                return Err("Server not responding".into());
            }
            continue;
        }
        let latency_ms = start.elapsed().as_millis() as u64;
        let len = u16::from_be_bytes([buf[33], buf[34]]) as usize;
        let text = String::from_utf8_lossy(&buf[35..(35 + len).min(n)]).into_owned();
        return Ok(parse_advertisement(&text, latency_ms));
    }
}

fn parse_advertisement(text: &str, latency_ms: u64) -> PingResult {
    // MCPE;motd;protocol;version;players;max;guid;level;gamemode;...
    let f: Vec<&str> = text.split(';').collect();
    let get = |i: usize| f.get(i).copied().unwrap_or("").to_string();
    let num = |i: usize| f.get(i).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    PingResult {
        motd: get(1),
        protocol: num(2),
        version: get(3),
        players: num(4),
        max_players: num(5),
        level_name: get(7),
        gamemode: get(8),
        latency_ms,
    }
}

pub fn read_properties(fs: &mut dyn ServerFs) -> BTreeMap<String, String> {
    let mut props = BTreeMap::new();
    let Ok(text) = fs.read_text("server.properties") else { return props };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            props.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    props
}

pub const EXECUTABLES: [&str; 3] = ["bedrock_server", "bedrock_server.exe", "bedrock-server"];

/// Is a bedrock_server process running on this machine?
pub fn local_process_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq bedrock_server.exe", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("bedrock_server.exe"))
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let pgrep = std::process::Command::new("pgrep").args(["-f", "bedrock_server"]).output();
        if let Ok(o) = pgrep {
            if o.status.success() && !o.stdout.is_empty() {
                return true;
            }
            if o.status.code() == Some(1) {
                return false;
            }
        }
        std::process::Command::new("ps")
            .arg("aux")
            .output()
            .map(|o| {
                let out = String::from_utf8_lossy(&o.stdout).into_owned();
                out.lines().any(|l| EXECUTABLES.iter().any(|e| l.contains(e)) && !l.contains("pgrep"))
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pong() {
        let p = parse_advertisement("MCPE;Dedicated Server;712;1.21.20;2;10;123;Bedrock level;Survival;1;19132;19133;", 4);
        assert_eq!(p.version, "1.21.20");
        assert_eq!(p.players, 2);
        assert_eq!(p.level_name, "Bedrock level");
    }
}
