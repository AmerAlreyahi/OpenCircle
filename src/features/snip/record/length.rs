//! The length of a recording file that no session timed (an offered leftover): read from the
//! file itself, std only. MP4 / M4A: `moov/mvhd`, else (a fragmented file the encoder never
//! finalised) the end of its last `moof`; Ogg: the last page's granule position.
//! Anything else or unreadable: `None` (logged once by the caller). `.webm` (Linux video
//! without x264) is out of scope: it stays `None`.
//! Every read is bounded: the top-level boxes are walked by seeking, only `moov` and the last
//! `moof` are read (capped; a file without `tfdt` sums every `moof`, capped), only the file's tail is read for Ogg.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// How much of the file's tail holds the last Ogg pages.
const TAIL: u64 = 70_000;
/// The biggest `moov` / `moof` read into memory.
const MOOV_MAX: u64 = 16 << 20;
const MOOF_MAX: u64 = 1 << 20;
/// The most fragments summed (within `MOOV_MAX` bytes of them) when they carry no `tfdt`.
const MOOFS_MAX: usize = 200_000;

/// The end of a range over a file whose length nobody could read: "to the end of the file" (a
/// cut stops at the file's own end, so any later time reads it whole). One day, so that it stays
/// well inside the encoders' integer times. ponytail: a recording longer than a day, of unknown
/// length, would be cut there.
pub const OPEN_END: Duration = Duration::from_secs(24 * 60 * 60);

pub fn of_file(path: &Path) -> Option<Duration> {
    let mut f = File::open(path).ok()?;
    let d = match path.extension()?.to_str()? {
        "mp4" | "m4a" => mp4(&mut f),
        "ogg" => ogg(&mut f),
        _ => None,
    };
    d.filter(|d| !d.is_zero())
}

pub(super) fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |a, &x| (a << 8) | x as u64)
}

/// A longer length than this is a damaged header, not a recording (one week).
const MAX_LEN: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// `units / rate` seconds in integer math (no float: nothing can panic on a huge value);
/// `None` past `MAX_LEN`.
fn secs(units: u64, rate: u64) -> Option<Duration> {
    if rate == 0 {
        return None;
    }
    let nanos = (units % rate) as u128 * 1_000_000_000 / rate as u128;
    Some(Duration::new(units / rate, nanos as u32)).filter(|d| *d <= MAX_LEN)
}

/// A box header from `b` (up to 16 bytes) with `avail` bytes left: (kind, header length, size).
/// A size that is smaller than its header or runs past `avail` is refused.
pub(super) fn parse_hdr(b: &[u8], avail: u64) -> Option<([u8; 4], u64, u64)> {
    let kind: [u8; 4] = b.get(4..8)?.try_into().ok()?;
    let (mut size, mut head) = (be(&b[..4]), 8);
    if size == 1 {
        size = be(b.get(8..16)?);
        head = 16;
    } else if size == 0 {
        size = avail;
    }
    (head <= size && size <= avail).then_some((kind, head, size))
}

/// The boxes of an in-memory payload: (kind, payload). Stops at the first bad size.
pub(super) fn boxes(mut b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (kind, head, size) = parse_hdr(b, b.len() as u64)?;
        let payload = &b[head as usize..size as usize];
        b = &b[size as usize..];
        Some((kind, payload))
    })
}

pub(super) fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).find(|(k, _)| k == kind).map(|(_, p)| p)
}

pub(super) fn read_at(f: &mut (impl Read + Seek), at: u64, len: u64) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut v = Vec::new();
    f.take(len).read_to_end(&mut v).ok()?;
    (v.len() as u64 == len).then_some(v)
}

/// The top-level box at `at` of a file `end` bytes long: (kind, header length, size, whether
/// its size field states one: 0 is "to the end").
pub(super) fn next_box(
    f: &mut (impl Read + Seek),
    at: u64,
    end: u64,
) -> Option<([u8; 4], u64, u64, bool)> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut h = Vec::new();
    f.take(16.min(end - at)).read_to_end(&mut h).ok()?;
    let (kind, head, size) = parse_hdr(&h, end - at)?;
    Some((kind, head, size, be(&h[..4]) != 0))
}

