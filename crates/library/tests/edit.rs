// SPDX-License-Identifier: GPL-3.0-only
//! Changing tags in every format of the test music: the change reads back, can be undone, and
//! the audio stays the same to the byte.

use std::fs::File;
use std::path::{Path, PathBuf};

use infrasonic_library::edit::{self, Edit, Fields};
use infrasonic_library::tags;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

fn testdata() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local")
}

/// The compressed audio packets of a file, as a player gets them.
fn packets(path: &Path) -> Vec<Box<[u8]>> {
    let file = File::open(path).expect("open");
    let mut format = symphonia::default::get_probe()
        .probe(
            &Hint::new(),
            MediaSourceStream::new(Box::new(file), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .expect("probe");
    let mut out = Vec::new();
    while let Ok(Some(p)) = format.next_packet() {
        out.push(p.data);
    }
    assert!(!out.is_empty(), "no audio in {}", path.display());
    out
}

fn fields(path: &Path) -> Fields {
    edit::fields(File::open(path).expect("open"), &path.to_string_lossy()).expect("fields")
}

fn write(path: &Path, change: &Edit, scratch: &Path) {
    let mut file = File::options()
        .read(true)
        .write(true)
        .open(path)
        .expect("open");
    edit::write(&mut file, &path.to_string_lossy(), change, scratch).expect("write");
}

const FILES: &[&str] = &[
    "Loose/Ada Sine - Morning Tone.mp3",
    "Collection/Ada Sine/Waves (2021)/CD1/01 - First Wave.flac",
    "Loose/02 Evening Tone.ogg",
    "Loose/Tagged Single.opus",
    "Collection/Ada Sine/Waves (2021)/CD2/02 - Third Wave.m4a",
];

#[test]
fn changes_and_restores_tags_in_every_format() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cover = std::fs::read(testdata().join("Collection/Ada Sine/Waves (2021)/cover.jpg"))
        .expect("cover");
    for name in FILES {
        let path = dir.path().join(name.rsplit('/').next().expect("name"));
        std::fs::copy(testdata().join(name), &path).expect("copy");
        let audio = packets(&path);
        let before = fields(&path);

        let change = Edit {
            title: Some("Neue Welle".into()),
            artist: Some("Ada Sine; Bo Tone".into()),
            album: Some("Wellen".into()),
            album_artist: Some("Ada Sine".into()),
            track: Some(5),
            track_total: Some(9),
            disc: Some(2),
            disc_total: Some(2),
            year: Some(2001),
            genre: Some("Ambient".into()),
            compilation: Some(true),
            comment: Some("ein Kommentar".into()),
            cover: Some(cover.clone()),
        };
        write(&path, &change, &dir.path().join("scratch"));
        let after = fields(&path);
        assert_eq!(
            after,
            Fields {
                title: Some("Neue Welle".into()),
                artist: Some("Ada Sine; Bo Tone".into()),
                album: Some("Wellen".into()),
                album_artist: Some("Ada Sine".into()),
                track: Some(5),
                track_total: Some(9),
                disc: Some(2),
                disc_total: Some(2),
                year: Some(2001),
                genre: Some("Ambient".into()),
                compilation: true,
                comment: Some("ein Kommentar".into()),
                cover: true,
            },
            "{name}"
        );
        let picture = tags::picture(File::open(&path).expect("open"), name).expect("picture");
        assert_eq!(picture.map(|p| p.data), Some(cover.clone()), "{name}");
        assert_eq!(packets(&path), audio, "{name}: the audio changed");

        // Undo: the values from before, and the cover removed again.
        let undo = Edit {
            cover: Some(Vec::new()),
            ..before.restore()
        };
        write(&path, &undo, &dir.path().join("scratch"));
        assert_eq!(fields(&path), before, "{name}");
        assert_eq!(packets(&path), audio, "{name}: the audio changed");
    }
    assert_eq!(
        std::fs::read_dir(dir.path().join("scratch"))
            .expect("scratch")
            .count(),
        0,
        "copies are removed"
    );
}

#[test]
fn keeps_id3v23_and_touches_only_what_changes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("old.mp3");
    std::fs::copy(testdata().join(FILES[0]), &path).expect("copy");
    // Write the tag as ID3v2.3, as older software does.
    {
        use lofty::config::WriteOptions;
        use lofty::file::AudioFile as _;
        let mut file = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open");
        let tagged = lofty::read_from(&mut file).expect("read");
        file.set_len(0).ok();
        drop(file);
        std::fs::copy(testdata().join(FILES[0]), &path).expect("copy");
        let mut file = File::options()
            .read(true)
            .write(true)
            .open(&path)
            .expect("open");
        tagged
            .save_to(&mut file, WriteOptions::default().use_id3v23(true))
            .expect("save");
    }
    assert_eq!(&std::fs::read(&path).expect("read")[..4], b"ID3\x03");
    let before = fields(&path);
    write(
        &path,
        &Edit {
            genre: Some("Drone".into()),
            ..Edit::default()
        },
        dir.path(),
    );
    assert_eq!(&std::fs::read(&path).expect("read")[..4], b"ID3\x03");
    assert_eq!(
        fields(&path),
        Fields {
            genre: Some("Drone".into()),
            ..before
        }
    );
}

