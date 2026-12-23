//! B-07: what a crash leaves of a Linux MP4. GStreamer's `mp4mux` (`first-moov-then-finalise`)
//! writes the first 2 s as an ordinary movie, then an `mdat` and its `moof` per fragment, and
//! indexes the lot when the recording is stopped. Left unfinished, players stop at 2 s though
//! the media is all there. Repair writes the index it never got to write: one `moov` listing
//! every sample, APPENDED to the file; then ONE 8-byte write turns the old `moov`'s header into
//! a `free` box that reaches to the new one, hiding it and the fragments. A kill before that
//! write leaves a file that plays as the crash left it and is repaired at the next start. No
//! media byte is changed; on any doubt nothing is.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use super::files;
use super::length::{be, boxes, child, next_box, parse_hdr, read_at};

/// The biggest box read into memory.
const BOX_MAX: u64 = 64 << 20;
/// A sample duration no `trun` or default states (`mp4mux` leaves out a fragment's last ones).
const UNKNOWN: u32 = u32::MAX;
/// The sample flag "not a sync sample".
const NON_SYNC: u64 = 0x1_0000;
/// Room to leave on the disk beside the new index.
const SPARE: u64 = 16 << 20;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    at: u64,
    /// 0: not stated, read from where the next sample starts.
    size: u32,
    dur: u32,
    sync: bool,
}

struct Track {
    id: u64,
    video: bool,
    samples: Vec<Sample>,
    /// The durations of `samples` that are stated, summed, and which are not.
    sum: u64,
    open: Vec<usize>,
    /// Video samples whose key frame flag no `trun` or default states.
    unflagged: Vec<usize>,
}

/// An unfinished file, read.
struct Plan {
    /// The old `moov`'s position and payload.
    moov_at: u64,
    moov: Vec<u8>,
    tracks: Vec<Track>,
    len: u64,
    /// Where a box the crash cut off starts that would swallow what is appended after it
    /// differently: closed as an `mdat` "to the end" first.
    open_end: Option<u64>,
}

/// Whether `file` is a crash's leftover that only plays its first seconds: an MP4 whose `moov`
/// lists samples AND announces fragments (`mvex`). A finished one has no `mvex`; Media
/// Foundation's fragmented files list no samples.
pub fn needed(file: &Path) -> bool {
    let unfinished = |f: &mut File| {
        let end = f.seek(SeekFrom::End(0)).ok()?;
        let mut at = 0;
        while at < end {
            let (kind, head, size) = header(f, at, end)?;
            if &kind == b"moov" && size <= BOX_MAX {
                let moov = read_at(f, at + head, size - head)?;
                let listed = boxes(&moov)
                    .filter(|(k, _)| k == b"trak")
                    .any(|(_, t)| table(t).is_some_and(|s| !s.is_empty()));
                return Some(child(&moov, b"mvex").is_some() && listed);
            }
            at += size;
        }
        None
    };
    file.extension().is_some_and(|e| e == "mp4")
        && File::open(file).is_ok_and(|mut f| unfinished(&mut f) == Some(true))
}

/// U-9: an MP4 the crash left before its first index (`mp4mux` writes it 2 s in): no `moov`,
/// so nothing can open or repair it.
pub fn no_index(file: &Path) -> bool {
    let indexless = |f: &mut File| {
        let end = f.seek(SeekFrom::End(0)).ok()?;
        let (kind, _, size) = header(f, 0, end)?;
        let mut at = size;
        while at < end {
            // (a box the crash cut off: nothing after it)
            let Some((kind, _, size)) = header(f, at, end) else {
                break;
            };
            if &kind == b"moov" {
                return Some(false);
            }
            at += size;
        }
        Some(&kind == b"ftyp")
    };
    file.extension().is_some_and(|e| e == "mp4")
        && File::open(file).is_ok_and(|mut f| indexless(&mut f) == Some(true))
}

/// Indexes all of an unfinished recording, in place. A worker's job (it reads every `moof`).
pub fn run(file: &Path) -> Result<(), String> {
    run_with(file, crate::shared::platform::sys::disk::free_bytes(file))
}

