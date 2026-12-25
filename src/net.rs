//! The only place that talks to the internet, and only when the user browses wallpapers.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Every host we may contact, also after redirects.
const HOSTS: &[&str] = &[
    "wallhaven.cc",
    "th.wallhaven.cc",
    "w.wallhaven.cc",
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    Offline,
    /// The service asks us to slow down.
    Busy,
    TooLarge,
    /// Not https, or a host that is not on the list.
    Refused,
    Server,
    Disk,
}

static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    let tls =
        TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0) // followed below, where the host is checked again
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        // No limit for the whole: a big film may take long, as long as something arrives.
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .user_agent(concat!("UMTDesk/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
});

pub fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // Exact names only, so user info, ports and backslashes never match.
    HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host))
}

fn status_error(status: u16) -> Option<NetError> {
    match status {
        200 => None,
        429 => Some(NetError::Busy),
        _ => Some(NetError::Server),
    }
}

/// `time` is for everything, including reading the answer.
fn open(url: &str, time: Option<Duration>) -> Result<impl Read + use<>, NetError> {
    let mut url = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if !allowed(&url) {
            return Err(NetError::Refused);
        }
        let response =
            AGENT.get(&url).config().timeout_global(time).build().call().map_err(|_| NetError::Offline)?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            let next = response.headers().get("location").and_then(|v| v.to_str().ok());
            url = next.ok_or(NetError::Server)?.to_owned();
            continue;
        }
        return match status_error(status) {
            Some(e) => Err(e),
            None => Ok(response.into_body().into_reader()),
        };
    }
    Err(NetError::Server)
}

pub fn get(url: &str, limit: u64) -> Result<Vec<u8>, NetError> {
    read_limited(open(url, Some(Duration::from_secs(60)))?, limit)
}

/// `sha256` in lower-case hex, when the content is known in advance.
pub fn download(url: &str, dest: &Path, limit: u64, sha256: Option<&str>) -> Result<(), NetError> {
    save(open(url, None)?, dest, limit, sha256)
}

fn read_limited(from: impl Read, limit: u64) -> Result<Vec<u8>, NetError> {
    let mut bytes = Vec::new();
    from.take(limit + 1).read_to_end(&mut bytes).map_err(|_| NetError::Offline)?;
    if bytes.len() as u64 > limit { Err(NetError::TooLarge) } else { Ok(bytes) }
}

/// Writes to a sibling `.part` file, so that `dest` is always complete.
fn save(from: impl Read, dest: &Path, limit: u64, sha256: Option<&str>) -> Result<(), NetError> {
    let part = dest.with_extension("part");
    let result = write_part(from, &part, limit)
        .and_then(|()| verify(&part, sha256))
        .and_then(|()| fs::rename(&part, dest).map_err(|_| NetError::Disk));
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn verify(file: &Path, sha256: Option<&str>) -> Result<(), NetError> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let Some(expected) = sha256 else { return Ok(()) };
    let content = fs::read(file).map_err(|_| NetError::Disk)?;
    let mut hash = [0; 32];
    // SAFETY: a built-in algorithm handle and buffers that outlive the call.
    let done = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &content, &mut hash) };
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    if done.is_ok() && hex == expected { Ok(()) } else { Err(NetError::Refused) }
}

/// Whether a download is so slow that it only blocks others.
fn too_slow(bytes: u64, time: Duration) -> bool {
    time > Duration::from_secs(60) && bytes < time.as_secs() * 10_000
}

fn write_part(from: impl Read, part: &Path, limit: u64) -> Result<(), NetError> {
    let mut file = File::create(part).map_err(|_| NetError::Disk)?;
    let mut from = from.take(limit + 1);
    let mut buffer = vec![0; 64 * 1024];
    let (mut total, start) = (0, Instant::now());
    loop {
        let n = match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(NetError::Offline),
        };
        total += n as u64;
        if too_slow(total, start.elapsed()) {
            return Err(NetError::Offline);
        }
        if total > limit {
            return Err(NetError::TooLarge);
        }
        file.write_all(&buffer[..n]).map_err(|_| NetError::Disk)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_on_known_hosts_is_allowed() {
        assert!(allowed("https://wallhaven.cc/api/v1/search?q=a"));
        assert!(allowed("https://W.wallhaven.cc/full/x.jpg"));
        for bad in [
            "http://wallhaven.cc/",
            "https://wallhaven.cc.evil.com/",
            "https://evil.com/wallhaven.cc",
            "https://wallhaven.cc@evil.com/",
            "https://evil.com\\@wallhaven.cc/",
            "https://wallhaven.cc:8443/",
            "file:///C:/x",
            "https://",
            "",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn statuses_become_clear_errors() {
        assert_eq!(status_error(200), None);
        assert_eq!(status_error(429), Some(NetError::Busy));
        assert_eq!(status_error(404), Some(NetError::Server));
        assert_eq!(status_error(503), Some(NetError::Server));
    }

    #[test]
    fn a_trickle_is_given_up_but_a_slow_line_is_not() {
        let after = |seconds, bytes| too_slow(bytes, Duration::from_secs(seconds));
        assert!(!after(20, 1), "a slow start is fine");
        assert!(after(90, 90));
        assert!(!after(3600, 3600 * 20_000), "150 kbit/s for an hour");
    }

    #[test]
    fn limits_are_exact() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), b"12345");
        assert_eq!(read_limited(&b"123456"[..], 5), Err(NetError::TooLarge));
    }

    #[test]
    fn failed_downloads_leave_nothing_behind() {
        struct Broken(bool);
        impl Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if std::mem::replace(&mut self.0, true) {
                    return Err(io::ErrorKind::ConnectionReset.into());
                }
                buf[0] = 1;
                Ok(1)
            }
        }
        let dir = std::env::temp_dir().join(format!("umt-net-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("a.jpg");
        assert_eq!(save(Broken(false), &dest, 100, None), Err(NetError::Offline));
        assert_eq!(save(&b"too long"[..], &dest, 3, None), Err(NetError::TooLarge));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        save(&b"ok"[..], &dest, 100, None).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"ok");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_changed_file_is_not_kept() {
        let dir = std::env::temp_dir().join(format!("umt-sha-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (good, bad) = (dir.join("good.mp4"), dir.join("bad.mp4"));
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(save(&b"abc"[..], &good, 10, Some(sum)), Ok(()));
        assert_eq!(save(&b"abd"[..], &bad, 10, Some(sum)), Err(NetError::Refused));
        assert!(good.exists() && !bad.exists() && !bad.with_extension("part").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
