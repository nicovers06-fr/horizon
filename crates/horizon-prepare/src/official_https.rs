//! Blocking rustls transport for the checked acquisition worker. No sign-in,
//! cookies, executable loading, or implicit fallback to another host.

use crate::official_inputs::{InputProgress, OfficialInputs};
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

/// Download to an existing app-private staging directory only after the
/// launcher has approved acquisition. Do not call from a UI/render thread.
pub fn acquire(
    trusted_lock: &[u8],
    manifest_hash: &str,
    root: &Path,
    cancelled: impl Fn() -> bool,
    report: impl FnMut(InputProgress),
) -> io::Result<InputProgress> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build();
    OfficialInputs::acquire(
        trusted_lock,
        manifest_hash,
        root,
        |url| response(&agent, url),
        cancelled,
        report,
    )
}

fn response(agent: &ureq::Agent, url: &str) -> io::Result<Box<dyn Read>> {
    // OfficialInputs constructs these URLs from trusted pins; keeping the
    // policy at the transport too prevents ever reusing the agent on HTTP.
    if !official_url(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported official download origin",
        ));
    }
    let response = agent
        .get(url)
        .set("Accept-Encoding", "identity")
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(status, _) => status_error(status),
            ureq::Error::Transport(error) => {
                let kind = match error.kind() {
                    ureq::ErrorKind::Dns => io::ErrorKind::NotFound,
                    ureq::ErrorKind::ConnectionFailed => io::ErrorKind::ConnectionRefused,
                    _ => io::ErrorKind::Other,
                };
                io::Error::new(kind, "could not read official HTTPS download")
            }
        })?;
    if response.status() != 200 {
        return Err(status_error(response.status()));
    }
    Ok(response.into_reader())
}

fn official_url(url: &str) -> bool {
    [
        "piston-meta.mojang.com",
        "piston-data.mojang.com",
        "libraries.minecraft.net",
        "resources.download.minecraft.net",
    ]
    .iter()
    .any(|host| {
        url.strip_prefix("https://")
            .and_then(|url| url.strip_prefix(host))
            .and_then(|url| url.strip_prefix('/'))
            .is_some_and(|path| {
                !path.is_empty()
                    && path
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/._-+~".contains(&b))
            })
    })
}

fn status_error(status: u16) -> io::Error {
    let kind = match status {
        401 | 403 => io::ErrorKind::PermissionDenied,
        404 => io::ErrorKind::NotFound,
        _ => io::ErrorKind::Other,
    };
    io::Error::new(kind, format!("official download returned HTTP {status}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_https_origins_are_allowed() {
        assert!(official_url("https://piston-meta.mojang.com/index.json"));
        for url in [
            "http://piston-meta.mojang.com/index.json",
            "https://piston-meta.mojang.com.evil.example/index.json",
            "https://piston-meta.mojang.com@evil.example/index.json",
            "https://piston-meta.mojang.com:443/index.json",
            "https://piston-meta.mojang.com/index.json?ticket=abc",
            "https://piston-meta.mojang.com/index.json#foo",
            "https://piston-meta.mojang.com/index.json\x00",
        ] {
            assert!(!official_url(url));
        }
    }
}
