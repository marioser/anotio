//! Settings, the sign-in token, the recordings waiting to be uploaded and the local copies.

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const STAMP: &str = "%Y-%m-%d_%H-%M-%S";

const WEEK: Duration = Duration::from_secs(7 * 86_400);

/// How the access was obtained: a pasted token belongs to the user and is never revoked from here.
#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    #[default]
    Password,
    Token,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum BarPosition {
    #[default]
    Top,
    Bottom,
    Free,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Es,
    En,
    Auto,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Language::Es => "es",
            Language::En => "en",
            Language::Auto => "auto",
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum KeepCopy {
    #[default]
    Delete,
    Week,
    Always,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub server: String,
    pub user: String,
    pub auth: Auth,
    /// Device id of the microphone. None follows the system default.
    pub mic: Option<String>,
    pub system_audio: bool,
    pub warn_silence: bool,
    pub shortcut: String,
    pub show_bar: bool,
    pub bar_position: BarPosition,
    pub language: Language,
    pub keep_copy: KeepCopy,
    pub propose_title: bool,
    /// Where the bar was left when its position is free.
    pub bar_at: Option<(f64, f64)>,
    pub update_notice: bool,
    /// The newer version the user was already told about.
    pub announced: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server: String::new(),
            user: String::new(),
            auth: Auth::default(),
            mic: None,
            system_audio: true,
            warn_silence: true,
            shortcut: crate::shortcut::DEFAULT.into(),
            show_bar: true,
            bar_position: BarPosition::default(),
            language: Language::default(),
            keep_copy: KeepCopy::default(),
            propose_title: true,
            bar_at: None,
            update_notice: true,
            announced: None,
        }
    }
}

impl Settings {
    /// The settings setup starts from: with no server saved, the one in the installer's file. Never stored from here.
    pub fn suggesting(&self, installer: &Path) -> Self {
        let mut shown = self.clone();
        if shown.server.is_empty() {
            shown.server = preset_server(installer).unwrap_or_default();
        }
        shown
    }

    pub fn load_from(file: &Path) -> Self {
        fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// The settings with one of the keys the page may change. None when the key or the value is not valid.
    pub fn with(&self, key: &str, value: Value) -> Option<Self> {
        const KEYS: [&str; 9] = ["mic", "systemAudio", "warnSilence", "showBar", "barPosition", "language", "keepCopy", "proposeTitle", "updateNotice"];
        let mut all = serde_json::to_value(self).ok()?;
        if !KEYS.contains(&key) {
            return None;
        }
        all[key] = value;
        serde_json::from_value(all).ok()
    }
}

/// A finished recording. It lives next to its MP3 until Speakr has accepted it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Pending {
    pub title: String,
    pub meeting_date: String,
    /// Speakr refused it. It is kept on disk and not sent again.
    #[serde(default)]
    pub rejected: Option<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub language: Language,
}

/// The anotio.ini an installer may write next to the .exe, or into the Resources of the Mac app.
pub fn installer_file() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let folder = exe.parent().unwrap_or(Path::new(""));
    let folder = if cfg!(target_os = "macos") { folder.with_file_name("Resources") } else { folder.to_owned() };
    folder.join("anotio.ini")
}

/// Installed by the company's IT, which also delivers the new versions.
pub fn managed(file: &Path) -> bool {
    installer_value(file, "managed").is_some_and(|value| value == "1")
}

/// `server` of the installer's file, when it is a valid address.
fn preset_server(file: &Path) -> Option<String> {
    crate::speakr::normalize_server(&installer_value(file, "server")?).ok()
}