fn run_with(file: &Path, free: Option<u64>) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let mut f = File::options()
        .read(true)
        .write(true)
        .open(file)
        .map_err(io)?;
    let writes = prepare(&mut f, free)?;
    // (leftovers are offered newest first: the recording keeps its own time)
    let made = f.metadata().and_then(|m| m.modified()).map_err(io)?;
    files::mark_tried(file).map_err(io)?;
    for (at, bytes) in writes {
        f.seek(SeekFrom::Start(at)).map_err(io)?;
        f.write_all(&bytes).map_err(io)?;
        f.sync_all().map_err(io)?;
    }
    let _ = f.set_modified(made);
    files::unmark_tried(file);
    Ok(())
}

/// What to write, in order, each on the disk before the next. Whatever prefix of it a kill
/// leaves, the file plays as before or whole, and this repairs it.
fn prepare(f: &mut File, free: Option<u64>) -> Result<Vec<(u64, Vec<u8>)>, String> {
    let plan = plan(f).ok_or("the recording's fragments cannot all be read")?;
    let moov = index(&plan.moov, &plan.tracks).ok_or("no index can be written")?;
    let listed = boxes(&moov[8..])
        .filter(|(k, _)| k == b"trak")
        .map(|(_, t)| table(t));
    if !listed.eq(plan.tracks.iter().map(|t| Some(t.samples.clone()))) {
        return Err("the new index does not read back".into());
    }
    let need = moov.len() as u64 + SPARE;
    if free.is_none_or(|free| free < need) {
        return Err(format!("no room: {free:?} free, {need} needed"));
    }
    let mut writes = Vec::new();
    let n = moov.len() as u64;
    // a run killed before its last write left this very index at the end: kept
    let written = plan
        .len
        .checked_sub(n)
        .filter(|&at| read_at(f, at, n).as_ref() == Some(&moov));
    let at = written.unwrap_or_else(|| {
        let mut end = plan.len;
        if let Some(c) = plan.open_end {
            writes.push((c, b"\0\0\0\0mdat".to_vec()));
            end = end.max(c + 8);
        }
        writes.push((end, moov));
        end
    });
    // ponytail: a 32-bit `free`, so files past 4 GiB are refused; a 64-bit header takes a
    // second write over the old `moov`'s first box, which a kill would leave unplayable
    let size = u32::try_from(at - plan.moov_at).map_err(|_| "too large to repair")?;
    writes.push((plan.moov_at, [&size.to_be_bytes()[..], b"free"].concat()));
    Ok(writes)
}

/// The box at `at`: (kind, header length, size). `None`: not whole, or "to the end".
fn header(f: &mut File, at: u64, end: u64) -> Option<([u8; 4], u64, u64)> {
    let (kind, head, size, stated) = next_box(f, at, end)?;
    stated.then_some((kind, head, size))
}

/// The file's samples: the `moov`'s own, then every whole fragment's. After the `moov` come
/// only fragments, each its `mdat` then its `moof`, then at most one box the crash cut off, or
/// what a killed repair appended.
fn plan(f: &mut File) -> Option<Plan> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let (mut at, mut moov, mut stop) = (0, None, None);
    // the first movie's `mdat`, the `mdat` whose `moof` has not come yet, and the fragments
    let (mut first, mut data, mut frags) = (None, None, Vec::new());
    while at < len {
        let Some((kind, head, size)) = header(f, at, len) else {
            stop = Some(at);
            break;
        };
        let body = (at + head, at + size);
        match &kind {
            b"mdat" if first.is_none() => first = Some(body),
            b"mdat" if data.is_none() => data = Some(body),
            b"moof" if moov.is_some() && size <= BOX_MAX => {
                frags.push((data.take()?, read_at(f, body.0, size - head)?));
            }
            b"moov" if moov.is_none() && size <= BOX_MAX => {
                moov = Some((at, read_at(f, body.0, size - head)?));
            }
            b"moov" => {
                stop = Some(at);
                break;
            }
            b"free" => {}
            _ if moov.is_none() && &kind != b"mdat" && &kind != b"moof" => {}
            _ => return None,
        }
        at += size;
    }
    let mut open_end = None;
    if let Some(cut) = stop {
        // only a box being written when the crash came, or our own index: anything else is
        // damage, and a fragment after it must not be left out
        let h = read_at(f, cut, 8.min(len - cut))?;
        let kind = h.get(4..8);
        // (a box being written states more than there is; an `mdat` not yet closed states 0)
        let stated = h.get(..4).map(be);
        let longer = stated.is_some_and(|s| s > len - cut);
        let closed = kind == Some(b"mdat") && stated == Some(0);
        let writing = match kind {
            None | Some(b"moov") => true,
            Some(b"mdat") => longer || closed,
            Some(b"moof" | b"free") => longer,
            _ => false,
        };
        let partial_moof = usize::from(kind == Some(b"moof"));
        if !writing || count_moofs(f, cut, len)? > partial_moof {
            return None;
        }
        open_end = (!closed && kind != Some(b"moov")).then_some(cut);
    }
    let (moov_at, moov) = moov?;
    let mut tracks = samples(&moov, first?, &frags)?;
    key_frames(f, &moov, &mut tracks)?;
    Some(Plan {
        moov_at,
        moov,
        tracks,
        len,
        open_end,
    })
}