/// Walks the top-level boxes by seeking, keeping `moov` and the LAST `moof` (position, size).
fn mp4(f: &mut (impl Read + Seek)) -> Option<Duration> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let (mut at, mut moov, mut moof) = (0u64, None, None);
    let mut moofs: Vec<(u64, u64)> = Vec::new();
    // every moof is in `moofs` and they fit the read budget: else a sum of them would be short
    let mut complete = true;
    while at < end {
        let Some((kind, head, size, _)) = next_box(f, at, end) else {
            break; // a damaged tail: use what was found
        };
        match &kind {
            b"moov" => moov = Some((at + head, size - head)),
            b"moof" => {
                moof = Some((at + head, size - head));
                match moofs.len() < MOOFS_MAX && size - head <= MOOF_MAX {
                    true => moofs.push((at + head, size - head)),
                    false => complete = false,
                }
            }
            _ => {}
        }
        at += size;
    }
    let (at, len) = moov?;
    if len > MOOV_MAX {
        return None;
    }
    let moov = read_at(f, at, len)?;
    // a muxer that wrote `moov` first (GStreamer, Media Foundation) states only the first
    // fragment's length, or none: with fragments, the longer of that and their end is the length
    let head = mvhd_length(&moov);
    let Some((at, len)) = moof else {
        return head;
    };
    let tail = Some(len)
        .filter(|&l| l <= MOOF_MAX)
        .and_then(|l| last_fragment_end(&moov, &read_at(f, at, l)?));
    let complete = complete && moofs.iter().map(|m| m.1).sum::<u64>() <= MOOV_MAX;
    // no `tfdt` to read the end from, and not every fragment to sum: unknown beats too short.
    // A known mvhd is dropped on purpose here: with fragments it may be stale (GStreamer writes
    // the first fragment's length), so it cannot stand in for the fragments it could not read.
    let frags = match (tail, complete) {
        (Some(d), _) => Some(d),
        (None, true) => summed_end(f, &moov, &moofs),
        (None, false) => return None,
    };
    head.max(frags)
}

/// (timescale, duration) of a `mvhd` / `mdhd`-like box: version 0 or 1.
fn header_times(p: &[u8]) -> Option<(u64, u64)> {
    match *p.first()? {
        0 => Some((be(p.get(12..16)?), be(p.get(16..20)?))),
        1 => Some((be(p.get(20..24)?), be(p.get(24..32)?))),
        _ => None,
    }
}

/// Zero and all-ones are what an encoder leaves when it never finalised the file.
fn known(units: u64, ones: u64) -> bool {
    units != 0 && units != ones
}

fn mvhd_length(moov: &[u8]) -> Option<Duration> {
    let p = child(moov, b"mvhd")?;
    let (scale, units) = header_times(p)?;
    let ones = if p[0] == 0 { u32::MAX as u64 } else { u64::MAX };
    if known(units, ones) {
        return secs(units, scale);
    }
    // a fragmented file may say its length in `mvex/mehd` (in the movie's timescale)
    let mehd = child(child(moov, b"mvex")?, b"mehd")?;
    let units = match *mehd.first()? {
        0 => be(mehd.get(4..8)?),
        _ => be(mehd.get(4..12)?),
    };
    let ones = if mehd[0] == 0 {
        u32::MAX as u64
    } else {
        u64::MAX
    };
    known(units, ones).then(|| secs(units, scale)).flatten()
}

/// (track id, is video, timescale) per track of `moov`.
fn tracks(moov: &[u8]) -> Vec<(u64, bool, u64)> {
    boxes(moov)
        .filter(|(k, _)| k == b"trak")
        .filter_map(|(_, trak)| {
            let tkhd = child(trak, b"tkhd")?;
            let id = match *tkhd.first()? {
                0 => be(tkhd.get(12..16)?),
                _ => be(tkhd.get(20..24)?),
            };
            let mdia = child(trak, b"mdia")?;
            let (scale, _) = header_times(child(mdia, b"mdhd")?)?;
            let video = child(mdia, b"hdlr")?.get(8..12) == Some(b"vide");
            Some((id, video, scale))
        })
        .collect()
}