#[test]
fn refuses_what_it_cannot_write() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.flac");
    std::fs::copy(testdata().join(FILES[1]), &path).expect("copy");
    let original = std::fs::read(&path).expect("read");
    let mut file = File::options()
        .read(true)
        .write(true)
        .open(&path)
        .expect("open");
    let bad_cover = Edit {
        title: Some("x".into()),
        cover: Some(b"GIF89a".to_vec()),
        ..Edit::default()
    };
    assert!(edit::write(&mut file, "a.flac", &bad_cover, dir.path()).is_err());
    // A file that is no audio stays as it is too.
    let text = dir.path().join("notes.mp3");
    std::fs::write(&text, b"hello").expect("write");
    let mut f = File::options()
        .read(true)
        .write(true)
        .open(&text)
        .expect("open");
    let title = Edit {
        title: Some("x".into()),
        ..Edit::default()
    };
    assert!(edit::write(&mut f, "notes.mp3", &title, dir.path()).is_err());
    assert_eq!(std::fs::read(&text).expect("read"), b"hello");
    assert_eq!(std::fs::read(&path).expect("read"), original);
}

/// Matroska and WebM as ffmpeg writes them; lofty cannot write them, `edit/matroska.rs` does.
#[test]
fn changes_and_restores_matroska_tags() {
    let dir = tempfile::tempdir().expect("tempdir");
    let scratch = dir.path().join("scratch");
    let matroska = testdata().join("../matroska");
    for name in ["Web Tone.webm", "Mka Tone.mka"] {
        let path = dir.path().join(name);
        std::fs::copy(matroska.join(name), &path).expect("copy");
        let audio = packets(&path);
        let before = fields(&path);
        let cover = tags::picture(File::open(&path).expect("open"), name).expect("picture");

        // Longer tags than before: they go to the end of the file.
        let change = Edit {
            title: Some("Neue Welle mit einem viel längeren Titel als vorher".into()),
            artist: Some("Ada Sine; Bo Tone".into()),
            album: Some("Wellen".into()),
            album_artist: Some("Ada Sine".into()),
            track: Some(5),
            track_total: Some(9),
            disc: Some(2),
            disc_total: Some(3),
            year: Some(2001),
            genre: Some("Ambient".into()),
            compilation: Some(true),
            comment: Some("ein Kommentar".into()),
            cover: None,
        };
        write(&path, &change, &scratch);
        assert_eq!(
            fields(&path),
            Fields {
                title: change.title.clone(),
                artist: change.artist.clone(),
                album: Some("Wellen".into()),
                album_artist: Some("Ada Sine".into()),
                track: Some(5),
                track_total: Some(9),
                disc: Some(2),
                disc_total: Some(3),
                year: Some(2001),
                genre: Some("Ambient".into()),
                compilation: true,
                comment: Some("ein Kommentar".into()),
                cover: before.cover,
            },
            "{name}"
        );
        assert_eq!(packets(&path), audio, "{name}: the audio changed");

        // Only the track total: the number stays. Shorter tags: they fit where the others are.
        let total = Edit {
            track_total: Some(12),
            ..Edit::default()
        };
        write(&path, &total, &scratch);
        assert_eq!(
            (fields(&path).track, fields(&path).track_total),
            (Some(5), Some(12))
        );

        write(&path, &before.restore(), &scratch);
        assert_eq!(fields(&path), before, "{name}");
        assert_eq!(packets(&path), audio, "{name}: the audio changed");
        let after = tags::picture(File::open(&path).expect("open"), name).expect("picture");
        assert_eq!(after, cover, "{name}: the cover stays");
    }
}

/// Found by fuzzing: a damaged Matroska file (two index entries for the tags, broken
/// elements) whose new tags players would not find. Refused, and the file stays as it was.
#[test]
fn refuses_matroska_whose_new_tags_would_not_show() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.mka");
    let fuzz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz/damaged-index.mka");
    std::fs::copy(fuzz, &path).expect("copy");
    let original = std::fs::read(&path).expect("read");
    let mut file = File::options()
        .read(true)
        .write(true)
        .open(&path)
        .expect("open");
    let change = Edit {
        title: Some("Titel".into()),
        ..Edit::default()
    };
    let err = edit::write(&mut file, "a.mka", &change, dir.path()).unwrap_err();
    assert!(err.to_string().contains("read back"), "{err}");
    assert_eq!(std::fs::read(&path).expect("read"), original);
}
