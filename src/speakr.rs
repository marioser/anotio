//! The four calls this app makes to a Speakr server.

use crate::store::Pending;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum ApiError {
    /// The token is no longer valid: the user has to sign in again.
    SignedOut,
    /// Speakr refused this file. Sending it again gives the same answer.
    Rejected(String),
    /// No connection, or a passing server problem.
    Retry(String),
}

/// Why signing in failed: the field of the form it is about, and the text for the user.
pub type SignInError = (&'static str, String);

/// The system's TLS with the system's trusted roots: ureq's default is its own bundled list, which
/// refuses servers Windows and macOS trust, such as behind a company's TLS inspection.
pub(crate) fn tls_config() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .tls_config(tls_config())
        // The password and the token go only to the address the user typed.
        .max_redirects(0)
        .build()
        .into()
}

/// Accepts https anywhere, and plain http only inside the local network.
pub fn normalize_server(input: &str) -> Result<String, String> {
    let text = input.trim().trim_end_matches('/');
    let url = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let (scheme, rest) = url.split_once("://").unwrap_or_default();
    let host = rest.split(['/', ':']).next().unwrap_or("");
    let octets: Vec<u8> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    let local = host == "localhost"
        || matches!(octets[..], [10, _, _, _] | [127, _, _, _] | [192, 168, _, _] | [172, 16..=31, _, _]) && host.split('.').count() == 4;
    match scheme {
        _ if host.is_empty() || rest.contains('@') => Err("La dirección del servidor no es válida".into()),
        "https" => Ok(url),
        "http" if local => Ok(url),
        _ => Err("La dirección debe empezar por https://".into()),
    }
}

/// Exchanges the password for a token that can only upload.
pub fn login(server: &str, user: &str, password: &str) -> Result<String, SignInError> {
    let name = format!("Anotio ({})", std::env::consts::OS);
    let mut response = agent()
        .post(format!("{server}/api/v1/auth/login"))
        .send_json(json!({ "username": user, "password": password, "token_name": name, "scopes": ["upload"] }))
        .map_err(|e| ("server", format!("No hay conexión con el servidor: {e}")))?;
    let status = response.status().as_u16();
    let body: Value = response.body_mut().read_json().unwrap_or_default();
    match (status, body["token"].as_str()) {
        (201, Some(token)) => Ok(token.to_owned()),
        (401, _) => Err(("password", "El usuario o la contraseña no son correctos".into())),
        (429, _) => Err(("password", "Demasiados intentos. Espera un minuto".into())),
        (404, _) => Err(("server", "En esa dirección no hay un servidor de Speakr compatible".into())),
        _ => Err(("server", body["error"].as_str().map_or(format!("El servidor respondió {status}"), str::to_owned))),
    }
}

/// Checks a pasted token: it has to be valid and able to upload. The token is never shown or logged.
pub fn check_token(server: &str, token: &str) -> Result<(), SignInError> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(("token", "El token no es válido".into()));
    }
    let mut response = agent()
        .get(format!("{server}/api/v1/tokens/current"))
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|e| ("server", format!("No hay conexión con el servidor: {e}")))?;
    let status = response.status().as_u16();
    classify_token(status, &response.body_mut().read_json().unwrap_or_default())
}

fn classify_token(status: u16, body: &Value) -> Result<(), SignInError> {
    let denied = ("token", "El token no tiene permiso para subir grabaciones".to_owned());
    let not_speakr = ("server", "En esa dirección no hay un servidor de Speakr compatible".to_owned());
    match status {
        // Any web page answers 200: only an object is an answer from Speakr.
        200 if !body.is_object() => Err(not_speakr),
        200 if body["scopes"].is_null() || body["scopes"].as_array().is_some_and(|s| s.iter().any(|s| s == "upload")) => Ok(()),
        200 | 403 => Err(denied),
        401 => Err(("token", "El token no es válido o fue revocado".into())),
        404 => Err(not_speakr),
        429 => Err(("token", "Demasiados intentos. Espera un minuto".into())),
        _ => Err(("server", format!("El servidor respondió {status}"))),
    }
}