/// `mp4mux` leaves many pictures' flags out: whether each is a key frame is read from the
/// picture itself (H.264: an IDR slice, NAL type 5).
fn key_frames(f: &mut File, moov: &[u8], tracks: &mut [Track]) -> Option<()> {
    let traks = boxes(moov).filter(|(k, _)| k == b"trak");
    for ((_, trak), t) in traks.zip(tracks) {
        if t.unflagged.is_empty() {
            continue;
        }
        let stbl = child(child(child(trak, b"mdia")?, b"minf")?, b"stbl")?;
        // `stsd`: 8 bytes, then the `avc1` entry with 78 bytes of fields before its boxes
        let entry = child(child(stbl, b"stsd")?.get(8..)?, b"avc1")?;
        let width = (child(entry.get(78..)?, b"avcC")?.get(4)? & 3) as u64 + 1;
        for &i in &t.unflagged {
            let s = &mut t.samples[i];
            let (mut at, end) = (s.at, s.at + s.size as u64);
            s.sync = false;
            while at + width < end {
                let nal = read_at(f, at, width + 1)?;
                let kind = nal[width as usize] & 0x1f;
                // (the first slice says it: 5 an IDR's, 1 to 4 any other's)
                if (1..=5).contains(&kind) {
                    s.sync = kind == 5;
                    break;
                }
                at = at.checked_add(width + be(&nal[..width as usize]))?;
            }
        }
    }
    Some(())
}

/// How often the four bytes "moof" appear from `at` on.
fn count_moofs(f: &mut File, mut at: u64, end: u64) -> Option<usize> {
    let mut found = 0;
    while at < end {
        // (3 bytes into the next chunk: a match across the edge counts once)
        let chunk = read_at(f, at, (end - at).min((1 << 20) + 3))?;
        found += chunk.windows(4).filter(|w| w == b"moof").count();
        at += 1 << 20;
    }
    Some(found)
}

/// Every track's samples, each `mdat`'s tiled by its samples exactly.
fn samples(moov: &[u8], first: (u64, u64), frags: &[((u64, u64), Vec<u8>)]) -> Option<Vec<Track>> {
    whole(moov)?;
    let mut tracks = Vec::new();
    for (_, trak) in boxes(moov).filter(|(k, _)| k == b"trak") {
        let tkhd = child(trak, b"tkhd")?;
        let id = field(tkhd, if *tkhd.first()? == 1 { 20 } else { 12 }, 4)?;
        let video = child(child(trak, b"mdia")?, b"hdlr")?.get(8..12) == Some(b"vide");
        let samples = table(trak)?;
        tracks.push(Track {
            id,
            video,
            sum: samples.iter().map(|s| s.dur as u64).sum(),
            samples,
            open: Vec::new(),
            unflagged: Vec::new(),
        });
    }
    let all = |t: &[Track]| t.iter().map(|t| 0..t.samples.len()).collect::<Vec<_>>();
    let listed = all(&tracks);
    tile(&mut tracks, &listed, first)?;
    let mvex = child(moov, b"mvex")?;
    if frags.is_empty() {
        return None;
    }
    for (mdat, moof) in frags {
        let before: Vec<usize> = tracks.iter().map(|t| t.samples.len()).collect();
        for (kind, traf) in whole(moof)? {
            if &kind == b"traf" {
                fragment(&mut tracks, mvex, traf)?;
            }
        }
        let new: Vec<_> = (tracks.iter().zip(before))
            .map(|(t, n)| n..t.samples.len())
            .collect();
        tile(&mut tracks, &new, *mdat)?;
    }
    // the last fragment's unstated durations: as the sample before
    for t in &mut tracks {
        for &i in &t.open {
            t.samples[i].dur = i.checked_sub(1).map_or(0, |p| t.samples[p].dur);
        }
    }
    Some(tracks)
}

