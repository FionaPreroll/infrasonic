// SPDX-License-Identifier: GPL-3.0-only
//! The local music library: music files on the device, shown like a music player shows them.
//!
//! - [`index`]: the songs found in the library folders, kept in a database file. A scan reads
//!   only files that are new or changed. The platform lists the files ([`Entry`]; [`walk`] for
//!   plain folders) and opens them, so this crate knows nothing of Android's document trees.
//! - [`tags`]: reading the tags with [lofty](https://docs.rs/lofty), with limits on size.
//! - [`infer`]: values for missing tags from the path of a file.
//! - [`group`]: artists, albums, songs and folders, with compilations and poor tags handled.
//! - [`text`]: cleaning, comparing and sorting names.
//! - [`edit`]: changing the tags of a song, safely; [`pattern`]: tags from file names.

pub mod edit;
pub mod group;
pub mod index;
pub mod infer;
pub mod musicbrainz;
pub mod pattern;
pub mod tags;
pub mod text;

pub use edit::{Edit, Fields};
pub use group::{
    Album, Artist, Folder, Inferred, Library, LocalSong, UNKNOWN_ARTIST_ID, VARIOUS_ARTISTS_ID,
};
pub use index::{Entry, Index, ScanReport, Song, is_audio, is_sidecar, song_id, walk};
pub use tags::{Picture, Tags};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read the tags: {0}")]
    Tags(String),
    #[error("library index: {0}")]
    Index(String),
    #[error("cannot write the tags: {0}")]
    Write(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