/// Best effort: the local token is deleted even without a connection.
pub fn logout(server: &str, token: &str) {
    let _ = agent().delete(format!("{server}/api/v1/tokens/current")).header("Authorization", format!("Bearer {token}")).call();
}

/// Sends the recording, reading it from disk as it goes. `report` gets the percentage sent.
pub fn upload(server: &str, token: &str, file: &Path, pending: &Pending, key: &str, report: impl FnMut(u8)) -> Result<(), ApiError> {
    let unreadable = |e: std::io::Error| ApiError::Rejected(format!("No se pudo leer el audio: {e}"));
    let audio = File::open(file).map_err(unreadable)?;
    let length = audio.metadata().map_err(unreadable)?.len();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let boundary = format!("----anotio{key}");
    let mut fields = vec![("title", pending.title.as_str()), ("meeting_date", &pending.meeting_date), ("idempotency_key", key), ("language", pending.language.code())];
    if !pending.notes.is_empty() {
        fields.push(("notes", &pending.notes));
    }
    let (body, total) = multipart(&boundary, &fields, &name, audio, length);
    let mut body = Counted { inner: body, sent: 0, total, percent: None, report };
    let mut response = agent()
        .post(format!("{server}/api/v1/recordings/upload"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .header("Content-Length", total.to_string())
        .send(ureq::SendBody::from_reader(&mut body))
        .map_err(|e| ApiError::Retry(format!("Sin conexión con el servidor: {e}")))?;
    let status = response.status().as_u16();
    let detail = response.body_mut().read_json::<Value>().ok().and_then(|b| b["error"].as_str().map(str::to_owned));
    classify(status, detail)
}

/// Counts what has been read and reports each new percentage.
struct Counted<R, F> {
    inner: R,
    sent: u64,
    total: u64,
    percent: Option<u8>,
    report: F,
}

impl<R: Read, F: FnMut(u8)> Read for Counted<R, F> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.sent += read as u64;
        let percent = (self.sent * 100 / self.total.max(1)).min(100) as u8;
        if self.percent != Some(percent) {
            self.percent = Some(percent);
            (self.report)(percent);
        }
        Ok(read)
    }
}

fn classify(status: u16, detail: Option<String>) -> Result<(), ApiError> {
    let text = detail.unwrap_or_else(|| format!("El servidor respondió {status}"));
    match status {
        200..=202 => Ok(()),
        401 => Err(ApiError::SignedOut),
        400 | 403 | 413 | 415 | 422 => Err(ApiError::Rejected(text)),
        _ => Err(ApiError::Retry(text)),
    }
}