/// A value of the `[Anotio]` section. Windows may write the file as UTF-16.
fn installer_value(file: &Path, wanted: &str) -> Option<String> {
    let bytes = fs::read(file).ok()?;
    let text = match bytes.strip_prefix(&[0xff, 0xfe]) {
        Some(wide) => String::from_utf16_lossy(&wide.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    };
    let mut ours = false;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            ours = line.eq_ignore_ascii_case("[anotio]");
        } else if let Some((key, value)) = line.split_once('=') {
            if ours && key.trim().eq_ignore_ascii_case(wanted) {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

pub enum Instance {
    /// The only one using the data folder, for as long as the file stays open. A crash releases it.
    Only(#[expect(dead_code, reason = "held only to keep the lock")] fs::File),
    Second,
    /// The lock could not be made: run, but leave alone what another process may be writing.
    Unknown,
}

impl Instance {
    pub fn take(dir: &Path) -> Self {
        let Ok(file) = fs::File::options().write(true).create(true).truncate(false).open(dir.join("instance.lock")) else { return Self::Unknown };
        match file.try_lock() {
            Ok(()) => Self::Only(file),
            Err(fs::TryLockError::WouldBlock) => Self::Second,
            Err(fs::TryLockError::Error(_)) => Self::Unknown,
        }
    }

    /// Audio without its data is a leftover of a crash only when nobody else can be recording it.
    pub fn recover(&self, dir: &Path, language: Language) {
        if let Self::Only(_) = self {
            recover(dir, language);
        }
    }
}

pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Application Support"))
    };
    let dir = base.unwrap_or_else(std::env::temp_dir).join("Anotio");
    let _ = fs::create_dir_all(dir.join("grabaciones"));
    dir
}

pub fn recordings_dir() -> PathBuf {
    data_dir().join("grabaciones")
}

/// Audio the user asked to keep after it was uploaded.
pub fn copies_dir() -> PathBuf {
    data_dir().join("copias")
}

pub fn new_recording(now: DateTime<Local>) -> PathBuf {
    recording_in(&recordings_dir(), now)
}

fn recording_in(dir: &Path, now: DateTime<Local>) -> PathBuf {
    dir.join(format!("{}.mp3", now.format(STAMP)))
}

pub fn default_title(when: DateTime<Local>) -> String {
    format!("Reunión {}", when.format("%d/%m/%Y %H:%M"))
}

/// The start of a recording, read back from its file name.
pub fn started_at(file: &Path) -> Option<DateTime<Local>> {
    let naive = NaiveDateTime::parse_from_str(file.file_stem()?.to_str()?, STAMP).ok()?;
    Local.from_local_datetime(&naive).earliest()
}

/// The notes as Speakr receives them: what the user wrote, then the moments marked while recording.
pub fn notes_with_marks(notes: &str, marks: &[u64]) -> String {
    let notes = notes.trim();
    if marks.is_empty() {
        return notes.to_owned();
    }
    let times: Vec<String> = marks.iter().map(|s| format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)).collect();
    let line = format!("Momentos marcados: {}", times.join(", "));
    if notes.is_empty() { line } else { format!("{notes}\n\n{line}") }
}

pub fn save_pending(audio: &Path, title: &str, notes: &str, language: Language) -> std::io::Result<()> {
    let when = started_at(audio).unwrap_or_else(Local::now);
    let title = match title.trim() {
        "" => default_title(when),
        text => text.chars().take(200).collect(),
    };
    write_pending(audio, &Pending { title, meeting_date: when.to_rfc3339(), rejected: None, notes: notes.to_owned(), language })
}

/// A half-written file would lose the settings or leave a recording that is never uploaded.
fn write_whole(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = file.with_extension("part");
    fs::write(&part, bytes)?;
    fs::rename(part, file)
}

pub fn write_pending(audio: &Path, pending: &Pending) -> std::io::Result<()> {
    write_whole(&audio.with_extension("json"), &serde_json::to_vec(pending)?)
}

/// Speakr has the recording: delete the audio, or keep it among the copies under a readable name.
pub fn uploaded(audio: &Path, title: &str, keep: KeepCopy, copies: &Path) {
    if keep == KeepCopy::Delete {
        return remove(audio);
    }
    let _ = fs::create_dir_all(copies);
    let copy = copies.join(copy_name(audio, title));
    if fs::rename(audio, &copy).is_ok() {
        // The week counts from today, not from a recording that waited days for a connection.
        let _ = fs::File::options().write(true).open(&copy).and_then(|f| f.set_modified(SystemTime::now()));
    }
    // If the move failed the audio stays; `recover` queues it again and Speakr knows it by its key.
    let _ = fs::remove_file(audio.with_extension("json"));
}

/// The start stamp and the title, without what Windows or macOS refuse in a file name.
fn copy_name(audio: &Path, title: &str) -> String {
    let stamp = audio.file_stem().unwrap_or_default().to_string_lossy();
    let mut name = String::new();
    for c in title.chars() {
        if name.len() + c.len_utf8() > 150 {
            break;
        }
        name.push(if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c });
    }
    match name.trim_matches([' ', '.']) {
        "" => format!("{stamp}.mp3"),
        name => format!("{stamp} {name}.mp3"),
    }
}