/// One `traf` of a known track: (track id, timescale, is video, `tfdt` base time if it has
/// one, the sum of its `trun` sample durations).
fn traf_times(
    all: &[(u64, bool, u64)],
    moov: &[u8],
    traf: &[u8],
) -> Option<(u64, u64, bool, Option<u64>, u64)> {
    let tfhd = child(traf, b"tfhd")?;
    let id = be(tfhd.get(4..8)?);
    let &(_, video, scale) = all.iter().find(|t| t.0 == id)?;
    let trex_default = child(moov, b"mvex")
        .into_iter()
        .flat_map(boxes)
        .filter(|(k, _)| k == b"trex")
        .find(|(_, p)| p.get(4..8).map(be) == Some(id))
        .and_then(|(_, p)| p.get(12..16).map(be));
    let flags = be(tfhd.get(1..4)?);
    // optional fields in order: base data offset (8), sample description (4), default duration (4)
    let mut off = 8;
    if flags & 0x1 != 0 {
        off += 8;
    }
    if flags & 0x2 != 0 {
        off += 4;
    }
    let default = (flags & 0x8 != 0)
        .then(|| tfhd.get(off..off + 4).map(be))
        .flatten()
        .or(trex_default);
    let base = child(traf, b"tfdt").and_then(|t| match *t.first()? {
        0 => t.get(4..8).map(be),
        _ => t.get(4..12).map(be),
    });
    let mut dur = 0u64;
    for (_, trun) in boxes(traf).filter(|(k, _)| k == b"trun") {
        let flags = be(trun.get(1..4)?);
        let count = be(trun.get(4..8)?);
        let mut at: usize = 8;
        if flags & 0x1 != 0 {
            at += 4;
        }
        if flags & 0x4 != 0 {
            at += 4;
        }
        if flags & 0x100 == 0 {
            dur = dur.checked_add(default?.checked_mul(count)?)?;
            continue;
        }
        let stride = 4 * [0x100, 0x200, 0x400, 0x800]
            .iter()
            .filter(|b| flags & **b != 0)
            .count();
        for i in 0..count as usize {
            // a count the bytes cannot hold ends the sum
            let s = i.saturating_mul(stride).saturating_add(at);
            let Some(d) = s.checked_add(4).and_then(|e| trun.get(s..e)) else {
                break;
            };
            dur = dur.checked_add(be(d))?;
        }
    }
    Some((id, scale, video, base, dur))
}

/// The end of the last fragment: `tfdt` base time + the durations of its `trun`s, in the
/// timescale of the track whose `traf` it is (the video one when that fragment has it).
/// `None` when the fragment has no `tfdt` (see `summed_end`).
fn last_fragment_end(moov: &[u8], moof: &[u8]) -> Option<Duration> {
    let all = tracks(moov);
    // a fragment may hold one track only (one moof per track): any traf of a known track,
    // the video one when the fragment has it
    let (_, scale, _, base, dur) = boxes(moof)
        .filter(|(k, _)| k == b"traf")
        .filter_map(|(_, p)| traf_times(&all, moov, p))
        .max_by_key(|t| t.2)?;
    secs(base?.checked_add(dur)?, scale)
}

/// Media Foundation's fragments carry no `tfdt`: a track's end is the sum of its sample
/// durations over ALL fragments; the longest track is the recording's length.
fn summed_end(f: &mut (impl Read + Seek), moov: &[u8], moofs: &[(u64, u64)]) -> Option<Duration> {
    let all = tracks(moov);
    let mut sums: Vec<(u64, u64, u64)> = Vec::new(); // (id, timescale, units)
    for &(at, len) in moofs {
        let moof = read_at(f, at, len)?;
        for (_, traf) in boxes(&moof).filter(|(k, _)| k == b"traf") {
            let Some((id, scale, _, _, dur)) = traf_times(&all, moov, traf) else {
                continue;
            };
            match sums.iter_mut().find(|s| s.0 == id) {
                Some(s) => s.2 = s.2.checked_add(dur)?,
                None => sums.push((id, scale, dur)),
            }
        }
    }
    sums.iter()
        .filter_map(|&(_, scale, u)| secs(u, scale))
        .max()
}