/// The boxes of `b`, only if they fill it exactly.
fn whole(b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    let (mut rest, mut out) = (b, Vec::new());
    while !rest.is_empty() {
        if be(rest.get(..4)?) == 0 {
            return None;
        }
        let (kind, head, size) = parse_hdr(rest, rest.len() as u64)?;
        out.push((kind, &rest[head as usize..size as usize]));
        rest = &rest[size as usize..];
    }
    Some(out)
}

/// The `n` bytes at `at`, as a number.
fn field(b: &[u8], at: usize, n: usize) -> Option<u64> {
    b.get(at..at.checked_add(n)?).map(be)
}

/// Sample table `name`'s entries, `words` 32-bit values each (the count is at `head - 4`).
fn entries<'a>(stbl: &'a [u8], name: &[u8; 4], head: usize, words: usize) -> Option<Vec<&'a [u8]>> {
    let b = child(stbl, name)?;
    let n = field(b, head - 4, 4)? as usize;
    let body = b.get(head..)?;
    (body.len() == n.checked_mul(words * 4)?).then(|| body.chunks_exact(words * 4).collect())
}

/// The samples a `trak`'s tables list.
fn table(trak: &[u8]) -> Option<Vec<Sample>> {
    let stbl = child(child(child(trak, b"mdia")?, b"minf")?, b"stbl")?;
    let word = |e: &[u8], i: usize| be(&e[i * 4..i * 4 + 4]) as u32;
    let stsz = child(stbl, b"stsz")?;
    let (same, count) = (field(stsz, 4, 4)? as u32, field(stsz, 8, 4)? as usize);
    // (every size listed, or one for all: `mp4mux`'s silent sound)
    let sizes: Vec<u32> = match same {
        0 => entries(stbl, b"stsz", 12, 1)?
            .iter()
            .map(|e| word(e, 0))
            .collect(),
        _ if count <= (BOX_MAX / 8) as usize => vec![same; count],
        _ => return None,
    };
    let mut out: Vec<Sample> = (sizes.iter())
        .map(|&size| Sample {
            at: 0,
            size,
            dur: UNKNOWN,
            sync: child(stbl, b"stss").is_none(),
        })
        .collect();
    if out.iter().any(|s| s.size == 0) {
        return None;
    }
    // runs of (sample count, value)
    let mut spread = |name, set: fn(&mut Sample, u32)| {
        let mut i = 0usize;
        for e in entries(stbl, name, 8, 2)? {
            let n = word(e, 0) as usize;
            let run = out.get_mut(i..i.checked_add(n)?)?;
            run.iter_mut().for_each(|s| set(s, word(e, 1)));
            i += n;
        }
        (i == out.len()).then_some(())
    };
    spread(b"stts", |s, v| s.dur = v)?;
    // (`ctts`: B-frames, which this never records)
    if child(stbl, b"ctts").is_some() {
        return None;
    }
    if child(stbl, b"stss").is_some() {
        let mut last = 0;
        for e in entries(stbl, b"stss", 8, 1)? {
            let n = word(e, 0);
            if n <= last {
                return None;
            }
            out.get_mut(n as usize - 1)?.sync = true;
            last = n;
        }
    }
    // chunks: their positions, and how many samples each holds
    let chunks: Vec<u64> = match child(stbl, b"stco") {
        Some(_) => entries(stbl, b"stco", 8, 1)?
            .iter()
            .map(|e| be(e))
            .collect(),
        None => entries(stbl, b"co64", 8, 2)?
            .iter()
            .map(|e| be(e))
            .collect(),
    };
    let per = entries(stbl, b"stsc", 8, 3)?;
    let (mut i, mut run) = (0, 0);
    for (chunk, &(mut at)) in chunks.iter().enumerate() {
        while per
            .get(run + 1)
            .is_some_and(|e| word(e, 0) as usize <= chunk + 1)
        {
            run += 1;
        }
        for _ in 0..word(per.get(run)?, 1) {
            let s = out.get_mut(i)?;
            s.at = at;
            at = at.checked_add(s.size as u64)?;
            i += 1;
        }
    }
    (i == out.len()).then_some(out)
}

