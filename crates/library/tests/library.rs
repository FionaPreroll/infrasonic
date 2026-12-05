// SPDX-License-Identifier: GPL-3.0-only
//! The library of `testdata/local`, scanned and grouped: poor tags shown sensibly.

use std::path::{Path, PathBuf};

use infrasonic_library::{
    Index, Library, LocalSong, UNKNOWN_ARTIST_ID, VARIOUS_ARTISTS_ID, tags, walk,
};

fn testdata() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/local")
}

fn scan() -> (Library, infrasonic_library::ScanReport) {
    let dir = tempfile::tempdir().expect("temporary folder");
    let mut index = Index::open(&dir.path().join("library.redb")).expect("index");
    let roots = ["Collection", "Loose"].map(String::from);
    let mut entries = Vec::new();
    for root in &roots {
        entries.extend(walk(&testdata().join(root), root));
    }
    let report = index
        .scan(&roots, entries, 1000, |e| std::fs::File::open(&e.location))
        .expect("scan");
    (Library::build(index.songs(), index.sidecars()), report)
}

fn song<'a>(lib: &'a Library, title: &str) -> &'a LocalSong {
    lib.songs
        .iter()
        .find(|s| s.title == title)
        .unwrap_or_else(|| {
            panic!(
                "no song {title}: {:?}",
                lib.songs.iter().map(|s| &s.title).collect::<Vec<_>>()
            )
        })
}

fn artist_name(lib: &Library, id: &str) -> Option<String> {
    lib.artist(id).and_then(|a| a.name.clone())
}

#[test]
fn reads_every_format() {
    for (file, format) in [
        (
            "Collection/Ada Sine/Waves (2021)/CD1/01 - First Wave.flac",
            "flac",
        ),
        (
            "Collection/Ada Sine/Waves (2021)/CD2/02 - Third Wave.m4a",
            "mp4",
        ),
        ("Collection/Various/Sine Hits/01.mp3", "mp3"),
        ("Collection/Duo/Together.ogg", "ogg"),
        ("Loose/Tagged Single.opus", "opus"),
    ] {
        let path = testdata().join(file);
        let t = tags::read(std::fs::File::open(&path).unwrap(), file).unwrap();
        assert_eq!(t.format.as_deref(), Some(format), "{file}");
        assert!(t.title.is_some(), "{file}: {t:?}");
        assert!(t.artists.len() == 1, "{file}: {t:?}");
        let secs = t.duration.unwrap();
        assert!((0.9..1.2).contains(&secs), "{file}: {secs}");
    }
}

#[test]
fn scans_the_folders() {
    let (lib, report) = scan();
    assert_eq!(report.added, 16);
    assert_eq!(report.unreadable.len(), 1, "{:?}", report.unreadable);
    assert!(report.unreadable[0].ends_with("not audio.mp3"));
    assert_eq!(lib.songs.len(), 16);
}

#[test]
fn fills_missing_tags_from_the_path() {
    let (lib, _) = scan();
    let s = song(&lib, "Morning Tone");
    assert_eq!(s.artist.as_deref(), Some("Ada Sine"));
    assert_eq!(s.album, None);
    assert!(s.inferred.title && s.inferred.artist && !s.inferred.album);

    let s = song(&lib, "Evening Tone");
    assert_eq!((s.track, s.artist.as_deref()), (Some(2), None));
    assert_eq!(s.artist_ids, [UNKNOWN_ARTIST_ID]);

    let s = song(&lib, "Untitled Tone");
    assert_eq!(s.artist.as_deref(), Some("Bo Tone"));
    assert_eq!(s.album.as_deref(), Some("Lost Album"));
    assert_eq!((s.track, s.year), (Some(3), Some(2019)));

    let s = song(&lib, "not audio");
    assert_eq!(s.album.as_deref(), Some("Broken"));
}

#[test]
fn joins_disc_folders_into_one_album() {
    let (lib, _) = scan();
    let waves: Vec<_> = lib
        .albums
        .iter()
        .filter(|a| a.name.as_deref() == Some("Waves"))
        .collect();
    assert_eq!(waves.len(), 1);
    let waves = waves[0];
    assert_eq!(waves.artist.as_deref(), Some("Ada Sine"));
    assert_eq!(waves.year, Some(2021));
    let titles: Vec<_> = waves
        .songs
        .iter()
        .map(|id| lib.song(id).unwrap().title.as_str())
        .collect();
    assert_eq!(titles, ["First Wave", "Second Wave", "Third Wave"]);
    assert_eq!(song(&lib, "Second Wave").disc, Some(2));
    assert!(song(&lib, "Second Wave").inferred.disc);
}

