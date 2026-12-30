//! Asks GitHub once a day whether there is a newer version. It only tells: nothing is downloaded.

use crate::store::{self, Settings};
use serde_json::Value;
use std::fmt;
use std::time::{Duration, SystemTime};

/// Owner and name of the GitHub repository that publishes the releases.
const REPOSITORY: &str = "marioser/anotio";

/// GitHub allows 125 000 characters of notes per release, and ten releases are asked for.
const LIMIT: u64 = 2 * 1024 * 1024;

const DAY: Duration = Duration::from_secs(86_400);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u64; 3]);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|p| p.parse().ok());
        let version = Self([parts.next()??, parts.next()??, parts.next()??]);
        // Writing it back rejects anything extra: a fourth part, a sign, a leading zero.
        (version.to_string() == text).then_some(version)
    }

    /// Where the user downloads it. Never an address taken from the answer.
    pub fn page(self) -> String {
        format!("https://github.com/{REPOSITORY}/releases/tag/v{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// The highest published version above the current one. Not /releases/latest: it skips pre-releases.
fn newest(releases: &Value, current: Version) -> Option<Version> {
    releases.as_array()?.iter()
        .filter(|release| release["draft"] == false)
        .filter_map(|release| Version::parse(release["tag_name"].as_str()?.strip_prefix('v')?))
        .max()
        .filter(|found| *found > current)
}

/// None also for no connection, a refusal or an answer that makes no sense: the next day asks again.
fn check(releases: &str, https_only: bool, current: Version) -> Option<Version> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(https_only)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(concat!("Anotio/", env!("CARGO_PKG_VERSION")))
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into();
    let mut response = agent.get(releases).call().ok()?;
    newest(&response.body_mut().with_config().limit(LIMIT).read_json().ok()?, current)
}

/// The version to tell about with a notice: each one once, and never over something else.
pub fn to_announce(newer: Option<Version>, settings: &Settings, busy: bool) -> Option<Version> {
    newer.filter(|version| settings.update_notice && !busy && settings.announced != Some(version.to_string()))
}

/// Asks a minute after the start and then once a day, while the setting is on.
pub fn start(notify: impl Fn(Version) + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        let current = Version::parse(env!("CARGO_PKG_VERSION"));
        let releases = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=10");
        loop {
            let asked = SystemTime::now();
            if store::load_settings().update_notice {
                if let Some(found) = current.and_then(|current| check(&releases, true, current)) {
                    notify(found);
                }
            }
            // By the calendar: a sleep does not count the hours the computer was suspended.
            while asked.elapsed().is_ok_and(|since| since < DAY) {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    /// The shape GitHub answers with, cut down to what matters here.
    const SAMPLE: &str = r#"[
      {"tag_name":"v2.0.0","draft":true,"prerelease":false},
      {"tag_name":"nightly","draft":false,"prerelease":false},
      {"tag_name":"v0.9.0","draft":false,"prerelease":false,"html_url":"https://evil.example/v9"},
      {"tag_name":"v0.10.0","draft":false,"prerelease":true,"html_url":"https://evil.example/v10"},
      {"tag_name":"v3.0.0-rc1","draft":false,"prerelease":true},
      {"tag_name":"4.0.0","draft":false},
      {"draft":false}
    ]"#;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// A one-request server on this computer: it gives `answer` and returns the request it got.
    fn serve_once(answer: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let thread = std::thread::spawn(move || {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).is_ok_and(|read| read > 0) {}
            let _ = reader.get_mut().write_all(answer.as_bytes());
            head
        });
        (address, thread)
    }

    fn answer(status: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    #[test]
    fn versions_are_three_numbers_compared_as_numbers() {
        assert!(version("0.10.0") > version("0.9.0"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("0.10.2").to_string(), "0.10.2");
        for bad in ["", "1.2", "1.2.3.4", "v1.2.3", "1.2.x", "01.2.3", "+1.2.3", "1.2.3-rc1", " 1.2.3"] {
            assert!(Version::parse(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn the_newest_published_release_counts_pre_releases_and_not_drafts() {
        let releases = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(newest(&releases, version("0.2.0")), Some(version("0.10.0")));
        assert_eq!(newest(&releases, version("0.10.0")), None);
        assert_eq!(newest(&releases, version("1.0.0")), None);
        assert_eq!(newest(&serde_json::json!([]), version("0.2.0")), None);
        assert_eq!(newest(&serde_json::json!({"message":"Not Found"}), version("0.2.0")), None);
    }

    #[test]
    fn the_download_address_is_built_from_the_version() {
        assert_eq!(version("0.3.0").page(), "https://github.com/marioser/anotio/releases/tag/v0.3.0");
    }

    #[test]
    fn a_version_is_announced_once_and_never_over_something_else() {
        let (newer, mut settings) = (Some(version("0.3.0")), Settings::default());
        assert_eq!(to_announce(None, &settings, false), None);
        assert_eq!(to_announce(newer, &settings, true), None);
        assert_eq!(to_announce(newer, &settings, false), newer);
        settings.announced = Some("0.3.0".into());
        assert_eq!(to_announce(newer, &settings, false), None);
        assert_eq!(to_announce(Some(version("0.4.0")), &settings, false), Some(version("0.4.0")));
        settings.update_notice = false;
        assert_eq!(to_announce(Some(version("0.4.0")), &settings, false), None);
    }

    #[test]
    fn the_question_carries_only_the_version_and_any_failure_is_silent() {
        let ask = |reply: String| {
            let (address, received) = serve_once(reply);
            let found = check(&format!("http://{address}/releases"), false, version("0.2.0"));
            (found, received.join().unwrap().to_lowercase())
        };
        let (found, head) = ask(answer("200 OK", SAMPLE));
        assert_eq!(found, Some(version("0.10.0")));
        assert!(head.contains(&format!("user-agent: anotio/{}\r\n", env!("CARGO_PKG_VERSION"))), "{head}");
        assert!(!head.contains("authorization") && !head.contains("cookie"));

        assert_eq!(ask(answer("404 Not Found", r#"{"message":"Not Found"}"#)).0, None);
        assert_eq!(ask(answer("500 Internal Server Error", "")).0, None);
        assert_eq!(ask(answer("200 OK", "not json")).0, None);
        let huge = format!("[{{\"tag_name\":\"v9.0.0\",\"draft\":false,\"body\":\"{}\"}}]", "x".repeat(LIMIT as usize));
        assert_eq!(ask(answer("200 OK", &huge)).0, None);
    }

    #[test]
    fn only_https_is_asked() {
        // Plain http is refused before connecting, and a broken TLS answer ends quietly.
        assert_eq!(check("http://127.0.0.1:1/", true, version("0.2.0")), None);
        let (address, _received) = serve_once("not tls\r\n\r\n".into());
        assert_eq!(check(&format!("https://{address}/"), true, version("0.2.0")), None);
    }
}