/// Adds one `traf`'s samples to its track.
fn fragment(tracks: &mut [Track], mvex: &[u8], traf: &[u8]) -> Option<()> {
    let boxes_of = whole(traf)?;
    let of = |name: &[u8; 4]| boxes_of.iter().find(|(k, _)| k == name).map(|b| b.1);
    let tfhd = of(b"tfhd")?;
    let flags = field(tfhd, 1, 3)?;
    let states_flags = flags & 0x20 != 0;
    let id = field(tfhd, 4, 4)?;
    let track = tracks.iter_mut().find(|t| t.id == id)?;
    let trex = boxes(mvex)
        .find(|(k, b)| k == b"trex" && field(b, 4, 4) == Some(id))?
        .1;
    // what the fragment states nowhere else: description, duration, size, flags
    let mut default = [0u64; 4];
    for (i, d) in default.iter_mut().enumerate() {
        *d = field(trex, 8 + i * 4, 4)?;
    }
    let mut at = 8;
    let mut next = |n: usize| {
        at += n;
        field(tfhd, at - n, n)
    };
    // 0x1 the data's position, 0x20000 "from the moof" (never `mp4mux`'s: refused)
    if flags & !0x3b != 0 || flags & 0x1 == 0 {
        return None;
    }
    let base = next(8)?;
    for (i, bit) in [0x2, 0x8, 0x10, 0x20].into_iter().enumerate() {
        if flags & bit != 0 {
            default[i] = next(4)?;
        }
    }
    let [description, dur, size, sample_flags] = default;
    if at != tfhd.len() || description != 1 {
        return None;
    }
    // the fragment's start time says how long the unstated samples before it were
    let tfdt = of(b"tfdt")?;
    let start = field(tfdt, 4, if *tfdt.first()? == 1 { 8 } else { 4 })?;
    settle(track, start)?;
    for &(kind, trun) in &boxes_of {
        match &kind {
            b"tfhd" | b"tfdt" => continue,
            b"trun" => {}
            _ => return None,
        }
        let flags = field(trun, 1, 3)?;
        let count = field(trun, 4, 4)?;
        // data offset (needed), first sample's flags; duration, size, flags, offset each
        if flags & !0xf05 != 0 || flags & 0x1 == 0 {
            return None;
        }
        let mut p = 8;
        let mut next = || {
            p += 4;
            field(trun, p - 4, 4)
        };
        let mut pos = base.checked_add_signed(next()? as u32 as i32 as i64)?;
        let first = match flags & 0x4 {
            0 => None,
            _ => Some(next()?),
        };
        // (a sample takes 4 bytes of the box or of the `mdat`: no count beyond this is real)
        // (an empty run is a zeroed one: its sample would be swallowed by the size before)
        if count == 0 || count > BOX_MAX / 4 {
            return None;
        }
        for i in 0..count {
            let mut own = |bit: u64| match flags & bit {
                0 => Some(None),
                _ => next().map(Some),
            };
            let d = own(0x100)?.unwrap_or(if dur == 0 { UNKNOWN as u64 } else { dur });
            let stated = own(0x200)?.or((size != 0).then_some(size));
            let of_sample = own(0x400)?.or(first.filter(|_| i == 0));
            // (a composition offset: B-frames, which this never records)
            if own(0x800)?.unwrap_or(0) != 0 {
                return None;
            }
            // a size of 0, or one unstated where the run's next sample needs it: no
            if stated == Some(0) || (stated.is_none() && count != 1) {
                return None;
            }
            let size = stated.unwrap_or(0) as u32;
            // (the `trex`'s flags, all zero, state nothing)
            let stated = of_sample.or(states_flags.then_some(sample_flags));
            match d as u32 {
                UNKNOWN => track.open.push(track.samples.len()),
                d => track.sum += d as u64,
            }
            if stated.is_none() && track.video {
                track.unflagged.push(track.samples.len());
            }
            track.samples.push(Sample {
                at: pos,
                size,
                dur: d as u32,
                sync: stated.is_none_or(|f| f & NON_SYNC == 0),
            });
            pos = pos.checked_add(size as u64)?;
        }
        if p != trun.len() {
            return None;
        }
    }
    Some(())
}