#[test]
fn recognises_compilations() {
    let (lib, _) = scan();
    let hits: Vec<_> = lib
        .albums
        .iter()
        .filter(|a| a.name.as_deref() == Some("Sine Hits"))
        .collect();
    assert_eq!(
        hits.len(),
        2,
        "the mix of the same name stays its own album"
    );
    let various = hits.iter().find(|a| a.compilation).unwrap();
    assert_eq!(various.artist_id, VARIOUS_ARTISTS_ID);
    assert_eq!(various.songs.len(), 3);
    assert_eq!(various.year, Some(2020));
    let mix = hits.iter().find(|a| !a.compilation).unwrap();
    assert_eq!(mix.artist.as_deref(), Some("DJ Square"));

    let flagged = lib
        .albums
        .iter()
        .find(|a| a.name.as_deref() == Some("Flag Album"))
        .unwrap();
    assert!(
        flagged.compilation,
        "the compilation flag counts with only two artists"
    );
    let va = lib.artist(VARIOUS_ARTISTS_ID).unwrap();
    assert_eq!(va.albums.len(), 2);
}

#[test]
fn credits_guests_to_the_main_artist() {
    let (lib, _) = scan();
    let ada = lib
        .artists
        .iter()
        .find(|a| a.name.as_deref() == Some("Ada Sine"))
        .unwrap();
    // "ada sine" on the loose single is the same artist.
    assert!(ada.songs.contains(&song(&lib, "Night Tone").id));
    let titles: Vec<_> = ada
        .songs
        .iter()
        .map(|id| lib.song(id).unwrap().title.as_str())
        .collect();
    for t in [
        "First Wave",
        "Third Wave",
        "Hit One",
        "Flag One",
        "Morning Tone",
    ] {
        assert!(titles.contains(&t), "{t} missing in {titles:?}");
    }

    let hit = song(&lib, "Hit One");
    assert_eq!(hit.artist.as_deref(), Some("Ada Sine feat. Bo Tone"));
    assert_eq!(
        artist_name(&lib, &hit.artist_ids[0]).as_deref(),
        Some("Ada Sine")
    );
    assert_eq!(
        artist_name(&lib, &hit.guest_ids[0]).as_deref(),
        Some("Bo Tone")
    );

    // Ada Sine has songs of her own, so "Ada Sine & Cleo Hertz" is hers with a guest …
    let third = song(&lib, "Third Wave");
    assert_eq!(
        artist_name(&lib, &third.artist_ids[0]).as_deref(),
        Some("Ada Sine")
    );
    let cleo = lib
        .artists
        .iter()
        .find(|a| a.name.as_deref() == Some("Cleo Hertz"))
        .unwrap_or_else(|| panic!("{:#?}", lib.artists));
    assert!(cleo.songs.contains(&third.id));
    assert!(cleo.appears_on.contains(&third.album_id));
    // … while "Duo & Partner" stays one artist.
    assert!(
        lib.artists
            .iter()
            .any(|a| a.name.as_deref() == Some("Duo & Partner"))
    );
    assert!(!lib.artists.iter().any(|a| a.name.as_deref() == Some("Duo")));
}

#[test]
fn repairs_mojibake_and_splits_values() {
    let (lib, _) = scan();
    let loud = song(&lib, "Loud");
    assert_eq!(loud.artist.as_deref(), Some("Motörtone"));
    assert_eq!(loud.genres, ["Ambient", "Drone"]);
}

#[test]
fn shows_folders() {
    let (lib, _) = scan();
    let root = lib.folder("Collection", "").unwrap();
    let names: Vec<_> = root.folders.iter().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "Ada Sine",
            "Bo Tone - Lost Album (2019)",
            "Broken",
            "Duo",
            "Flagged",
            "Mixes",
            "Motortone",
            "Various"
        ]
    );
    assert!(root.songs.is_empty());
    let loose = lib.folder("Loose", "").unwrap();
    assert_eq!(loose.songs.len(), 3);
    let under = lib.songs_under("Collection", "Ada Sine");
    let titles: Vec<_> = under
        .iter()
        .map(|id| lib.song(id).unwrap().title.as_str())
        .collect();
    assert_eq!(titles, ["First Wave", "Second Wave", "Third Wave"]);
}

#[test]
fn reads_no_picture_where_there_is_none() {
    let file = "Collection/Duo/Together.ogg";
    let f = std::fs::File::open(testdata().join(file)).unwrap();
    assert_eq!(tags::picture(f, file).unwrap(), None);
}

/// Found by fuzzing (lofty 0.25.5 overflows on it): an Opus file whose last page claims
/// more samples than fit in the length. An error, not a crash.
#[test]
fn survives_an_opus_file_with_an_absurd_length() {
    let mut data = std::fs::read(testdata().join("Loose/Tagged Single.opus")).unwrap();
    let last = data.windows(4).rposition(|w| w == b"OggS").unwrap();
    data[last + 6..last + 14].copy_from_slice(&(u64::MAX / 2).to_le_bytes());
    // The page's CRC over the page with the CRC field zeroed.
    let segments = usize::from(data[last + 26]);
    let body: usize = data[last + 27..last + 27 + segments]
        .iter()
        .map(|b| usize::from(*b))
        .sum();
    let end = last + 27 + segments + body;
    data[last + 22..last + 26].fill(0);
    let mut crc: u32 = 0;
    for b in &data[last..end] {
        crc ^= u32::from(*b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04c1_1db7
            } else {
                crc << 1
            };
        }
    }
    data[last + 22..last + 26].copy_from_slice(&crc.to_le_bytes());
    let _ = tags::read(std::io::Cursor::new(data), "a.opus");
}