/// The rate (and the Opus pre-skip, in 48 kHz samples) from the first page's header packet,
/// the length from the last complete page of the same stream that has a granule position.
fn ogg(f: &mut (impl Read + Seek)) -> Option<Duration> {
    let head = read_at_most(f, 0, 128)?;
    if head.len() < 28 || &head[..4] != b"OggS" {
        return None;
    }
    let serial = head[14..18].to_vec();
    let p = head.get(27 + head[26] as usize..)?;
    let (rate, skip) = if p.starts_with(b"OpusHead") && p.len() >= 12 {
        (48_000, be(&[p[11], p[10]]))
    } else if p.starts_with(b"\x01vorbis") && p.len() >= 16 {
        (be(&[p[15], p[14], p[13], p[12]]), 0)
    } else {
        return None;
    };
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let tail = read_at_most(f, len.saturating_sub(TAIL), TAIL)?;
    let mut end = tail.len();
    while let Some(pos) = tail[..end].windows(4).rposition(|w| w == b"OggS") {
        end = pos;
        let page = &tail[pos..];
        // a real page: header, segment table and body all inside the file, same stream
        let Some(&nsegs) = page.get(26) else { continue };
        let Some(table) = page.get(27..27 + nsegs as usize) else {
            continue;
        };
        let body: usize = table.iter().map(|&s| s as usize).sum();
        if page.len() < 27 + nsegs as usize + body || page[4] != 0 || page[14..18] != serial[..] {
            continue;
        }
        let granule = i64::from_le_bytes(page[6..14].try_into().ok()?);
        if granule < 0 {
            continue; // -1: no packet ends on this page
        }
        return secs((granule as u64).saturating_sub(skip), rate);
    }
    None
}

