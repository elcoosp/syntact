//! The `syntact playground` command seam (roadmap §9.1 row 10).
//!
//! Plan line pinned (§9.1 row 10): *"`syntact playground mylang.gir` —
//! local web UI"*. The command is the CLI consumer of the issue-038
//! HTTP parse service plus the §9.3 page: bind a listener, print the
//! ready banner, and serve the registry-backed routes (`GET /`, `GET
//! /packs`, `POST /parse`) through [`playground_server::Server`] until
//! the shutdown flag is set. Every policy decision (routes, packs, JSON
//! shape) stays in the pure [`playground_server::route`] function; this
//! module only binds, banners, and moves bytes — the same division the
//! server crate drew.

use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use playground_server::{Registry, Server};

/// The default bind address (loopback — a local web UI, not a daemon).
pub const DEFAULT_HOST: &str = "127.0.0.1";

/// The default bind port (`0` — the kernel picks a free port, the
/// banner reports the real one).
pub const DEFAULT_PORT: u16 = 0;

/// The default `Content-Length` bound (413 beyond) — the issue-038
/// bounded-request gate at CLI granularity.
pub const DEFAULT_MAX_REQUEST: usize = 64 * 1024;

/// How often the accept loop polls the shutdown flag (one shutdown
/// tick's worst-case latency).
pub const DEFAULT_POLL: Duration = Duration::from_millis(20);

/// Bind the playground listener.
///
/// # Errors
/// Propagates [`std::io::Error`] from [`TcpListener::bind`] (address in
/// use, permission denied, unresolvable host).
pub fn bind(host: &str, port: u16) -> std::io::Result<TcpListener> {
    let addr = (host, port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::other(format!("host `{host}` resolved to no address")))?;
    TcpListener::bind(addr)
}

/// Serve the reference registry on `listener` until `shutdown` is set.
///
/// The roster is the shared pack-registry seam (issue 046): every
/// shipped pack is reachable at `/parse`, and `GET /packs` lists them.
///
/// # Errors
/// Propagates accept errors other than `WouldBlock` (the server's
/// non-blocking accept loop).
pub fn serve(
    listener: &TcpListener,
    max_body: usize,
    shutdown: &Arc<AtomicBool>,
    poll: Duration,
) -> std::io::Result<()> {
    let server = Server {
        registry: Registry::reference(),
        max_body,
        shutdown: Arc::clone(shutdown),
        poll,
    };
    server.serve(listener)
}

/// The ready banner printed once the listener is bound: the address a
/// browser or `curl` points at, the served routes, and the pack count.
///
/// `json` switches to the machine-readable shape (the trace/pgo/bench
/// `--json` convention) — field order fixed, two-space indent.
#[must_use]
pub fn ready_banner(addr: SocketAddr, packs: usize, json: bool) -> String {
    if json {
        format!(
            "{{\n  \"ok\": true,\n  \"addr\": \"{addr}\",\n  \"packs\": {packs},\n  \"routes\": [\n    \"GET /\",\n    \"GET /packs\",\n    \"POST /parse\"\n  ]\n}}\n"
        )
    } else {
        format!(
            "playground: serving {packs} pack(s) at http://{addr} — GET / (the page), POST /parse {{pack, source}}, GET /packs (stop with Ctrl-C)\n"
        )
    }
}

/// Run the playground command: bind, banner, serve until shutdown.
/// Returns the process exit code (`USAGE` on bind failure, `OK` on a
/// graceful shutdown-flag exit).
#[must_use]
pub fn run(host: &str, port: u16, max_request: usize, json: bool) -> i32 {
    let listener = match bind(host, port) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("playground: cannot bind {host}:{port}: {err}");
            return super::USAGE;
        }
    };
    let addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("playground: cannot read the bound address: {err}");
            return super::USAGE;
        }
    };
    let packs = Registry::reference().len();
    print!("{}", ready_banner(addr, packs, json));
    let shutdown = Arc::new(AtomicBool::new(false));
    // Graceful shutdown without a signal-handler dependency: Ctrl-C
    // terminates the process (the OS closes the listener); the flag is
    // the in-process stop seam tests and embedders drive.
    match serve(&listener, max_request, &shutdown, DEFAULT_POLL) {
        Ok(()) => super::OK,
        Err(err) => {
            eprintln!("playground: accept loop failed: {err}");
            super::USAGE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::{DEFAULT_HOST, DEFAULT_MAX_REQUEST, DEFAULT_PORT, ready_banner};

    #[test]
    fn defaults_are_loopback_ephemeral_bounded() {
        assert_eq!(DEFAULT_HOST, "127.0.0.1");
        assert_eq!(DEFAULT_PORT, 0);
        assert_eq!(DEFAULT_MAX_REQUEST, 64 * 1024);
    }

    #[test]
    fn the_ready_banner_lists_every_served_route() {
        // The banner is the discovery surface: its route list must match
        // the router (`GET /` is the §9.3 page, `GET /packs` the roster,
        // `POST /parse` the parse service) in both shapes.
        let addr: SocketAddr = "127.0.0.1:9000".parse().expect("addr");
        let text = ready_banner(addr, 10, false);
        assert!(text.contains("GET / "), "page route in the banner: {text}");
        assert!(text.contains("GET /packs"), "roster route: {text}");
        assert!(text.contains("POST /parse"), "parse route: {text}");
        let json = ready_banner(addr, 10, true);
        assert!(json.contains("\"GET /\""), "page route in json: {json}");
        assert!(json.contains("\"GET /packs\""), "roster route: {json}");
        assert!(json.contains("\"POST /parse\""), "parse route: {json}");
    }
}