/// Deletes the copies older than a week that this app put there: their name starts with a recording stamp.
pub fn prune_copies(copies: &Path, now: SystemTime) {
    for file in audio_files(copies) {
        let ours = file.file_name().and_then(|n| n.to_str()).is_some_and(|name| {
            name.get(..19).is_some_and(|stamp| NaiveDateTime::parse_from_str(stamp, STAMP).is_ok()) && matches!(name.as_bytes().get(19), Some(b' ' | b'.'))
        });
        let old = fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > WEEK));
        if ours && old {
            let _ = fs::remove_file(file);
        }
    }
}

pub fn remove(audio: &Path) {
    let _ = fs::remove_file(audio);
    let _ = fs::remove_file(audio.with_extension("json"));
}

fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mp3")).collect();
    files.sort();
    files
}

/// Recordings ready to upload, oldest first.
pub fn queue(dir: &Path) -> Vec<(PathBuf, Pending)> {
    audio_files(dir).into_iter()
        .filter_map(|p| Some((p.clone(), serde_json::from_slice(&fs::read(p.with_extension("json")).ok()?).ok()?)))
        .collect()
}

/// How many recordings wait to be uploaded and how many Speakr refused.
pub fn counts(dir: &Path) -> (usize, usize) {
    let all = queue(dir);
    let refused = all.iter().filter(|(_, p)| p.rejected.is_some()).count();
    (all.len() - refused, refused)
}

/// A crash or a power cut leaves audio without its data. Give it the default title so it is uploaded too.
fn recover(dir: &Path, language: Language) {
    for audio in audio_files(dir) {
        if audio.with_extension("json").exists() {
            continue;
        }
        if fs::metadata(&audio).map_or(0, |m| m.len()) == 0 {
            remove(&audio);
        } else {
            let _ = save_pending(&audio, "", "", language);
        }
    }
}

pub fn load_settings() -> Settings {
    Settings::load_from(&data_dir().join("ajustes.json"))
}

pub fn save_settings(settings: &Settings) -> std::io::Result<()> {
    write_whole(&data_dir().join("ajustes.json"), &serde_json::to_vec(settings)?)
}

fn entry() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new("io.github.marioser.anotio", "speakr")
}

pub fn token() -> Option<String> {
    entry().ok()?.get_password().ok()
}

pub fn save_token(token: &str) -> Result<(), String> {
    entry().and_then(|e| e.set_password(token)).map_err(|e| format!("No se pudo guardar el acceso en el llavero: {e}"))
}

