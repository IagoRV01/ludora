//! Client for the Source 2 "VConsole" socket (the one vconsole2.exe uses), which CS2 and
//! other Source 2 games open on 127.0.0.1:29000 when started with `-tools`.
//! Packets: 12-byte header {type[4], version u32 BE, length u16 BE (whole packet), handle u16 BE}.
//! We send CMND packets and read PRNT packets (console output). Local only.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 29000;

pub struct VConsole {
    s: TcpStream,
    buf: Vec<u8>,
    /// set when the game closed the socket
    pub closed: bool,
}

impl VConsole {
    pub fn connect(port: u16, timeout: Duration) -> std::io::Result<VConsole> {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        let s = TcpStream::connect_timeout(&addr, timeout)?;
        s.set_nodelay(true).ok();
        Ok(VConsole { s, buf: Vec::new(), closed: false })
    }

    pub fn send(&mut self, cmd: &str) -> std::io::Result<()> {
        let mut p: Vec<u8> = b"CMND".to_vec();
        p.extend_from_slice(&[0x00, 0xD4, 0x00, 0x00, 0, 0, 0x00, 0x00]);
        p.extend_from_slice(cmd.as_bytes());
        p.push(0);
        let len = p.len().min(u16::MAX as usize) as u16;
        p[8] = (len >> 8) as u8;
        p[9] = (len & 0xff) as u8;
        self.s.write_all(&p)
    }

    /// Read console lines (PRNT packets) for up to `wait`, returning early `quiet` after the last packet.
    pub fn read_lines(&mut self, wait: Duration, quiet: Duration) -> Vec<String> {
        let mut lines = Vec::new();
        let t0 = Instant::now();
        let mut last = Instant::now();
        let mut tmp = [0u8; 65536];
        while t0.elapsed() < wait && (lines.is_empty() || last.elapsed() < quiet) {
            self.s.set_read_timeout(Some(Duration::from_millis(60))).ok();
            match self.s.read(&mut tmp) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(n) => {
                    self.buf.extend_from_slice(&tmp[..n]);
                    last = Instant::now();
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => {
                    self.closed = true;
                    break;
                }
            }
            while self.buf.len() >= 12 {
                let len = u16::from_be_bytes([self.buf[8], self.buf[9]]) as usize;
                if len < 12 {
                    self.buf.clear();
                    break;
                }
                if self.buf.len() < len {
                    break;
                }
                let pkt: Vec<u8> = self.buf.drain(..len).collect();
                if &pkt[0..4] == b"PRNT" && pkt.len() > 12 + 28 {
                    let body = &pkt[12 + 28..];
                    let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
                    let text = String::from_utf8_lossy(&body[..end]).to_string();
                    for l in text.lines() {
                        let l = l.trim_end();
                        if !l.is_empty() {
                            lines.push(l.to_string());
                        }
                    }
                }
            }
        }
        lines
    }

    /// Drop whatever output is already queued (the game sends a backlog on connect).
    pub fn drain(&mut self) {
        let _ = self.read_lines(Duration::from_millis(400), Duration::from_millis(150));
    }
}

/// One-shot: connect, send each command, return the output that followed.
pub fn run(port: u16, commands: &[String], wait_ms: u64) -> Result<Vec<String>, String> {
    let mut c = VConsole::connect(port, Duration::from_millis(800)).map_err(|e| {
        format!("no game console on 127.0.0.1:{port} ({e}). Start the game in tools mode (CS2: -tools), e.g. launch_game app=730 mode=direct args=\"-tools -insecure\"")
    })?;
    c.drain();
    for cmd in commands {
        c.send(cmd).map_err(|e| e.to_string())?;
    }
    Ok(c.read_lines(Duration::from_millis(wait_ms.max(200)), Duration::from_millis(350)))
}