fn read_at_most(f: &mut (impl Read + Seek), at: u64, len: u64) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut v = Vec::new();
    f.take(len).read_to_end(&mut v).ok()?;
    Some(v)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn bx(kind: &[u8], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    fn full(kind: &[u8], vf: u32, body: &[u8]) -> Vec<u8> {
        bx(kind, &[&vf.to_be_bytes()[..], body].concat())
    }

    /// A tiny MP4 of 5.5 s whose `moov` trails the `mdat`.
    pub(crate) fn mp4_with(version: u8) -> Vec<u8> {
        let mut m = vec![version, 0, 0, 0];
        if version == 0 {
            [0u32, 0, 1000, 5500]
                .iter()
                .for_each(|v| m.extend(v.to_be_bytes()));
        } else {
            m.extend([0u8; 16]);
            m.extend(1000u32.to_be_bytes());
            m.extend(5500u64.to_be_bytes());
        }
        m.extend([0u8; 40]);
        [
            bx(b"ftyp", b"isom"),
            bx(b"mdat", &[0; 50]),
            bx(b"moov", &bx(b"mvhd", &m)),
        ]
        .concat()
    }

    fn mvhd0(scale: u32, dur: u32) -> Vec<u8> {
        let b = [0u32, 0, scale, dur].map(u32::to_be_bytes).concat();
        bx(b"mvhd", &[&[0u8; 4][..], &b, &[0; 40]].concat())
    }

    /// A trak: id, handler, timescale.
    fn trak(id: u32, handler: &[u8; 4], scale: u32) -> Vec<u8> {
        let tkhd = full(b"tkhd", 0, &[0u32, 0, id].map(u32::to_be_bytes).concat());
        let mdhd = full(
            b"mdhd",
            0,
            &[0u32, 0, scale, 0].map(u32::to_be_bytes).concat(),
        );
        let hdlr = full(b"hdlr", 0, &[&[0u8; 4][..], handler].concat());
        bx(
            b"trak",
            &[tkhd, bx(b"mdia", &[mdhd, hdlr].concat())].concat(),
        )
    }

    /// One fragment of track `id`: base time, and 3 samples of `dur` each in a trun.
    fn moof(id: u32, base: u32, dur: u32) -> Vec<u8> {
        let tfhd = full(b"tfhd", 0, &id.to_be_bytes());
        let tfdt = full(b"tfdt", 0, &base.to_be_bytes());
        let samples = [dur, dur, dur].map(u32::to_be_bytes).concat();
        let trun = full(
            b"trun",
            0x100,
            &[&3u32.to_be_bytes()[..], &samples].concat(),
        );
        bx(b"moof", &bx(b"traf", &[tfhd, tfdt, trun].concat()))
    }

    /// A crash leftover: `mvhd` duration 0, an audio track first, a video track, two moofs.
    fn fmp4() -> Vec<u8> {
        let moov = bx(
            b"moov",
            &[
                mvhd0(1000, 0),
                trak(1, b"soun", 48_000),
                trak(2, b"vide", 90_000),
            ]
            .concat(),
        );
        [
            bx(b"ftyp", b"isom"),
            moov,
            moof(2, 0, 30_000),
            bx(b"mdat", &[0; 20]),
            moof(2, 90_000, 30_000),
            bx(b"mdat", &[0; 20]),
        ]
        .concat()
    }

    fn page(serial: u32, gp: i64, body: &[u8]) -> Vec<u8> {
        let mut p = b"OggS".to_vec();
        p.extend([0, 0]);
        p.extend(gp.to_le_bytes());
        p.extend(serial.to_le_bytes());
        p.extend([0u8; 8]);
        p.extend([1, body.len() as u8]);
        p.extend(body);
        p
    }

    fn opus_head() -> Vec<u8> {
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend(312u16.to_le_bytes());
        head.extend([0; 6]);
        head
    }

    #[test]
    fn mp4_mvhd_v0_and_v1() {
        for v in [0, 1] {
            let got = mp4(&mut Cursor::new(mp4_with(v)));
            assert_eq!(got, Some(Duration::from_millis(5500)), "version {v}");
        }
    }

    #[test]
    fn ogg_opus_takes_the_pre_skip_off_at_48k() {
        let f = [
            page(7, 0, &opus_head()),
            page(7, 48_000 * 3 + 312, &[0; 10]),
        ]
        .concat();
        assert_eq!(ogg(&mut Cursor::new(f)), Some(Duration::from_secs(3)));
    }

    #[test]
    fn ogg_vorbis_uses_its_own_rate() {
        let mut head = b"\x01vorbis".to_vec();
        head.extend(0u32.to_le_bytes());
        head.push(2);
        head.extend(44_100u32.to_le_bytes());
        let f = [page(7, 0, &head), page(7, 44_100 * 2, &[0; 10])].concat();
        assert_eq!(ogg(&mut Cursor::new(f)), Some(Duration::from_secs(2)));
    }

    #[test]
    fn unknown_or_broken_is_none() {
        assert_eq!(mp4(&mut Cursor::new(b"nonsense".to_vec())), None);
        assert_eq!(mp4(&mut Cursor::new(Vec::new())), None);
        let junk = b"OggS not a stream at all......".to_vec();
        assert_eq!(ogg(&mut Cursor::new(junk)), None);
        assert_eq!(of_file(Path::new("/nonexistent/rec-1.mp4")), None);
    }

    /// A huge duration over a tiny timescale, or a zero timescale, never panics.
    #[test]
    fn a_huge_or_zero_mvhd_never_panics() {
        let mut v1 = vec![1u8, 0, 0, 0];
        v1.extend([0u8; 16]);
        v1.extend(1u32.to_be_bytes());
        v1.extend((u64::MAX - 1).to_be_bytes());
        v1.extend([0u8; 40]);
        let f = bx(b"moov", &bx(b"mvhd", &v1));
        // F1: ~2^64 seconds is a damaged header, not a length
        assert_eq!(mp4(&mut Cursor::new(f)), None);
        let f = bx(b"moov", &mvhd0(0, 5));
        assert_eq!(mp4(&mut Cursor::new(f)), None);
    }

    /// A 64-bit box size that wraps or runs past the file ends the walk, never loops.
    #[test]
    fn a_bad_box_size_ends_the_walk() {
        let wrap = [&1u32.to_be_bytes()[..], b"free", &u64::MAX.to_be_bytes()].concat();
        assert_eq!(mp4(&mut Cursor::new(wrap)), None);
        let zero64 = [&1u32.to_be_bytes()[..], b"free", &0u64.to_be_bytes()].concat();
        assert_eq!(mp4(&mut Cursor::new(zero64)), None);
        let small = [&4u32.to_be_bytes()[..], b"free"].concat();
        assert_eq!(mp4(&mut Cursor::new(small)), None);
        // a good moov before the damage is still used
        let f = [mp4_with(0), wrap_tail()].concat();
        assert_eq!(mp4(&mut Cursor::new(f)), Some(Duration::from_millis(5500)));
    }

    fn wrap_tail() -> Vec<u8> {
        [&1u32.to_be_bytes()[..], b"free", &u64::MAX.to_be_bytes()].concat()
    }

    /// A crash leftover (mvhd duration 0): the end of the last fragment, in the video
    /// track's timescale (last fragment: base 90000 + 3 x 30000 at 90 kHz = 2 s).
    #[test]
    fn a_fragmented_leftover_is_measured_from_its_last_fragment() {
        assert_eq!(mp4(&mut Cursor::new(fmp4())), Some(Duration::from_secs(2)));
        // an all-ones mvhd duration (a streaming muxer's "unknown") is the same case
        let mut f = fmp4();
        let at = f.windows(4).position(|w| w == b"mvhd").unwrap() + 4 + 16;
        f[at..at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(mp4(&mut Cursor::new(f)), Some(Duration::from_secs(2)));
    }

    /// One moof per track: when the last moof holds only the audio track, its own timescale
    /// (48 kHz here) is used, not the video track's.
    #[test]
    fn a_last_fragment_of_the_audio_track_alone_is_measured() {
        let moov = bx(
            b"moov",
            &[
                mvhd0(1000, 0),
                trak(1, b"soun", 48_000),
                trak(2, b"vide", 90_000),
            ]
            .concat(),
        );
        let f = [
            bx(b"ftyp", b"isom"),
            moov,
            moof(2, 0, 30_000),
            moof(1, 0, 48_000),
        ]
        .concat();
        assert_eq!(mp4(&mut Cursor::new(f)), Some(Duration::from_secs(3)));
    }

    /// AC P-04/1: Media Foundation's layout: no `tfdt`, no `mehd`, per-sample durations
    /// (trun v1, flags 0x000f01), several moofs, two tracks. Video 30000/s with 1000-unit
    /// samples, audio 48000/s with 1024.
    #[test]
    fn a_fragmented_leftover_without_tfdt_is_summed_over_all_fragments() {
        fn mf_moof(id: u32, durs: &[u32]) -> Vec<u8> {
            let tfhd = full(b"tfhd", 0x20000, &id.to_be_bytes());
            let mut body = (durs.len() as u32).to_be_bytes().to_vec();
            body.extend(0u32.to_be_bytes()); // data offset
            for d in durs {
                body.extend([*d, 100, 0, 0].map(u32::to_be_bytes).concat());
            }
            let trun = full(b"trun", 0x0100_0f01, &body);
            bx(b"moof", &bx(b"traf", &[tfhd, trun].concat()))
        }
        let trex = || full(b"trex", 0, &[0u8; 20]);
        let moov = bx(
            b"moov",
            &[
                mvhd0(1000, 0),
                trak(1, b"vide", 30_000),
                trak(2, b"soun", 48_000),
                bx(b"mvex", &[trex(), trex()].concat()),
            ]
            .concat(),
        );
        let mut f = vec![bx(b"ftyp", b"isom"), moov];
        for _ in 0..3 {
            f.push(mf_moof(1, &[1000; 30])); // 1 s of video per moof
            f.push(bx(b"mdat", &[0; 8]));
            f.push(mf_moof(2, &[1024; 46])); // 0.98 s of audio per moof
            f.push(bx(b"mdat", &[0; 8]));
        }
        assert_eq!(
            mp4(&mut Cursor::new(f.concat())),
            Some(Duration::from_secs(3))
        );
    }

    /// AC P-04/4: GStreamer's mp4mux writes a NON-zero `mvhd` (and `mehd`) that covers only the
    /// first fragment (1 s here); the fragments run to 6 s. The longer one is the length.
    #[test]
    fn a_stale_nonzero_mvhd_loses_to_the_fragments() {
        let moov = bx(
            b"moov",
            &[mvhd0(1000, 1000), trak(2, b"vide", 90_000)].concat(),
        );
        let mut f = vec![bx(b"ftyp", b"isom"), moov];
        for n in 0..6 {
            f.push(moof(2, n * 90_000, 30_000)); // 1 s each: base n s, 3 x 1/3 s
            f.push(bx(b"mdat", &[0; 8]));
        }
        assert_eq!(
            mp4(&mut Cursor::new(f.concat())),
            Some(Duration::from_secs(6))
        );
    }

    /// AC P-04/4: more fragments than the walk keeps, and none with a `tfdt`: the sum would be
    /// too short, so the length is unknown (not a wrong, shorter one).
    #[test]
    fn too_many_fragments_without_tfdt_is_unknown_not_short() {
        let moov = bx(
            b"moov",
            &[mvhd0(1000, 0), trak(2, b"vide", 90_000)].concat(),
        );
        let one = {
            let tfhd = full(b"tfhd", 0x20000, &2u32.to_be_bytes());
            let trun = full(
                b"trun",
                0x0100_0100,
                &[&1u32.to_be_bytes()[..], &[0, 0, 3, 232]].concat(),
            );
            bx(b"moof", &bx(b"traf", &[tfhd, trun].concat()))
        };
        let mut f = [bx(b"ftyp", b"isom"), moov].concat();
        for _ in 0..MOOFS_MAX + 1 {
            f.extend(&one);
        }
        assert_eq!(mp4(&mut Cursor::new(f)), None);
    }

    /// No fragment and no length: unknown (the caller logs it).
    #[test]
    fn an_empty_moov_without_fragments_is_none() {
        let f = bx(
            b"moov",
            &[mvhd0(1000, 0), trak(1, b"vide", 90_000)].concat(),
        );
        assert_eq!(mp4(&mut Cursor::new(f)), None);
    }

    #[test]
    fn ogg_skips_a_last_page_without_a_granule_and_other_streams() {
        let f = [
            page(7, 0, &opus_head()),
            page(7, 48_000 * 2 + 312, &[0; 10]),
            page(9, 48_000 * 50, &[0; 10]), // another stream: not ours
            page(7, -1, &[0; 10]),          // no packet ends here
        ]
        .concat();
        assert_eq!(ogg(&mut Cursor::new(f)), Some(Duration::from_secs(2)));
    }

    #[test]
    fn ogg_ignores_a_truncated_last_page_and_oggs_inside_data() {
        let mut body = b"xxOggS".to_vec();
        body.extend([0u8; 40]); // "OggS" inside packet data
        let mut f = [page(7, 0, &opus_head()), page(7, 48_000 * 2 + 312, &body)].concat();
        let cut = page(7, 48_000 * 9, &[0; 100]);
        f.extend(&cut[..60]); // a crash cut this page short
        assert_eq!(ogg(&mut Cursor::new(f)), Some(Duration::from_secs(2)));
    }

    #[test]
    fn a_zero_length_is_none_for_the_caller() {
        let dir = crate::shared::paths::test_dir("rec-length-zero");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("rec-1.mp4");
        std::fs::write(&f, bx(b"moov", &mvhd0(1000, 0))).unwrap();
        assert_eq!(of_file(&f), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // fuzz064: arbitrary bytes as a leftover recording (the box walk, fragments, Ogg pages).
    #[test]
    fn fuzz_mp4_and_ogg_readers_never_panic() {
        use crate::shared::fuzz_kit::fuzz;
        let ogg_seed = [
            page(7, 0, &opus_head()),
            page(7, 48_000 * 3 + 312, &[0; 10]),
        ]
        .concat();
        let (a, b, c) = (mp4_with(0), mp4_with(1), fmp4());
        fuzz(
            "length",
            &[&a, &b, &c, &ogg_seed],
            &[
                b"moov",
                b"moof",
                b"traf",
                b"trun",
                b"tfhd",
                b"tfdt",
                b"mvhd",
                b"mvex",
                b"mehd",
                b"trex",
                b"trak",
                b"mdia",
                b"mdhd",
                b"hdlr",
                b"OggS",
                b"OpusHead",
                b"\x01vorbis",
            ],
            |b| {
                let _ = mp4(&mut Cursor::new(b.to_vec()));
                let _ = ogg(&mut Cursor::new(b.to_vec()));
            },
        );
    }

    /// fuzz064 F1: a damaged MP4 whose `mvhd` says ~2^64 seconds (scale 1, duration
    /// u64::MAX - 1) is read as that length, and the trim player's timeline then panics on the
    /// first drag (`Duration::from_secs_f64` overflows). Fails today.
    #[test]
    fn fuzz064_huge_mvhd_length_does_not_panic_the_trim_timeline() {
        use crate::features::snip::record::trim::TrimRange;
        let mut v1 = vec![1u8, 0, 0, 0];
        v1.extend([0u8; 16]);
        v1.extend(1u32.to_be_bytes());
        v1.extend((u64::MAX - 1).to_be_bytes());
        v1.extend([0u8; 40]);
        assert_eq!(mp4(&mut Cursor::new(bx(b"moov", &bx(b"mvhd", &v1)))), None);
        // and the maths holds even if a huge length got in by another road
        let len = Duration::MAX;
        // what `record_trim` opens with (thumb.duration = rec.kept), then a drag to the end
        let r = TrimRange::full(len.max(Duration::from_secs(1)));
        let t = std::panic::catch_unwind(|| r.time_at(1.0, false));
        assert!(t.is_ok(), "trim timeline panics on a {len:?} recording");
    }
}