pub fn delete_token() {
    let _ = entry().and_then(|e| e.delete_credential());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_title_is_the_day_and_time_the_recording_started() {
        let when = Local.with_ymd_and_hms(2026, 12, 29, 23, 5, 0).unwrap();
        assert_eq!(default_title(when), "Reunión 29/12/2026 23:05");
        assert_eq!(started_at(&recording_in(Path::new("x"), when)), Some(when));
    }

    #[test]
    fn audio_left_by_a_crash_is_queued_with_the_default_title() {
        let dir = std::env::temp_dir().join(format!("anotio-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("2026-12-29_23-05-00.mp3"), b"x").unwrap();
        fs::write(dir.join("2026-12-29_23-06-00.mp3"), b"").unwrap();
        recover(&dir, Language::Es);
        let found = queue(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.title, "Reunión 29/12/2026 23:05");
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("anotio-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_settings_file_with_only_server_and_user_loads_with_the_defaults() {
        let dir = scratch("settings");
        fs::write(dir.join("ajustes.json"), br#"{"server":"https://s.example","user":"ana"}"#).unwrap();
        let settings = Settings::load_from(&dir.join("ajustes.json"));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(settings, Settings { server: "https://s.example".into(), user: "ana".into(), ..Settings::default() });
        let page = serde_json::to_value(&settings).unwrap();
        for (key, value) in [("auth", json!("password")), ("mic", json!(null)), ("systemAudio", json!(true)), ("warnSilence", json!(true)), ("shortcut", json!("Control+Alt+KeyR")), ("showBar", json!(true)), ("barPosition", json!("top")), ("language", json!("es")), ("keepCopy", json!("delete")), ("proposeTitle", json!(true)), ("updateNotice", json!(true)), ("announced", json!(null))] {
            assert_eq!(page[key], value, "{key}");
        }
    }

    #[test]
    fn the_page_changes_only_its_keys_and_only_to_valid_values() {
        let settings = Settings { server: "https://s.example".into(), ..Settings::default() };
        assert_eq!(settings.with("keepCopy", json!("week")).unwrap().keep_copy, KeepCopy::Week);
        assert_eq!(settings.with("mic", json!("coreaudio:x")).unwrap().mic.as_deref(), Some("coreaudio:x"));
        assert_eq!(settings.with("mic", json!(null)).unwrap().mic, None);
        assert!(settings.with("keepCopy", json!("forever")).is_none());
        assert!(settings.with("showBar", json!("no")).is_none());
        assert!(settings.with("server", json!("https://evil.example")).is_none());
        assert!(settings.with("auth", json!("token")).is_none());
        assert!(!settings.with("updateNotice", json!(false)).unwrap().update_notice);
        assert!(settings.with("announced", json!("9.9.9")).is_none());
    }

    #[test]
    fn marks_go_after_the_notes() {
        assert_eq!(notes_with_marks("", &[]), "");
        assert_eq!(notes_with_marks(" Acuerdos \n", &[]), "Acuerdos");
        assert_eq!(notes_with_marks("", &[751]), "Momentos marcados: 00:12:31");
        assert_eq!(notes_with_marks("Acuerdos", &[751, 2402, 3600]), "Acuerdos\n\nMomentos marcados: 00:12:31, 00:40:02, 01:00:00");
    }

    #[test]
    fn a_pending_file_without_notes_or_language_still_loads() {
        let pending: Pending = serde_json::from_str(r#"{"title":"t","meeting_date":"d"}"#).unwrap();
        assert!(pending.notes.is_empty() && pending.language == Language::Es && pending.rejected.is_none());
    }

    #[test]
    fn an_uploaded_recording_is_deleted_or_kept_and_week_deletes_only_its_own_old_copies() {
        let dir = scratch("copies");
        let (recordings, copies) = (dir.join("grabaciones"), dir.join("copias"));
        fs::create_dir_all(&recordings).unwrap();
        fs::create_dir_all(&copies).unwrap();
        let record = |stamp: &str| {
            let audio = recordings.join(format!("{stamp}.mp3"));
            fs::write(&audio, b"x").unwrap();
            save_pending(&audio, "t", "", Language::Es).unwrap();
            audio
        };

        let deleted = record("2026-12-29_10-00-00");
        uploaded(&deleted, "t", KeepCopy::Delete, &copies);
        assert!(!deleted.exists() && !deleted.with_extension("json").exists());

        let kept = record("2026-12-29_11-00-00");
        uploaded(&kept, "Plan: A/B \"final\"? ..", KeepCopy::Week, &copies);
        let copy = copies.join("2026-12-29_11-00-00 Plan- A-B -final--.mp3");
        assert!(copy.exists() && !kept.exists() && !kept.with_extension("json").exists());
        let long = record("2026-12-29_12-00-00");
        uploaded(&long, &"ñ".repeat(200), KeepCopy::Always, &copies);
        assert_eq!(fs::read_dir(&copies).unwrap().count(), 2);
        assert!(fs::read_dir(&copies).unwrap().flatten().all(|e| e.file_name().len() <= 200));

        let waiting = record("2026-12-01_09-00-00");
        let age = |path: &Path| fs::File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(8 * 86_400)).unwrap();
        let old = copies.join("2026-12-01_09-00-00 Vieja.mp3");
        let foreign = copies.join("mi entrevista.mp3");
        let other = copies.join("2026-12-01_09-00-00.txt");
        for path in [&old, &foreign, &other] {
            fs::write(path, b"x").unwrap();
            age(path);
        }
        age(&waiting);
        prune_copies(&copies, SystemTime::now());
        assert!(!old.exists());
        assert!(copy.exists() && foreign.exists() && other.exists() && waiting.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_one_instance_holds_the_data_folder() {
        let dir = scratch("lock");
        let first = Instance::take(&dir);
        assert!(matches!(first, Instance::Only(_)));
        assert!(matches!(Instance::take(&dir), Instance::Second));
        drop(first);
        assert!(matches!(Instance::take(&dir), Instance::Only(_)));
        assert!(matches!(Instance::take(&dir.join("missing")), Instance::Unknown));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recordings_are_recovered_only_while_holding_the_lock() {
        let dir = scratch("recover-lock");
        fs::write(dir.join("2026-12-29_23-05-00.mp3"), b"x").unwrap();
        Instance::Unknown.recover(&dir, Language::Es);
        Instance::Second.recover(&dir, Language::Es);
        assert!(queue(&dir).is_empty());
        Instance::take(&dir).recover(&dir, Language::Es);
        assert_eq!(queue(&dir).len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_install_is_managed_only_when_its_file_says_so() {
        let dir = scratch("managed");
        let file = dir.join("anotio.ini");
        let read = |text: &str| {
            fs::write(&file, text).unwrap();
            (managed(&file), preset_server(&file))
        };
        let server = Some("https://speakr.example.com".to_owned());
        assert_eq!(read("[Anotio]\nmanaged=1\n"), (true, None));
        assert_eq!(read("[Anotio]\r\nserver=https://speakr.example.com\r\n Managed = 1 \r\n"), (true, server.clone()));
        assert_eq!(read("[Anotio]\nmanaged=1\nserver=https://speakr.example.com\n"), (true, server.clone()));
        assert_eq!(read("[Anotio]\nserver=https://speakr.example.com\n"), (false, server));
        for bad in ["[Anotio]\nmanaged=0\n", "[Anotio]\nmanaged=\n", "[Other]\nmanaged=1\n", "managed=1\n", ""] {
            assert!(!read(bad).0, "{bad:?}");
        }
        assert!(!managed(&dir.join("missing.ini")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_server_an_installer_left_is_read_as_windows_may_write_it() {
        let dir = scratch("ini");
        let file = dir.join("anotio.ini");
        let read = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            preset_server(&file)
        };
        let expected = Some("https://speakr.example.com".to_owned());
        assert_eq!(read(b"[Anotio]\nserver=https://speakr.example.com\n"), expected);
        assert_eq!(read(b"\xef\xbb\xbf; installer\r\n[anotio]\r\n Server = speakr.example.com/ \r\n"), expected);
        let wide: Vec<u8> = "\u{feff}[Anotio]\r\nserver=https://speakr.example.com\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(read(&wide), expected);
        for bad in [&b"[Anotio]\nserver=http://speakr.example.com\n"[..], b"[Anotio]\nserver=\n", b"[Other]\nserver=https://speakr.example.com\n", b"server=https://speakr.example.com\n", b"\xff\xfe\x00", b""] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
        assert_eq!(preset_server(&dir.join("missing.ini")), None);

        read(b"[Anotio]\nserver=https://speakr.example.com\n");
        let fresh = Settings::default();
        assert_eq!(fresh.suggesting(&file).server, "https://speakr.example.com");
        let saved = Settings { server: "https://mine.example".into(), ..Settings::default() };
        assert_eq!(saved.suggesting(&file), saved);
        fs::remove_dir_all(&dir).unwrap();
    }
}