/// Makes a track's samples so far end at `start`, the next fragment's `tfdt`: the durations
/// not stated share what is left; else the last one takes the difference (a pause, rounding).
fn settle(t: &mut Track, start: u64) -> Option<()> {
    if t.open.is_empty() {
        let last = t.samples.last_mut()?;
        // (earlier than the last sample's own start: not this file's time)
        let dur = (start + last.dur as u64).checked_sub(t.sum)?;
        last.dur = u32::try_from(dur).ok()?;
    } else {
        let mut left = start.checked_sub(t.sum)?;
        let mut unknown = t.open.len() as u64;
        for i in t.open.drain(..) {
            t.samples[i].dur = u32::try_from(left / unknown).ok()?;
            left -= t.samples[i].dur as u64;
            unknown -= 1;
        }
    }
    t.sum = start;
    Some(())
}

/// The samples `new` (a range per track) fill `mdat`, one after another; a size not stated is
/// what lies between.
fn tile(tracks: &mut [Track], new: &[std::ops::Range<usize>], mdat: (u64, u64)) -> Option<()> {
    let mut order: Vec<(u64, usize, usize)> = Vec::new();
    for (t, range) in new.iter().enumerate() {
        order.extend(range.clone().map(|i| (tracks[t].samples[i].at, t, i)));
    }
    order.sort_unstable();
    let mut pos = mdat.0;
    for (k, &(at, t, i)) in order.iter().enumerate() {
        let s = &mut tracks[t].samples[i];
        if at != pos {
            return None;
        }
        if s.size == 0 {
            let end = order.get(k + 1).map_or(mdat.1, |n| n.0);
            s.size = u32::try_from(end.checked_sub(at)?)
                .ok()
                .filter(|&n| n > 0)?;
        }
        pos = at.checked_add(s.size as u64)?;
    }
    (pos == mdat.1).then_some(())
}

fn bx(kind: &[u8; 4], body: &[u8]) -> Option<Vec<u8>> {
    let size = u32::try_from(body.len() + 8).ok()?;
    Some([&size.to_be_bytes()[..], kind, body].concat())
}

/// A sample table: version and flags, the entry count, the values.
fn full(kind: &[u8; 4], head: &[u32], count: usize, values: &[u8]) -> Option<Vec<u8>> {
    let mut b = vec![0; 4];
    head.iter().for_each(|w| b.extend(w.to_be_bytes()));
    b.extend(u32::try_from(count).ok()?.to_be_bytes());
    b.extend(values);
    bx(kind, &b)
}

/// Equal neighbours as (count, value).
fn runs(values: impl Iterator<Item = u32>) -> (usize, Vec<u8>) {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for v in values {
        match runs.last_mut() {
            Some(r) if r.1 == v => r.0 += 1,
            _ => runs.push((1, v)),
        }
    }
    let bytes = runs
        .iter()
        .flat_map(|r| [r.0.to_be_bytes(), r.1.to_be_bytes()]);
    (runs.len(), bytes.flatten().collect())
}

/// The new tables, after the old `stsd` (and whatever else is not a table of samples).
fn stbl(old: &[u8], samples: &[Sample]) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    for (kind, body) in whole(old)? {
        if !matches!(
            &kind,
            b"stts" | b"ctts" | b"stss" | b"stsc" | b"stsz" | b"stco" | b"co64"
        ) {
            b.extend(bx(&kind, body)?);
        }
    }
    let n = samples.len();
    let (count, values) = runs(samples.iter().map(|s| s.dur));
    b.extend(full(b"stts", &[], count, &values)?);
    if samples.iter().any(|s| !s.sync) {
        let keys: Vec<u8> = (samples.iter().zip(1u32..))
            .filter(|(s, _)| s.sync)
            .flat_map(|(_, i)| i.to_be_bytes())
            .collect();
        b.extend(full(b"stss", &[], keys.len() / 4, &keys)?);
    }
    // ponytail: a chunk per sample (8 bytes each, a few MB an hour); group them if it matters
    b.extend(full(
        b"stsc",
        &[],
        1,
        &[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1],
    )?);
    let sizes: Vec<u8> = samples.iter().flat_map(|s| s.size.to_be_bytes()).collect();
    b.extend(full(b"stsz", &[0], n, &sizes)?);
    let places: Vec<u8> = samples.iter().flat_map(|s| s.at.to_be_bytes()).collect();
    b.extend(full(b"co64", &[], n, &places)?);
    Some(b)
}