/// The form as a stream, with its exact length.
fn multipart(boundary: &str, fields: &[(&str, &str)], file_name: &str, file: impl Read, length: u64) -> (impl Read, u64) {
    let mut head = String::new();
    for (name, value) in fields {
        head += &format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
    }
    head += &format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: audio/mpeg\r\n\r\n");
    let tail = format!("\r\n--{boundary}--\r\n");
    let total = head.len() as u64 + length + tail.len() as u64;
    (Cursor::new(head).chain(file.take(length)).chain(Cursor::new(tail)), total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Language;

    #[test]
    fn https_trusts_the_system_roots_and_still_verifies() {
        let agent = agent();
        let tls = agent.config().tls_config();
        assert!(matches!(tls.root_certs(), ureq::tls::RootCerts::PlatformVerifier), "{:?}", tls.root_certs());
        assert!(!tls.disable_verification());
    }

    #[test]
    fn plain_http_only_in_the_local_network() {
        assert_eq!(normalize_server(" speakr.example.com/ ").unwrap(), "https://speakr.example.com");
        assert!(normalize_server("http://192.168.1.20:8899").is_ok());
        assert!(normalize_server("http://localhost:3400").is_ok());
        for bad in ["http://speakr.example.com", "http://10.evil.com", "http://10.0.0.1.evil.com", "https://user@evil.com", "ftp://x", ""] {
            assert!(normalize_server(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_passing_problems_are_retried() {
        assert_eq!(classify(202, None), Ok(()));
        assert_eq!(classify(401, None), Err(ApiError::SignedOut));
        assert!(matches!(classify(413, None), Err(ApiError::Rejected(_))));
        assert!(matches!(classify(502, None), Err(ApiError::Retry(_))));
        assert!(matches!(classify(429, None), Err(ApiError::Retry(_))));
    }

    #[test]
    fn multipart_stream_has_every_field_the_exact_bytes_and_the_exact_length() {
        let (mut body, length) = multipart("B", &[("title", "Reunión")], "a.mp3", &b"\x00\xff"[..], 2);
        let mut bytes = Vec::new();
        body.read_to_end(&mut bytes).unwrap();
        let expected: &[u8] = b"--B\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nReuni\xc3\xb3n\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.mp3\"\r\nContent-Type: audio/mpeg\r\n\r\n\x00\xff\r\n--B--\r\n";
        assert_eq!(bytes, expected);
        assert_eq!(length, expected.len() as u64);
    }

    #[test]
    fn a_token_is_valid_only_when_it_can_upload() {
        assert!(classify_token(200, &json!({ "scopes": null })).is_ok());
        assert!(classify_token(200, &json!({ "scopes": ["read", "upload"] })).is_ok());
        let field = |status, body| classify_token(status, &body).unwrap_err().0;
        assert_eq!(field(200, json!({ "scopes": ["read"] })), "token");
        assert_eq!(field(200, Value::Null), "server");
        assert_eq!(field(401, Value::Null), "token");
        assert_eq!(field(403, Value::Null), "token");
        assert_eq!(field(404, Value::Null), "server");
        assert_eq!(field(502, Value::Null), "server");
        assert_eq!(check_token("http://127.0.0.1:1", "a b\n").unwrap_err().0, "token");
        assert_eq!(check_token("http://127.0.0.1:1", "abc").unwrap_err().0, "server");
    }

    /// A one-request server on this computer: it answers 202 and returns what it received.
    fn serve_once() -> (String, std::thread::JoinHandle<(String, Vec<u8>)>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut head).unwrap() > 0);
            }
            let length = head.to_lowercase().split("content-length:").nth(1).and_then(|v| v.split("\r\n").next()?.trim().parse().ok()).unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            reader.get_mut().write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            (head, body)
        });
        (address, thread)
    }

    #[test]
    fn an_upload_is_streamed_with_its_length_notes_language_and_progress() {
        let file = std::env::temp_dir().join(format!("anotio-upload-{}.mp3", std::process::id()));
        std::fs::write(&file, vec![7u8; 300_000]).unwrap();
        for (notes, sent) in [("Acuerdos", true), ("", false)] {
            let (server, received) = serve_once();
            let pending = Pending { title: "t".into(), meeting_date: "d".into(), notes: notes.into(), language: Language::Auto, rejected: None };
            let mut progress = Vec::new();
            assert_eq!(upload(&server, "secret", &file, &pending, "k", |p| progress.push(p)), Ok(()));
            let (head, body) = received.join().unwrap();
            assert!(!head.to_lowercase().contains("chunked"));
            let text = String::from_utf8_lossy(&body);
            assert!(text.contains("name=\"language\"\r\n\r\nauto\r\n"));
            assert_eq!(text.contains("name=\"notes\"\r\n\r\nAcuerdos\r\n"), sent);
            assert!(body.len() > 300_000 && text.ends_with("\r\n------anotiok--\r\n"));
            assert_eq!(progress.last(), Some(&100));
            assert!(progress.windows(2).all(|w| w[0] < w[1]));
        }
        std::fs::remove_file(file).unwrap();
    }
}
