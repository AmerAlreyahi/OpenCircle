//! The length of a recording file that no session timed (an offered leftover): read from the
//! file itself, std only. MP4 / M4A: `moov/mvhd`, else (a fragmented file the encoder never
//! finalised) the end of its last `moof`; Ogg: the last page's granule position.
//! Anything else or unreadable: `None` (logged once by the caller). `.webm` (Linux video
//! without x264) is out of scope: it stays `None`.
//! Every read is bounded: the top-level boxes are walked by seeking, only `moov` and the last
//! `moof` are read (capped), only the file's tail is read for Ogg.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// How much of the file's tail holds the last Ogg pages.
const TAIL: u64 = 70_000;
/// The biggest `moov` / `moof` read into memory.
const MOOV_MAX: u64 = 16 << 20;
const MOOF_MAX: u64 = 1 << 20;

pub fn of_file(path: &Path) -> Option<Duration> {
    let mut f = File::open(path).ok()?;
    let d = match path.extension()?.to_str()? {
        "mp4" | "m4a" => mp4(&mut f),
        "ogg" => ogg(&mut f),
        _ => None,
    };
    d.filter(|d| !d.is_zero())
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |a, &x| (a << 8) | x as u64)
}

/// `units / rate` seconds in integer math (no float: nothing can panic on a huge value).
fn secs(units: u64, rate: u64) -> Option<Duration> {
    if rate == 0 {
        return None;
    }
    let nanos = (units % rate) as u128 * 1_000_000_000 / rate as u128;
    Some(Duration::new(units / rate, nanos as u32))
}

/// A box header from `b` (up to 16 bytes) with `avail` bytes left: (kind, header length, size).
/// A size that is smaller than its header or runs past `avail` is refused.
fn parse_hdr(b: &[u8], avail: u64) -> Option<([u8; 4], u64, u64)> {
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
fn boxes(mut b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (kind, head, size) = parse_hdr(b, b.len() as u64)?;
        let payload = &b[head as usize..size as usize];
        b = &b[size as usize..];
        Some((kind, payload))
    })
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).find(|(k, _)| k == kind).map(|(_, p)| p)
}

fn read_at(f: &mut (impl Read + Seek), at: u64, len: u64) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut v = Vec::new();
    f.take(len).read_to_end(&mut v).ok()?;
    (v.len() as u64 == len).then_some(v)
}

/// Walks the top-level boxes by seeking, keeping `moov` and the LAST `moof` (position, size).
fn mp4(f: &mut (impl Read + Seek)) -> Option<Duration> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let (mut at, mut moov, mut moof) = (0u64, None, None);
    while at < end {
        let avail = end - at;
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut h = Vec::new();
        f.by_ref().take(16.min(avail)).read_to_end(&mut h).ok()?;
        let Some((kind, head, size)) = parse_hdr(&h, avail) else {
            break; // a damaged tail: use what was found
        };
        match &kind {
            b"moov" => moov = Some((at + head, size - head)),
            b"moof" => moof = Some((at + head, size - head)),
            _ => {}
        }
        at += size;
    }
    let (at, len) = moov?;
    if len > MOOV_MAX {
        return None;
    }
    let moov = read_at(f, at, len)?;
    if let Some(d) = mvhd_length(&moov) {
        return Some(d);
    }
    let (at, len) = moof?;
    if len > MOOF_MAX {
        return None;
    }
    last_fragment_end(&moov, &read_at(f, at, len)?)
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

/// The end of the last fragment: `tfdt` base time + the durations of its `trun`s, in the
/// timescale of the track whose `traf` it is (the video one when that fragment has it).
fn last_fragment_end(moov: &[u8], moof: &[u8]) -> Option<Duration> {
    let all = tracks(moov);
    // a fragment may hold one track only (one moof per track): any traf of a known track,
    // the video one when the fragment has it
    let (traf, (id, _, scale)) = boxes(moof)
        .filter(|(k, _)| k == b"traf")
        .filter_map(|(_, p)| {
            let id = child(p, b"tfhd").and_then(|t| t.get(4..8)).map(be)?;
            Some((p, *all.iter().find(|t| t.0 == id)?))
        })
        .max_by_key(|(_, t)| t.1)?;
    let trex_default = child(moov, b"mvex")
        .into_iter()
        .flat_map(boxes)
        .filter(|(k, _)| k == b"trex")
        .find(|(_, p)| p.get(4..8).map(be) == Some(id))
        .and_then(|(_, p)| p.get(12..16).map(be));
    let tfhd = child(traf, b"tfhd")?;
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
    let tfdt = child(traf, b"tfdt")?;
    let mut end = match *tfdt.first()? {
        0 => be(tfdt.get(4..8)?),
        _ => be(tfdt.get(4..12)?),
    };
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
            end = end.checked_add(default?.checked_mul(count)?)?;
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
            end = end.checked_add(be(d))?;
        }
    }
    secs(end, scale)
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
        assert!(mp4(&mut Cursor::new(f)).is_some());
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
}
