//! B-07, on MP4 bytes built here, laid out as `mp4mux` leaves them (CI needs no plugins).

use std::path::PathBuf;

use super::*;

fn bytes(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    bx(kind, body).unwrap()
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// A sample as it must be listed afterwards, without its place.
#[derive(Clone, Copy)]
struct Made {
    size: u32,
    dur: u32,
    /// Video: an IDR picture.
    sync: bool,
}

const fn made(size: u32, dur: u32, sync: bool) -> Made {
    Made { size, dur, sync }
}

/// Video (scale 1000, an IDR picture first) and sound (equal tiny samples, as `mp4mux` leaves
/// silence) of one fragment.
const VIDEO: [Made; 3] = [made(40, 33, true), made(12, 33, false), made(14, 34, false)];
const SOUND: [Made; 4] = [made(3, 20, true); 4];

fn trak(id: u32, handler: &[u8; 4], samples: &[Sample]) -> Vec<u8> {
    let media: u32 = samples.iter().map(|s| s.dur).sum();
    let tkhd = bytes(b"tkhd", &words(&[0, 0, 0, id, 0, media]));
    // an empty edit (the A/V offset), then the first 2 s of media
    let elst = words(&[0, 2, 5, u32::MAX, 1 << 16, media, 0, 1 << 16]);
    let edts = bytes(b"edts", &bytes(b"elst", &elst));
    let mdhd = bytes(b"mdhd", &words(&[0, 0, 0, 1000, media, 0]));
    let hdlr = bytes(b"hdlr", &[&words(&[0, 0])[..], handler, &[0; 13]].concat());
    // H.264 in `avc1`, its NAL units led by 4-byte lengths
    let avcc = bytes(b"avcC", &[1, 100, 0, 31, 0xff]);
    let entry = bytes(b"avc1", &[&[0; 78][..], &avcc].concat());
    let stsd = bytes(b"stsd", &[words(&[0, 1]), entry].concat());
    let tables = stbl(&stsd, samples).unwrap();
    let minf = bytes(b"minf", &bytes(b"stbl", &tables));
    let mdia = bytes(b"mdia", &[mdhd, hdlr, minf].concat());
    bytes(b"trak", &[tkhd, edts, mdia].concat())
}

/// The samples' bytes placed from `at`, and where each is. A picture's: a parameter set
/// (NAL type 7) before an IDR slice (5), else another slice (1).
fn place(at: u64, samples: &[Made]) -> (Vec<u8>, Vec<Sample>) {
    let mut data = Vec::new();
    let placed = (samples.iter())
        .map(|m| {
            let s = Sample {
                at: at + data.len() as u64,
                size: m.size,
                dur: m.dur,
                sync: m.sync,
            };
            let nal = |kind: u8, len: u32| {
                let mut n = words(&[len - 4]);
                n.push(kind);
                n.resize(len as usize, 0xff);
                n
            };
            match (m.size, m.sync) {
                (3, _) => data.extend([9; 3]),
                (size, true) => data.extend([nal(0x67, 8), nal(0x65, size - 8)].concat()),
                (size, false) => data.extend(nal(0x41, size)),
            }
            s
        })
        .collect();
    (data, placed)
}

/// One `moof` for `samples` placed at `places`: a video `trun` with NO flags (`mp4mux` at
/// 60 fps),
/// then a `trun` per sound sample with no size, the last two without a duration either.
fn moof(starts: [u32; 2], places: &[Sample]) -> Vec<u8> {
    let (video, sound) = places.split_at(VIDEO.len());
    let mut trun = words(&[0x301, video.len() as u32, 0]);
    let base = video[0].at;
    for s in video {
        trun.extend(words(&[s.dur, s.size]));
    }
    let tfhd = |id: u32, base: u64| {
        let b = [words(&[0x1, id]), base.to_be_bytes().to_vec()].concat();
        bytes(b"tfhd", &b)
    };
    let tfdt = |t: u32| bytes(b"tfdt", &words(&[0, t]));
    let traf_v = [tfhd(1, base), tfdt(starts[0]), bytes(b"trun", &trun)].concat();
    let mut traf_a = [tfhd(2, base), tfdt(starts[1])].concat();
    for (i, s) in sound.iter().enumerate() {
        let off = (s.at - base) as u32;
        let t = match i + 2 >= sound.len() {
            true => words(&[0x1, 1, off]),
            false => words(&[0x101, 1, off, s.dur]),
        };
        traf_a.extend(bytes(b"trun", &t));
    }
    let trafs = [bytes(b"traf", &traf_v), bytes(b"traf", &traf_a)].concat();
    bytes(b"moof", &[bytes(b"mfhd", &words(&[0, 1])), trafs].concat())
}

/// An unfinished recording of `fragments` after the first movie, and what it holds.
fn built(fragments: u32, moov_first: bool) -> (Vec<u8>, [Vec<Sample>; 2]) {
    let all: Vec<Made> = VIDEO.iter().chain(&SOUND).copied().collect();
    let mut out = bytes(b"ftyp", b"isom");
    out.extend(bytes(b"free", b""));
    let data_len: usize = all.iter().map(|s| s.size as usize).sum();
    // the first movie: its `moov`'s length does not depend on where its samples are
    let movie = |held: &[Sample]| {
        let mvhd = bytes(b"mvhd", &words(&[0, 0, 0, 1000, 105]));
        let trex = |id| bytes(b"trex", &words(&[0, id, 1, 0, 0, 0]));
        let mvex = bytes(b"mvex", &[trex(1), trex(2)].concat());
        let video = trak(1, b"vide", &held[..VIDEO.len()]);
        let sound = trak(2, b"soun", &held[VIDEO.len()..]);
        bytes(b"moov", &[mvhd, video, sound, mvex].concat())
    };
    let moov_len = movie(&place(0, &all).1).len();
    let at = out.len() + 8 + if moov_first { moov_len } else { 0 };
    let (data, held) = place(at as u64, &all);
    assert_eq!(data.len(), data_len);
    if moov_first {
        out.extend(movie(&held));
        out.extend(bytes(b"mdat", &data));
    } else {
        out.extend(bytes(b"mdat", &data));
        out.extend(movie(&held));
    }
    let mut want = [held[..VIDEO.len()].to_vec(), held[VIDEO.len()..].to_vec()];
    for n in 1..=fragments {
        out.extend(bytes(b"free", b""));
        let (data, places) = place(out.len() as u64 + 8, &all);
        out.extend(bytes(b"mdat", &data));
        out.extend(moof([n * 100, n * 80], &places));
        want[0].extend(&places[..VIDEO.len()]);
        want[1].extend(&places[VIDEO.len()..]);
    }
    (out, want)
}

/// The leftover, with the fragment the crash cut off (`mdat` still "to the end").
pub(crate) fn leftover(fragments: u32) -> Vec<u8> {
    let (mut out, _) = built(fragments, false);
    out.extend(bytes(b"free", b""));
    out.extend([&words(&[0])[..], b"mdat", &[7; 40]].concat());
    out
}

fn file(tag: &str, bytes: &[u8]) -> PathBuf {
    let dir = crate::shared::paths::test_dir(&format!("repair-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("rec-1.mp4");
    std::fs::write(&f, bytes).unwrap();
    f
}

/// What the file's one `moov` lists, per track.
fn listed(data: &[u8]) -> Vec<Vec<Sample>> {
    let moov: Vec<_> = boxes(data).filter(|(k, _)| k == b"moov").collect();
    assert_eq!(moov.len(), 1, "one index");
    assert!(child(moov[0].1, b"mvex").is_none(), "finished");
    (boxes(moov[0].1).filter(|(k, _)| k == b"trak"))
        .map(|(_, t)| table(t).unwrap())
        .collect()
}

/// What the first `moov` lists: the movie a player takes.
fn listed_first(data: &[u8]) -> Vec<Vec<Sample>> {
    let moov = child(data, b"moov").unwrap();
    (boxes(moov).filter(|(k, _)| k == b"trak"))
        .map(|(_, t)| table(t).unwrap())
        .collect()
}

const ROOM: Option<u64> = Some(u64::MAX);

#[test]
fn b07_a_repair_is_begun_at_most_twice() {
    let f = file("tries", &built(1, false).0);
    files::mark_tried(&f).unwrap();
    assert!(
        !files::was_tried(&f),
        "a kill may be nothing to do with the file"
    );
    files::mark_tried(&f).unwrap();
    assert!(files::was_tried(&f));
}

/// The cut-off ends a crash can leave after the last whole fragment.
const CUTS: [&[u8]; 6] = [
    b"",
    &[0, 0, 0],
    &[0, 0, 1, 0, b'm', b'd', b'a', b't', 1, 2],
    &[0, 0, 0, 0, b'm', b'd', b'a', b't', 1, 2, 3],
    &[
        0, 0, 2, 0, b'm', b'o', b'o', b'f', 0, 0, 0, 16, b'm', b'f', b'h', b'd',
    ],
    &[
        0, 0, 0, 8, b'm', b'd', b'a', b't', 0, 0, 2, 0, b'm', b'o', b'o', b'f',
    ],
];

#[test]
fn b07_a_crash_leftover_is_indexed_whole_by_one_last_write() {
    for moov_first in [false, true] {
        let (mut before, want) = built(3, moov_first);
        before.extend(bytes(b"free", b""));
        before.extend([&words(&[0])[..], b"mdat", &[7; 40]].concat());
        let f = file("whole", &before);
        assert!(needed(&f));
        run_with(&f, ROOM).unwrap();
        let after = std::fs::read(&f).unwrap();
        assert_eq!(listed(&after), want);
        assert!(!needed(&f) && !files::was_tried(&f));
        // the old movie's header: all else was appended
        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        assert!(changed <= 8, "{changed}");
        // 4 x 100 ms of video behind the 5 ms empty edit
        assert_eq!(super::super::length::of_file(&f).unwrap().as_millis(), 405);
    }
}

#[test]
fn b07_missing_key_frame_flags_are_read_from_the_pictures() {
    let f = file("keys", &built(2, false).0);
    run_with(&f, ROOM).unwrap();
    let video = &listed(&std::fs::read(&f).unwrap())[0];
    let keys: Vec<usize> = (0..video.len()).filter(|&i| video[i].sync).collect();
    assert_eq!(
        keys,
        [0, 3, 6],
        "one IDR per fragment, of 9 pictures without flags"
    );
}

#[test]
fn b07_b_frames_are_refused() {
    let (good, _) = built(1, false);
    // the video `trun` with a composition offset per sample
    let at = good.windows(4).position(|w| w == b"trun").unwrap() + 4;
    let trun = [&words(&[0x801, 1, 0, 7])[..]].concat();
    let mut bad = good.clone();
    bad[at..at + trun.len()].copy_from_slice(&trun);
    let f = file("bframes", &bad);
    assert!(run_with(&f, ROOM).is_err());
    assert_eq!(std::fs::read(&f).unwrap(), bad);
}

/// A kill after any write, or in the middle of one: the file is the old movie still (only the
/// header of a cut-off box may be closed) or the finished one, and the next start finishes it.
#[test]
fn b07_a_kill_at_any_write_leaves_a_file_the_next_start_finishes() {
    let (whole_file, want) = built(2, false);
    let apply = |to: &mut Vec<u8>, (at, new): &(u64, Vec<u8>), n: usize| {
        let at = *at as usize;
        to.resize(to.len().max(at + n), 0);
        to[at..at + n].copy_from_slice(&new[..n]);
    };
    let states = |start: &[u8]| -> Vec<Vec<u8>> {
        let f = file("kill", start);
        let mut open = File::options().read(true).write(true).open(&f).unwrap();
        let writes = prepare(&mut open, ROOM).unwrap();
        let (mut done, mut states) = (start.to_vec(), vec![start.to_vec()]);
        for w in &writes {
            // (the 8-byte writes are whole or not at all)
            for n in [1, 4, 7, 8, 9, 20, w.1.len().saturating_sub(1)] {
                if w.1.len() > 16 && n > 0 {
                    let mut partial = done.clone();
                    apply(&mut partial, w, n);
                    states.push(partial);
                }
            }
            apply(&mut done, w, w.1.len());
            states.push(done.clone());
        }
        states
    };
    let movie = |d: &[u8]| listed_first(d);
    for cut in CUTS {
        let start = [&whole_file[..], cut].concat();
        let mut all = states(&start);
        let finished = all.pop().unwrap();
        assert_eq!(listed(&finished), want, "{cut:?}");
        for (k, state) in all.iter().enumerate() {
            assert_eq!(movie(state), movie(&start), "{cut:?} {k}: the old movie");
            // killed again during the next run, then left to finish
            for (j, again) in states(state).iter().enumerate() {
                let f = file("again", again);
                if needed(&f) {
                    run_with(&f, ROOM).unwrap_or_else(|e| panic!("{cut:?} {k} {j}: {e}"));
                }
                let got = listed(&std::fs::read(&f).unwrap());
                assert_eq!(got, want, "{cut:?} {k} {j}");
            }
        }
    }
}

/// The reviewer's holes: zeros anywhere. Either every sample is still indexed, or the file is
/// left exactly as it was.
#[test]
fn b07_a_hole_anywhere_never_loses_a_sample() {
    let good = leftover(2);
    let (_, want) = built(2, false);
    let places = |t: &[Vec<Sample>]| -> Vec<Vec<(u64, u32)>> {
        t.iter()
            .map(|t| t.iter().map(|s| (s.at, s.size)).collect())
            .collect()
    };
    let f = file("holes", &good);
    let (mut kept, mut indexed) = (0, 0);
    for len in [4, 24, 128, 512] {
        for at in (0..good.len() - len).step_by(4) {
            let mut bad = good.clone();
            bad[at..at + len].fill(0);
            std::fs::write(&f, &bad).unwrap();
            match run_with(&f, ROOM) {
                Ok(()) => {
                    indexed += 1;
                    let got = listed(&std::fs::read(&f).unwrap());
                    assert_eq!(places(&got), places(&want), "hole of {len} at {at}");
                }
                Err(_) => {
                    kept += 1;
                    assert_eq!(std::fs::read(&f).unwrap(), bad, "hole of {len} at {at}");
                }
            }
        }
    }
    assert!(kept > 0 && indexed > 0, "{kept} {indexed}");
}

#[test]
fn b07_no_room_or_a_file_that_is_not_one_is_left_alone() {
    let (bytes_, _) = built(1, false);
    let f = file("room", &bytes_);
    assert!(run_with(&f, Some(1000)).is_err() && run_with(&f, None).is_err());
    assert!(!files::was_tried(&f), "nothing was begun");
    assert_eq!(std::fs::read(&f).unwrap(), bytes_);
    // a finished recording, and Media Foundation's fragments (no samples in the `moov`)
    run_with(&f, ROOM).unwrap();
    assert!(!needed(&f));
    let mvex = bytes(b"mvex", b"");
    let mf = bytes(b"moov", &[trak(1, b"vide", &[]), mvex].concat());
    assert!(!needed(&file("mf", &mf)));
}
