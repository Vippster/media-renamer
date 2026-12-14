// HTTP for the lookups and the updater: every request names Media Renamer and its version, and none can
// hang for ever (a lookup that never answered used to leave Match and Rename disabled until a restart).
use std::sync::LazyLock;
use std::time::Duration;

/// "MediaRenamer/2.1.0", always the version in Cargo.toml.
pub const USER_AGENT: &str = concat!("MediaRenamer/", env!("CARGO_PKG_VERSION"));

/// A whole database lookup (connect, ask, read the answer) gets this long.
pub const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);

/// `total` caps a whole request; `per_read` caps each wait for more data (for big downloads, where a total
/// would cut off a slow but working connection).
pub fn agent(total: Option<Duration>, per_read: Option<Duration>) -> ureq::Agent {
    builder(total, per_read).build().into()
}

/// The same settings, for callers that add more (the updater only allows https).
pub fn builder(total: Option<Duration>, per_read: Option<Duration>) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .user_agent(USER_AGENT)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(total)
        .timeout_per_read(per_read)
}

/// Shared by every TVmaze, TheMovieDB and TheTVDB request.
pub static LOOKUPS: LazyLock<ureq::Agent> = LazyLock::new(|| agent(Some(LOOKUP_TIMEOUT), None));

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    #[test]
    fn user_agent_has_the_crate_version() {
        assert_eq!(USER_AGENT, format!("MediaRenamer/{}", env!("CARGO_PKG_VERSION")));
    }

    /// A server that takes the request and then says nothing: the request must give up, not wait for ever.
    #[test]
    fn silent_server_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            std::thread::sleep(Duration::from_secs(3));
            drop(s);
        });
        let t = Instant::now();
        let res = agent(Some(Duration::from_millis(500)), None).get(&format!("http://{addr}/")).call();
        assert!(res.is_err(), "a silent server must not count as an answer");
        assert!(t.elapsed() < Duration::from_secs(2), "took {:?}", t.elapsed());
        server.join().unwrap();
    }

    /// The User-Agent really goes out on the wire.
    #[test]
    fn sends_user_agent() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 1024];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").unwrap();
            String::from_utf8_lossy(&req).to_string()
        });
        let mut resp = LOOKUPS.get(&format!("http://{addr}/")).call().unwrap();
        assert_eq!(resp.body_mut().read_to_string().unwrap(), "ok");
        let req = server.join().unwrap().to_lowercase();
        assert!(req.contains(&format!("user-agent: {}", USER_AGENT.to_lowercase())), "{req}");
    }
}
