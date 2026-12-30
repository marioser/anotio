//! Uploads in the background: when told to, and every minute while something is waiting.

use crate::speakr::{self, ApiError};
use crate::store::{self, KeepCopy};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

pub enum Upload {
    Progress { title: String, percent: u8 },
    Done { title: String },
    Offline { title: String, reason: String },
    Rejected { title: String, reason: String },
    /// Nothing can be sent. `token` is the one the server refused, if there was one.
    SignedOut { title: String, waiting: usize, token: Option<String> },
}

pub fn start(notify: impl Fn(Upload) + Send + 'static) -> Sender<()> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        prune();
        loop {
            upload_pending(&notify);
            if let Err(RecvTimeoutError::Disconnected) = receiver.recv_timeout(Duration::from_secs(60)) {
                return;
            }
        }
    });
    sender
}

fn prune() {
    if store::load_settings().keep_copy == KeepCopy::Week {
        store::prune_copies(&store::copies_dir(), SystemTime::now());
    }
}

fn upload_pending(notify: &impl Fn(Upload)) {
    let waiting: Vec<_> = store::queue(&store::recordings_dir()).into_iter().filter(|(_, p)| p.rejected.is_none()).collect();
    let Some((_, first)) = waiting.first() else { return };
    let Some(token) = store::token() else {
        return notify(Upload::SignedOut { title: first.title.clone(), waiting: waiting.len(), token: None });
    };
    let server = store::load_settings().server;
    let count = waiting.len();
    for (audio, mut pending) in waiting {
        let title = pending.title.clone();
        let key = audio.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let report = |percent| notify(Upload::Progress { title: title.clone(), percent });
        match speakr::upload(&server, &token, &audio, &pending, &key, report) {
            Ok(()) => {
                store::uploaded(&audio, &title, store::load_settings().keep_copy, &store::copies_dir());
                prune();
                notify(Upload::Done { title });
            }
            Err(ApiError::SignedOut) => return notify(Upload::SignedOut { title, waiting: count, token: Some(token) }),
            Err(ApiError::Rejected(reason)) => {
                pending.rejected = Some(reason.clone());
                let _ = store::write_pending(&audio, &pending);
                notify(Upload::Rejected { title, reason });
            }
            Err(ApiError::Retry(reason)) => return notify(Upload::Offline { title, reason }),
        }
    }
}