/// Writes `value` over the duration of a `mvhd` / `mdhd` (`at` 16 or 24) or `tkhd` (20, 28).
fn lasting(b: &[u8], v0: usize, v1: usize, value: u64) -> Option<Vec<u8>> {
    let mut b = b.to_vec();
    match *b.first()? {
        1 => b.get_mut(v1..v1 + 8)?.copy_from_slice(&value.to_be_bytes()),
        _ => b
            .get_mut(v0..v0 + 4)?
            .copy_from_slice(&u32::try_from(value).ok()?.to_be_bytes()),
    }
    Some(b)
}

fn scale_of(header: &[u8]) -> Option<u64> {
    field(header, if *header.first()? == 1 { 20 } else { 12 }, 4).filter(|&s| s > 0)
}

/// The old `moov` with every sample listed, durations set, edit lists opened, no `mvex`.
fn index(moov: &[u8], tracks: &[Track]) -> Option<Vec<u8>> {
    let movie = scale_of(child(moov, b"mvhd")?)?;
    let (mut traks, mut longest, mut out) = (tracks.iter(), 0, Vec::new());
    for (kind, body) in whole(moov)? {
        match &kind {
            b"mvex" => {}
            b"trak" => {
                let (trak, lasts) = trak(body, &traks.next()?.samples, movie)?;
                longest = longest.max(lasts);
                out.push((kind, trak));
            }
            _ => out.push((kind, body.to_vec())),
        }
    }
    let mut b = Vec::new();
    for (kind, mut body) in out {
        if &kind == b"mvhd" {
            body = lasting(&body, 16, 24, longest)?;
        }
        b.extend(bx(&kind, &body)?);
    }
    bx(b"moov", &b)
}

/// A new `trak`, and how long it lasts in the movie's time.
fn trak(old: &[u8], samples: &[Sample], movie: u64) -> Option<(Vec<u8>, u64)> {
    let mdia = child(old, b"mdia")?;
    let scale = scale_of(child(mdia, b"mdhd")?)?;
    let media: u64 = samples.iter().map(|s| s.dur as u64).sum();
    let in_movie = |units: u64| units.checked_mul(movie).map(|u| u / scale);
    let mut lasts = in_movie(media)?;
    // an edit list: an empty edit is the A/V offset, the last one is the media
    let mut edits = None;
    if let Some(elst) = child(old, b"edts").and_then(|e| child(e, b"elst")) {
        let width = if *elst.first()? == 1 { 8 } else { 4 };
        let n = field(elst, 4, 4)? as usize;
        let entry = width * 2 + 4;
        if elst.len() != 8usize.checked_add(n.checked_mul(entry)?)? {
            return None;
        }
        let last = 8 + n.checked_sub(1)? * entry;
        let from = field(elst, last + width, width)?;
        let mut elst = elst.to_vec();
        let length = in_movie(media.checked_sub(from)?)?.to_be_bytes();
        elst[last..last + width].copy_from_slice(&length[8 - width..]);
        lasts = 0;
        for i in 0..n {
            lasts += field(&elst, 8 + i * entry, width)?;
        }
        edits = Some(bx(b"edts", &bx(b"elst", &elst)?)?);
    }
    let mut out = Vec::new();
    for (kind, body) in whole(old)? {
        match &kind {
            b"tkhd" => out.extend(bx(&kind, &lasting(body, 20, 28, lasts)?)?),
            b"edts" => out.extend(edits.take()?),
            b"mdia" => {
                let mut new = Vec::new();
                for (kind, body) in whole(body)? {
                    match &kind {
                        b"mdhd" => new.extend(bx(&kind, &lasting(body, 16, 24, media)?)?),
                        b"minf" => {
                            let mut minf = Vec::new();
                            for (kind, body) in whole(body)? {
                                match &kind {
                                    b"stbl" => minf.extend(bx(&kind, &stbl(body, samples)?)?),
                                    _ => minf.extend(bx(&kind, body)?),
                                }
                            }
                            new.extend(bx(&kind, &minf)?);
                        }
                        _ => new.extend(bx(&kind, body)?),
                    }
                }
                out.extend(bx(&kind, &new)?);
            }
            _ => out.extend(bx(&kind, body)?),
        }
    }
    Some((out, lasts))
}

#[cfg(test)]
pub(crate) mod tests;