/// Found by fuzzing (lofty 0.25.5 reads it again and again without end): an AAC (ADTS)
/// frame that is never whole. An error, not a hang.
#[test]
fn survives_an_aac_file_the_tag_reader_loops_on() {
    let data = [
        0x49, 0x00, 0x00, 0x00, 0x01, 0xff, 0xf9, 0x00, 0x00, 0x00, 0xc2, 0xc2, 0xff, 0x00, 0x00,
        0x00, 0x01, 0xff, 0xf9, 0x00, 0x00, 0x00, 0xc2, 0xff, 0xff, 0xf9, 0x00, 0x00, 0x00, 0x00,
        0x01, 0x05, 0x00, 0xa8, 0x00, 0x54, 0x56, 0xff, 0xf9, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05,
        0x00, 0x00, 0x00, 0x01, 0xff, 0xf9, 0x00, 0x00, 0x00, 0xc2, 0xff, 0xff, 0xf9, 0x00, 0x00,
        0x00, 0xc2, 0xff, 0xff, 0xf9, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x00, 0xa8, 0x00, 0x54,
        0x56, 0xff, 0xf9, 0x00, 0x00, 0x00, 0x00, 0x01, 0x05, 0x00, 0xa8, 0x00, 0x54, 0x56,
    ];
    let _ = tags::read(std::io::Cursor::new(data.to_vec()), "a.mka");
}

#[test]
fn finds_covers_and_lyrics_beside_the_songs() {
    let (lib, _) = scan();
    let waves = lib
        .albums
        .iter()
        .find(|a| a.name.as_deref() == Some("Waves"))
        .unwrap();
    let cover = lib.cover_file(&waves.id).unwrap();
    assert!(
        Path::new(cover).ends_with("Waves (2021)/cover.jpg"),
        "{cover}"
    );
    let noise = lib
        .albums
        .iter()
        .find(|a| a.name.as_deref() == Some("Noise"))
        .unwrap();
    assert_eq!(lib.cover_file(&noise.id), None);
    let loud = song(&lib, "Loud");
    let lrc = lib.lyrics_file(&loud.id).unwrap();
    let text = tags::clean_lyrics(&std::fs::read(lrc).unwrap()).unwrap();
    assert!(text.starts_with("[00:00.00]Loud, line one\n"), "{text}");
    assert_eq!(lib.lyrics_file(&song(&lib, "Mix").id), None);
}

#[test]
fn reads_lyrics_from_the_tags() {
    let file = "Collection/Flagged/02.flac";
    let f = std::fs::File::open(testdata().join(file)).unwrap();
    let text = tags::lyrics(f, file).unwrap().unwrap();
    assert_eq!(
        text,
        "[00:00.00]Flag two, line one\n[00:00.50]Flag two, line two"
    );
    let file = "Collection/Flagged/01.flac";
    let f = std::fs::File::open(testdata().join(file)).unwrap();
    assert_eq!(tags::lyrics(f, file).unwrap(), None);
}

/// lofty reads no Matroska or WebM and took them for MPEG, searching every byte for frames.
#[test]
fn reads_matroska_and_webm_as_ffmpeg_tags_them() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/matroska");
    let open = |file: &str| std::fs::File::open(dir.join(file)).unwrap();

    let t = tags::read(open("Web Tone.webm"), "Web Tone.webm").unwrap();
    assert_eq!(t.title.as_deref(), Some("Web Tone"));
    assert_eq!(t.artists, ["Ada Sine"]);
    assert_eq!(t.album.as_deref(), Some("Web Album"));
    assert_eq!((t.track, t.year), (Some(4), Some(2019)));
    assert_eq!(t.genres, ["Ambient"]);
    assert_eq!(t.format.as_deref(), Some("webm"));
    assert!((0.9..1.2).contains(&t.duration.unwrap()), "{t:?}");
    assert_eq!(
        tags::picture(open("Web Tone.webm"), "Web Tone.webm").unwrap(),
        None
    );

    let t = tags::read(open("Mka Tone.mka"), "Mka Tone.mka").unwrap();
    assert_eq!(t.title.as_deref(), Some("Mka Tone"));
    assert_eq!(t.artists, ["Bo Tone"]);
    assert_eq!(t.album_artists, ["Various Artists"]);
    assert_eq!(
        (t.track, t.track_total, t.disc),
        (Some(3), Some(9), Some(2))
    );
    assert!(t.compilation);
    let cover = tags::picture(open("Mka Tone.mka"), "Mka Tone.mka")
        .unwrap()
        .unwrap();
    assert_eq!(cover.mime.as_deref(), Some("image/jpeg"));
    assert_eq!(
        cover.data,
        std::fs::read(testdata().join("Collection/Ada Sine/Waves (2021)/cover.jpg")).unwrap()
    );
}
