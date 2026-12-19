// SPDX-License-Identifier: GPL-3.0-only
//! Music files the system opens with the player (LOC-open): Finder's and Explorer's "Open with", a file
//! manager on Linux, or files named on the command line. They play at once, from outside the library too; folders
//! named join the library.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use super::{Desktop, Msg};

/// How long the player waits for more files before it plays them: Explorer starts the player once for each file
/// chosen, and each start hands its file over on its own.
const GATHER: Duration = Duration::from_millis(400);

/// Files handed to the player, to play once no more come; and whether some were, since it started. Nothing
/// outside this module reaches its fields.
#[derive(Debug, Default)]
pub struct Opening {
    files: Vec<PathBuf>,
    opened: bool,
    /// The number of the latest wait for more files.
    asked: u64,
}

impl Opening {
    /// Whether files were handed to the player since it started.
    pub(super) fn opened(&self) -> bool {
        self.opened
    }
}

/// What comes back to the files handed to the player.
#[derive(Debug)]
pub enum OpenedMsg {
    /// No more files came: play those handed over.
    Now(u64),
}

impl Desktop {
    pub(super) fn opened_msg(&mut self, msg: OpenedMsg) {
        match msg {
            OpenedMsg::Now(n) if n == self.opening.asked => self.open_now(),
            // Another file came since.
            OpenedMsg::Now(_) => {}
        }
    }

    /// Files and folders handed to the player: folders join the library; files play together once no more came
    /// for a moment.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>) {
        self.raise();
        let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| p.is_dir());
        for folder in folders {
            self.add_folder(folder);
        }
        if files.is_empty() {
            return;
        }
        // The queue kept on the server does not come back over them.
        self.opening.opened = true;
        self.opening.files.extend(files);
        self.asked.count += 1;
        let n = self.asked.count;
        self.opening.asked = n;
        let to = self.to.clone();
        tokio::spawn(async move {
            tokio::time::sleep(GATHER).await;
            let _ = to.send(Msg::Opened(OpenedMsg::Now(n)));
        });
    }

    /// Play the files gathered, in the order of their names; their tags are read on a thread of their own.
    fn open_now(&mut self) {
        let mut files = std::mem::take(&mut self.opening.files);
        files.sort();
        files.dedup();
        let library = Arc::clone(&self.library);
        let to = self.to.clone();
        let spawned = std::thread::Builder::new()
            .name("open".into())
            .spawn(move || {
                let songs = library.open_files(&files);
                let r = if songs.is_empty() {
                    Err(format!("no music in {} files opened", files.len()))
                } else {
                    Ok(songs)
                };
                let _ = to.send(Msg::Play(r));
            });
        if let Err(e) = spawned {
            tracing::warn!("cannot open the files: {e}");
        }
    }

    /// Bring the window to the front, where the system lets the player.
    fn raise(&self) {
        let Some(app) = self.ui() else { return };
        app.window().with_winit_window(|w| {
            w.set_minimized(false);
            w.focus_window();
        });
    }
}
