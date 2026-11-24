//! `hearth healthcheck`: asks the running server for `/healthz` and exits 0 if it answers 200.
//! The Docker image is built from `scratch`, with no curl or wget, so its HEALTHCHECK runs the
//! binary itself, every 30 seconds.
//!
//! `main` runs this before anything else: no async runtime, argument parser or HTTP client,
//! only a plain socket, so each check runs as little of the binary as it can.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(5);

pub fn run() -> Result<(), String> {
    // Only HEARTH_BIND, the same way Config reads it: the check needs nothing else.
    let bind = std::env::var("HEARTH_BIND")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "0.0.0.0:7575".into());
    let addr = target(&bind)?;

    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT)
        .map_err(|e| format!("{addr} didn't answer: {e}"))?;
    stream.set_read_timeout(Some(TIMEOUT)).ok();
    stream.set_write_timeout(Some(TIMEOUT)).ok();
    stream
        .write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|e| format!("request to {addr} failed: {e}"))?;

    // The answer is short ("ok", or "database: <error>"), so read it whole, up to a limit.
    let mut reply = Vec::new();
    stream
        .take(4096)
        .read_to_end(&mut reply)
        .map_err(|e| format!("no answer from {addr}: {e}"))?;
    let reply = String::from_utf8_lossy(&reply);
    let status_line = reply.lines().next().unwrap_or("");
    if status_line.split_whitespace().nth(1) == Some("200") {
        return Ok(());
    }
    let body = reply.split_once("\r\n\r\n").map_or("", |(_, b)| b.trim());
    Err(format!("{addr} answered {status_line:?}: {body}"))
}

/// Where to reach a server listening on `bind` from the same machine: 0.0.0.0 and :: mean
/// every address, so ask the loopback one.
fn target(bind: &str) -> Result<SocketAddr, String> {
    let mut addr = bind
        .to_socket_addrs()
        .map_err(|e| format!("HEARTH_BIND `{bind}` isn't an address: {e}"))?
        .next()
        .ok_or_else(|| format!("HEARTH_BIND `{bind}` isn't an address"))?;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        });
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn asks_the_loopback_address() {
        assert_eq!(
            target("0.0.0.0:7575").unwrap().to_string(),
            "127.0.0.1:7575"
        );
        assert_eq!(target("[::]:8080").unwrap().to_string(), "[::1]:8080");
        assert_eq!(
            target("127.0.0.1:7577").unwrap().to_string(),
            "127.0.0.1:7577"
        );
        assert_eq!(
            target("192.168.1.5:80").unwrap().to_string(),
            "192.168.1.5:80"
        );
    }
}
