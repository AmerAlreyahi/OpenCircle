//! GStreamer from `libgstreamer-1.0.so.0`, loaded at run time with `dlopen` (Linux): nothing
//! is linked, a PC without it just has no ScreenCast stream and no recording. Two users: the
//! ScreenCast portal's frames (`capture::screencast`: pipewiresrc -> appsink) and the recorder's
//! encoder (`encode::gst`: appsrc -> encoder -> muxer -> file).
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::shared::platform::encode::NO_H264;

use gtk::glib;

/// The few GStreamer calls we need.
pub(crate) struct Gst {
    parse_launch: unsafe extern "C" fn(*const c_char, *mut *mut glib::ffi::GError) -> *mut c_void,
    bin_get_by_name: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    set_state: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    sample_get_buffer: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    sample_get_caps: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    caps_get_structure: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
    structure_get_int: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> c_int,
    buffer_map: unsafe extern "C" fn(*mut c_void, *mut MapInfo, c_int) -> c_int,
    buffer_unmap: unsafe extern "C" fn(*mut c_void, *mut MapInfo),
    buffer_new_allocate: unsafe extern "C" fn(*mut c_void, usize, *mut c_void) -> *mut c_void,
    element_get_bus: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    bus_timed_pop_filtered: unsafe extern "C" fn(*mut c_void, u64, c_int) -> *mut c_void,
    message_parse_error:
        unsafe extern "C" fn(*mut c_void, *mut *mut glib::ffi::GError, *mut *mut c_char),
    pub(crate) mini_object_unref: unsafe extern "C" fn(*mut c_void),
    object_unref: unsafe extern "C" fn(*mut c_void),
    factory_find: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    query_position: unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int,
    seek_simple: unsafe extern "C" fn(*mut c_void, c_int, c_int, i64) -> c_int,
    element_seek:
        unsafe extern "C" fn(*mut c_void, f64, c_int, c_int, c_int, i64, c_int, i64) -> c_int,
    get_state: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int, u64) -> c_int,
    structure_get_fraction:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int, *mut c_int) -> c_int,
    factory_list: unsafe extern "C" fn(u64, u32) -> *mut glib::ffi::GList,
    factory_can_sink: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    caps_from_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    caps_to_string: unsafe extern "C" fn(*mut c_void) -> *mut c_char,
    feature_list_free: unsafe extern "C" fn(*mut glib::ffi::GList),
    element_get_static_pad: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pad_get_current_caps: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pad_add_probe: unsafe extern "C" fn(
        *mut c_void,
        c_int,
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> c_int,
        *mut c_void,
        unsafe extern "C" fn(*mut c_void),
    ) -> libc::c_ulong,
}

/// GstMapInfo (ABI-stable since GStreamer 1.0).
#[repr(C)]
struct MapInfo {
    memory: *mut c_void,
    flags: c_int,
    data: *mut u8,
    size: usize,
    maxsize: usize,
    user_data: [*mut c_void; 4],
    reserved: [*mut c_void; 4],
}

const STATE_NULL: c_int = 1;
const STATE_PAUSED: c_int = 3;
const STATE_PLAYING: c_int = 4;
const FORMAT_TIME: c_int = 3;
const SEEK_FLAG_FLUSH: c_int = 1;
/// GstSeekFlags: ACCURATE (the exact target, not the nearest keyframe) and KEY_UNIT (the nearest
/// keyframe: quick); SNAP_BEFORE with KEY_UNIT lands on the keyframe at or before the target.
const SEEK_FLAG_ACCURATE: c_int = 2;
const SEEK_FLAG_KEY_UNIT: c_int = 4;
const SEEK_FLAG_SNAP_BEFORE: c_int = 32;
const SEEK_KEYFRAME_BEFORE: c_int = SEEK_FLAG_FLUSH | SEEK_FLAG_KEY_UNIT | SEEK_FLAG_SNAP_BEFORE;
const SEEK_TYPE_SET: c_int = 1;
const STATE_CHANGE_FAILURE: c_int = 0;
const STATE_CHANGE_ASYNC: c_int = 2;
const PAD_PROBE_TYPE_BUFFER: c_int = 1 << 4;
const PAD_PROBE_REMOVE: c_int = 2;
const MAP_READ: c_int = 1;
const MAP_WRITE: c_int = 2;
const MESSAGE_EOS: c_int = 1;
const MESSAGE_ERROR: c_int = 2;
// The two offsets below are those of a 64-bit build: another pointer width would put the fields
// elsewhere, so it does not build.
#[cfg(not(target_pointer_width = "64"))]
compile_error!("the GStreamer struct offsets of platform::gst are for 64-bit targets");
const _: () = assert!(std::mem::size_of::<usize>() == 8 && std::mem::size_of::<u64>() == 8);

/// Offsets in the public GstBuffer / GstMessage structs (64-bit): pts; the message type.
const BUFFER_PTS: usize = 72;
const MESSAGE_TYPE: usize = 64;

impl Gst {
    /// Loaded and initialised once; `None` without GStreamer.
    pub(crate) fn get() -> Option<&'static Gst> {
        static GST: OnceLock<Option<Gst>> = OnceLock::new();
        GST.get_or_init(Gst::load).as_ref()
    }

    /// Whether the element `name` is installed (a plugin may be missing).
    pub(crate) fn has(&self, name: &str) -> bool {
        let Ok(name) = CString::new(name) else {
            return false;
        };
        // SAFETY: a plain lookup; the factory it returns is ours to unref.
        unsafe {
            let factory = (self.factory_find)(name.as_ptr());
            if factory.is_null() {
                return false;
            }
            (self.object_unref)(factory);
        }
        true
    }

    // (each symbol's type is the field or binding it lands in)
    #[allow(clippy::missing_transmute_annotations)]
    fn load() -> Option<Gst> {
        // SAFETY: dlopen by name; the handle is kept open (never closed), so the
        // symbols stay valid for the process. Each is cast to its C signature.
        unsafe {
            let lib = libc::dlopen(c"libgstreamer-1.0.so.0".as_ptr(), libc::RTLD_NOW);
            if lib.is_null() {
                return None;
            }
            let sym = |name: &CStr| {
                let p = libc::dlsym(lib, name.as_ptr());
                (!p.is_null()).then_some(p)
            };
            macro_rules! f {
                ($name:literal) => {
                    std::mem::transmute::<*mut c_void, _>(sym($name)?)
                };
            }
            let init: unsafe extern "C" fn(*mut c_int, *mut c_void, *mut c_void) -> c_int =
                f!(c"gst_init_check");
            let gst = Gst {
                parse_launch: f!(c"gst_parse_launch"),
                bin_get_by_name: f!(c"gst_bin_get_by_name"),
                set_state: f!(c"gst_element_set_state"),
                sample_get_buffer: f!(c"gst_sample_get_buffer"),
                sample_get_caps: f!(c"gst_sample_get_caps"),
                caps_get_structure: f!(c"gst_caps_get_structure"),
                structure_get_int: f!(c"gst_structure_get_int"),
                buffer_map: f!(c"gst_buffer_map"),
                buffer_unmap: f!(c"gst_buffer_unmap"),
                buffer_new_allocate: f!(c"gst_buffer_new_allocate"),
                element_get_bus: f!(c"gst_element_get_bus"),
                bus_timed_pop_filtered: f!(c"gst_bus_timed_pop_filtered"),
                message_parse_error: f!(c"gst_message_parse_error"),
                mini_object_unref: f!(c"gst_mini_object_unref"),
                object_unref: f!(c"gst_object_unref"),
                factory_find: f!(c"gst_element_factory_find"),
                query_position: f!(c"gst_element_query_position"),
                seek_simple: f!(c"gst_element_seek_simple"),
                element_seek: f!(c"gst_element_seek"),
                get_state: f!(c"gst_element_get_state"),
                structure_get_fraction: f!(c"gst_structure_get_fraction"),
                factory_list: f!(c"gst_element_factory_list_get_elements"),
                factory_can_sink: f!(c"gst_element_factory_can_sink_any_caps"),
                caps_from_string: f!(c"gst_caps_from_string"),
                caps_to_string: f!(c"gst_caps_to_string"),
                feature_list_free: f!(c"gst_plugin_feature_list_free"),
                element_get_static_pad: f!(c"gst_element_get_static_pad"),
                pad_get_current_caps: f!(c"gst_pad_get_current_caps"),
                pad_add_probe: f!(c"gst_pad_add_probe"),
            };
            if init(
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) == 0
            {
                return None;
            }
            Some(gst)
        }
    }

    /// `line` parsed (not started): the pipeline, or GStreamer's own words why not.
    fn parse(&'static self, line: &str) -> Result<*mut c_void, String> {
        let line = CString::new(line).map_err(|_| "GStreamer: a NUL in the pipeline")?;
        // SAFETY: plain GStreamer C API use; the pipeline of a failed parse is unreffed.
        unsafe {
            let mut error = std::ptr::null_mut();
            let pipe = (self.parse_launch)(line.as_ptr(), &mut error);
            if !error.is_null() {
                let why = CStr::from_ptr((*error).message)
                    .to_string_lossy()
                    .into_owned();
                glib::ffi::g_error_free(error);
                if !pipe.is_null() {
                    (self.object_unref)(pipe);
                }
                return Err(format!("GStreamer: {why}"));
            }
            match pipe.is_null() {
                true => Err("GStreamer: no pipeline".into()),
                false => Ok(pipe),
            }
        }
    }

    /// `line` parsed and playing, its appsink named `sink`; stopped and freed when the `Pipe` goes.
    pub(crate) fn launch(&'static self, line: &str) -> Result<Pipe, String> {
        let pipe = self.parse(line)?;
        // SAFETY: `pipe` is a live pipeline; what is taken is unreffed (`Pipe::drop`).
        unsafe {
            let sink = (self.bin_get_by_name)(pipe, c"sink".as_ptr());
            let pipe = Pipe {
                gst: self,
                pipe,
                sink,
            };
            if sink.is_null() {
                return Err("GStreamer: no sink".into());
            }
            (self.set_state)(pipe.pipe, STATE_PLAYING);
            Ok(pipe)
        }
    }

    /// `take` over the sample's mapped bytes and its width and height.
    /// SAFETY: `sample` is a live GstSample.
    pub(crate) unsafe fn read<T>(
        &self,
        sample: *mut c_void,
        take: impl FnOnce(&[u8], u32, u32) -> Result<T, String>,
    ) -> Result<T, String> {
        unsafe {
            let caps = (self.sample_get_caps)(sample);
            let buffer = (self.sample_get_buffer)(sample);
            if caps.is_null() || buffer.is_null() {
                return Err("empty frame".into());
            }
            let s = (self.caps_get_structure)(caps, 0);
            let (mut w, mut h) = (0, 0);
            (self.structure_get_int)(s, c"width".as_ptr(), &mut w);
            (self.structure_get_int)(s, c"height".as_ptr(), &mut h);
            let mut map: MapInfo = std::mem::zeroed();
            if (self.buffer_map)(buffer, &mut map, MAP_READ) == 0 {
                return Err("frame not readable".into());
            }
            let bytes = std::slice::from_raw_parts(map.data, map.size);
            let taken = take(bytes, w.max(0) as u32, h.max(0) as u32);
            (self.buffer_unmap)(buffer, &mut map);
            taken
        }
    }
}

/// A playing pipeline and its appsink; stopped and freed on drop.
pub(crate) struct Pipe {
    pub(crate) gst: &'static Gst,
    pipe: *mut c_void,
    sink: *mut c_void,
}

// SAFETY: GStreamer objects are thread-safe; a `Pipe` is used by one thread at a time.
unsafe impl Send for Pipe {}

impl Pipe {
    /// The sink's next sample within `wait` (null: none came; the caller unrefs it).
    pub(crate) fn pull(&self, wait: Duration) -> *mut c_void {
        self.gst.pull_sample(self.sink, wait)
    }

    /// The stream ended (the user stopped sharing in the desktop's menu).
    pub(crate) fn ended(&self) -> bool {
        sink_ended(self.sink)
    }
}

/// Whether the appsink `sink` has reached the end of its stream.
fn sink_ended(sink: *mut c_void) -> bool {
    let mut eos: glib::ffi::gboolean = 0;
    // SAFETY: a live appsink; "eos" is its boolean property, the list ends with NULL.
    unsafe {
        glib::gobject_ffi::g_object_get(
            sink as *mut _,
            c"eos".as_ptr(),
            &mut eos as *mut glib::ffi::gboolean,
            std::ptr::null::<c_char>(),
        );
    }
    eos != 0
}

impl Gst {
    /// The appsink's next sample within `wait` (null: none came; the caller unrefs it).
    fn pull_sample(&self, sink: *mut c_void, wait: Duration) -> *mut c_void {
        let mut sample: *mut c_void = std::ptr::null_mut();
        // SAFETY: `sink` is a live appsink.
        unsafe {
            glib::gobject_ffi::g_signal_emit_by_name(
                sink as *mut _,
                c"try-pull-sample".as_ptr(),
                wait.as_nanos() as u64,
                &mut sample as *mut *mut c_void,
            );
        }
        sample
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: ours from `launch`, freed once.
        unsafe {
            (self.gst.set_state)(self.pipe, STATE_NULL);
            if !self.sink.is_null() {
                (self.gst.object_unref)(self.sink);
            }
            (self.gst.object_unref)(self.pipe);
        }
    }
}

/// One decoded buffer (an appsink's sample), unreffed on drop.
pub(crate) struct Sample {
    gst: &'static Gst,
    raw: *mut c_void,
}

impl Sample {
    /// When the buffer starts in the file's own time; none when it carries no time.
    pub(crate) fn pts(&self) -> Option<Duration> {
        // SAFETY: a live sample; its buffer is borrowed, the pts is read at the public offset.
        unsafe {
            let buf = (self.gst.sample_get_buffer)(self.raw);
            if buf.is_null() {
                return None;
            }
            let pts = buf.cast::<u8>().add(BUFFER_PTS).cast::<u64>().read();
            (pts != u64::MAX).then(|| Duration::from_nanos(pts))
        }
    }

    /// How long the buffer is shown; none when it carries no length.
    pub(crate) fn duration(&self) -> Option<Duration> {
        // SAFETY: a live sample; its buffer is borrowed, the duration is read at the public offset.
        unsafe {
            let buf = (self.gst.sample_get_buffer)(self.raw);
            if buf.is_null() {
                return None;
            }
            let len = buf.cast::<u8>().add(BUFFER_PTS + 16).cast::<u64>().read();
            (len != u64::MAX).then(|| Duration::from_nanos(len))
        }
    }

    /// When the buffer must be decoded, in the file's own time; none when it carries none.
    pub(crate) fn dts(&self) -> Option<Duration> {
        // SAFETY: a live sample; its buffer is borrowed, the dts is read at the public offset.
        unsafe {
            let buf = (self.gst.sample_get_buffer)(self.raw);
            if buf.is_null() {
                return None;
            }
            let dts = buf.cast::<u8>().add(BUFFER_PTS + 8).cast::<u64>().read();
            (dts != u64::MAX).then(|| Duration::from_nanos(dts))
        }
    }

    /// A video buffer's width, height and whole frames per second (30 when the caps give none).
    pub(crate) fn video_caps(&self) -> (u32, u32, u32) {
        let (mut w, mut h, mut num, mut den) = (0, 0, 0, 0);
        // SAFETY: a live sample; the caps and structure are borrowed from it.
        unsafe {
            let caps = (self.gst.sample_get_caps)(self.raw);
            if !caps.is_null() {
                let s = (self.gst.caps_get_structure)(caps, 0);
                (self.gst.structure_get_int)(s, c"width".as_ptr(), &mut w);
                (self.gst.structure_get_int)(s, c"height".as_ptr(), &mut h);
                (self.gst.structure_get_fraction)(s, c"framerate".as_ptr(), &mut num, &mut den);
            }
        }
        let fps = if num > 0 && den > 0 { num / den } else { 30 };
        (w.max(0) as u32, h.max(0) as u32, fps.clamp(1, 120) as u32)
    }

    /// The buffer is not a keyframe (GST_BUFFER_FLAG_DELTA_UNIT, bit 13 of the mini object's flags).
    pub(crate) fn is_delta(&self) -> bool {
        // SAFETY: a live sample; its buffer is borrowed, the flags are read at the public offset.
        unsafe {
            let buf = (self.gst.sample_get_buffer)(self.raw);
            !buf.is_null() && buf.cast::<u8>().add(16).cast::<u32>().read() & (1 << 13) != 0
        }
    }

    /// The sample's caps as text (to build the muxer side's source with the same caps).
    pub(crate) fn caps_text(&self) -> Option<String> {
        // SAFETY: a live sample; the caps are borrowed, the text is ours and freed.
        unsafe {
            let caps = (self.gst.sample_get_caps)(self.raw);
            if caps.is_null() {
                return None;
            }
            let text = (self.gst.caps_to_string)(caps);
            if text.is_null() {
                return None;
            }
            let own = CStr::from_ptr(text).to_string_lossy().into_owned();
            glib::ffi::g_free(text as *mut c_void);
            Some(own)
        }
    }

    /// `take` over the buffer's bytes (none when they cannot be read).
    pub(crate) fn bytes<T>(&self, take: impl FnOnce(&[u8]) -> T) -> Option<T> {
        // SAFETY: a live sample.
        unsafe { self.gst.read(self.raw, |b, _, _| Ok(take(b))) }.ok()
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        // SAFETY: ours from `Decode::pull`, freed once.
        unsafe { (self.gst.mini_object_unref)(self.raw) };
    }
}

/// A playing decode pipeline ending in up to two appsinks, `vsink` (picture) and `asink`
/// (sound); stopped and freed on drop.
pub(crate) struct Decode {
    gst: &'static Gst,
    pipe: *mut c_void,
    /// picture, sound (null when the line has none)
    sinks: [*mut c_void; 2],
}

// SAFETY: as `Pipe`.
unsafe impl Send for Decode {}

impl Gst {
    /// `line` parsed and playing; the sinks it names `vsink` / `asink` are pulled with `Decode`.
    pub(crate) fn decode(&'static self, line: &str) -> Result<Decode, String> {
        let pipe = self.parse(line)?;
        // SAFETY: a live pipeline; each sink found is unreffed in `Decode::drop`.
        let sinks =
            unsafe { [c"vsink", c"asink"].map(|n| (self.bin_get_by_name)(pipe, n.as_ptr())) };
        let dec = Decode {
            gst: self,
            pipe,
            sinks,
        };
        // SAFETY: as above.
        if unsafe { (self.set_state)(pipe, STATE_PLAYING) } == STATE_CHANGE_FAILURE {
            return Err("GStreamer could not open the recording".into());
        }
        Ok(dec)
    }
}

impl Decode {
    /// The next sample of the sound (`audio`) or picture sink within `wait`.
    pub(crate) fn pull(&self, audio: bool, wait: Duration) -> Option<Sample> {
        let sink = self.sinks[usize::from(audio)];
        if sink.is_null() {
            return None;
        }
        let raw = self.gst.pull_sample(sink, wait);
        // (lazily: a Sample built for a timeout would unref NULL when dropped)
        (!raw.is_null()).then(|| Sample { gst: self.gst, raw })
    }

    /// That sink has no more samples to give (or the line has no such sink).
    pub(crate) fn ended(&self, audio: bool) -> bool {
        let sink = self.sinks[usize::from(audio)];
        sink.is_null() || sink_ended(sink)
    }

    /// The pipeline's first error message, if it posted one.
    pub(crate) fn error(&self) -> Option<String> {
        self.gst.bus_error(self.pipe)
    }

    /// Moves a demux-only pipeline to the keyframe at or before `start` and ends its stream at
    /// `end`. Waits (at most `wait`, looking at `cancel` every 50 ms) for the pipeline to be
    /// ready; "cancelled" when stopped, an error when it cannot cut.
    pub(crate) fn seek_cut(
        &self,
        start: Duration,
        end: Duration,
        wait: Duration,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let g = self.gst;
        let deadline = std::time::Instant::now() + wait;
        // SAFETY: a live pipeline; the state out-parameters are plain ints.
        unsafe {
            loop {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("cancelled".into());
                }
                let ok = (g.element_seek)(
                    self.pipe,
                    1.0,
                    FORMAT_TIME,
                    SEEK_KEYFRAME_BEFORE,
                    SEEK_TYPE_SET,
                    start.as_nanos() as i64,
                    SEEK_TYPE_SET,
                    end.as_nanos() as i64,
                );
                if ok != 0 {
                    return Ok(());
                }
                // a pipeline that failed says so: its words now, not after the whole wait
                if let Some(why) = self.error() {
                    return Err(why);
                }
                // not ready for a seek yet (the demuxer has not exposed its streams): wait a
                // little for the state change, then try again
                let (mut state, mut pending) = (0, 0);
                let ret = (g.get_state)(self.pipe, &mut state, &mut pending, 50_000_000);
                if ret == STATE_CHANGE_FAILURE || std::time::Instant::now() >= deadline {
                    return Err(self.error().unwrap_or_else(|| {
                        "the recording cannot be cut without re-encoding".into()
                    }));
                }
            }
        }
    }

    /// Moves the decode to `to` (the decoders drop what lies before it), so a trim never decodes
    /// from the start of an hour-long file. Waits (at most `wait`) for the pipeline to be ready;
    /// `false` when it could not seek: the caller then reads from the start and skips by time.
    pub(crate) fn seek(&self, to: Duration, wait: Duration) -> bool {
        let g = self.gst;
        let deadline = std::time::Instant::now() + wait;
        // SAFETY: a live pipeline; the state out-parameters are plain ints.
        unsafe {
            loop {
                let (mut state, mut pending) = (0, 0);
                let ret = (g.get_state)(self.pipe, &mut state, &mut pending, 50_000_000);
                if ret == STATE_CHANGE_FAILURE {
                    return false;
                }
                if state == STATE_PAUSED || state == STATE_PLAYING {
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    return false;
                }
            }
            (g.seek_simple)(
                self.pipe,
                FORMAT_TIME,
                SEEK_FLAG_FLUSH | SEEK_FLAG_ACCURATE, // the first picture is the target's
                to.as_nanos() as i64,
            ) != 0
        }
    }
}

impl Drop for Decode {
    fn drop(&mut self) {
        // SAFETY: ours from `decode`, freed once.
        unsafe {
            (self.gst.set_state)(self.pipe, STATE_NULL);
            for sink in self.sinks.into_iter().filter(|s| !s.is_null()) {
                (self.gst.object_unref)(sink);
            }
            (self.gst.object_unref)(self.pipe);
        }
    }
}

/// One-shot pad probe callback: records that the first buffer passed the watched pad, then removes
/// itself. `user_data` is an `Arc<AtomicBool>` owned by GStreamer until `drop_arc_bool` runs.
unsafe extern "C" fn on_first_buffer(
    _pad: *mut c_void,
    _info: *mut c_void,
    user_data: *mut c_void,
) -> c_int {
    if !user_data.is_null() {
        // SAFETY: `user_data` was produced by `Arc::into_raw` and stays valid until `drop_arc_bool`.
        let seen = unsafe { &*(user_data as *const AtomicBool) };
        seen.store(true, Ordering::Release);
    }
    PAD_PROBE_REMOVE
}

unsafe extern "C" fn drop_arc_bool(user_data: *mut c_void) {
    if !user_data.is_null() {
        // SAFETY: pairs `Arc::into_raw` in `Gst::feed`.
        let _ = unsafe { Arc::from_raw(user_data as *const AtomicBool) };
    }
}

/// What a file looks like from outside: its size and time of last write (`None`: not there).
fn file_state(file: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()))
}

/// A wait that ends when what is watched stood still for `limit`: a slow drive that keeps
/// writing is waited for, a muxer that is stuck is not.
struct Idle<S> {
    limit: Duration,
    since: std::time::Instant,
    last: Option<S>,
}

impl<S: PartialEq> Idle<S> {
    fn new(limit: Duration) -> Self {
        Idle {
            limit,
            since: std::time::Instant::now(),
            last: None,
        }
    }

    /// Whether `state` (seen `now`) has not changed for `limit`.
    fn expired(&mut self, now: std::time::Instant, state: Option<S>) -> bool {
        if state != self.last {
            self.last = state;
            self.since = now;
        }
        now.duration_since(self.since) >= self.limit
    }
}

/// A pipeline whose `appsrc`s we feed (the recorder's encoder); set to NULL and freed on drop.
pub(crate) struct Feed {
    gst: &'static Gst,
    pipe: *mut c_void,
    /// The appsrc elements by name (an extra reference each).
    srcs: Vec<(&'static str, *mut c_void)>,
    /// Set to `true` by the pad probe on `venc:src` once the first encoded video buffer reaches `mux`.
    video_at_mux: Arc<AtomicBool>,
}

// SAFETY: as `Pipe`.
unsafe impl Send for Feed {}

impl Gst {
    /// `line` parsed and started toward PLAYING, its appsrcs `names` looked up for `Feed::push`.
    /// When the pipeline contains an element named `venc`, attaches a one-shot buffer probe on
    /// `venc`'s `src` pad so callers can verify the first encoded video buffer actually reached
    /// the muxer (not merely queued at `appsrc`).
    pub(crate) fn feed(&'static self, line: &str, names: &[&'static str]) -> Result<Feed, String> {
        let pipe = self.parse(line)?;
        let video_at_mux = Arc::new(AtomicBool::new(false));
        let mut feed = Feed {
            gst: self,
            pipe,
            srcs: Vec::new(),
            video_at_mux: Arc::clone(&video_at_mux),
        };
        for name in names {
            let c = CString::new(*name).expect("no NUL");
            // SAFETY: a live pipeline; the element is unreffed in `Feed::drop`.
            let src = unsafe { (self.bin_get_by_name)(pipe, c.as_ptr()) };
            if src.is_null() {
                return Err(format!("GStreamer: no element {name}"));
            }
            feed.srcs.push((name, src));
        }
        // Attach a one-shot buffer probe on `venc:src` if the pipeline has a `venc` element.
        // SAFETY: every returned GStreamer object is unreffed; `Arc::into_raw` is paired with `drop_arc_bool`.
        unsafe {
            let venc = (self.bin_get_by_name)(pipe, c"venc".as_ptr());
            if !venc.is_null() {
                let pad = (self.element_get_static_pad)(venc, c"src".as_ptr());
                if !pad.is_null() {
                    let raw = Arc::into_raw(video_at_mux) as *mut c_void;
                    (self.pad_add_probe)(
                        pad,
                        PAD_PROBE_TYPE_BUFFER,
                        on_first_buffer,
                        raw,
                        drop_arc_bool,
                    );
                    (self.object_unref)(pad);
                }
                (self.object_unref)(venc);
            }
        }
        // SAFETY: as above.
        let state = unsafe { (self.set_state)(pipe, STATE_PLAYING) };
        if state == STATE_CHANGE_FAILURE {
            return Err(feed
                .error()
                .unwrap_or_else(|| "GStreamer: pipeline failed to start".into()));
        }
        if let Some(err) = feed.error() {
            return Err(err);
        }
        Ok(feed)
    }
}

impl Feed {
    fn src(&self, name: &str) -> Option<*mut c_void> {
        self.srcs.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
    }

    /// One buffer of `bytes` into the appsrc `name`, stamped `pts` (the recording's own clock:
    /// pauses are not in it, so one timing model serves both OSes) and lasting `dur` (zero:
    /// unknown); waits while the pipeline is behind. Without a duration the muxer cannot say
    /// where the last buffer ends, and the file's edit list hides the last picture.
    pub(crate) fn push(
        &self,
        name: &str,
        bytes: &[u8],
        pts: Duration,
        dur: Duration,
    ) -> Result<(), String> {
        let src = self.src(name).ok_or("no such source")?;
        let g = self.gst;
        // SAFETY: a fresh buffer we fill and unref (the signal takes its own reference);
        // `src` is a live appsrc.
        unsafe {
            let buf =
                (g.buffer_new_allocate)(std::ptr::null_mut(), bytes.len(), std::ptr::null_mut());
            if buf.is_null() {
                return Err("GStreamer: no memory for a buffer".into());
            }
            let mut map: MapInfo = std::mem::zeroed();
            if (g.buffer_map)(buf, &mut map, MAP_WRITE) == 0 {
                (g.mini_object_unref)(buf);
                return Err("GStreamer: a buffer could not be written".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), map.data, bytes.len());
            (g.buffer_unmap)(buf, &mut map);
            // GstBuffer's public layout (ABI-stable): the mini object (64 bytes on 64-bit), the
            // pool pointer, then pts at 72. Nothing else shares the buffer yet.
            (buf as *mut u8)
                .add(BUFFER_PTS)
                .cast::<u64>()
                .write(pts.as_nanos() as u64);
            if !dur.is_zero() {
                (buf as *mut u8)
                    .add(BUFFER_PTS + 16)
                    .cast::<u64>()
                    .write(dur.as_nanos() as u64);
            }
            self.emit(src, buf)
        }
    }

    /// Pushes `buf` into the appsrc `src` (the signal takes its own reference; ours is freed).
    ///
    /// SAFETY: `src` is a live appsrc and `buf` a live buffer we own one reference of.
    unsafe fn emit(&self, src: *mut c_void, buf: *mut c_void) -> Result<(), String> {
        let mut ret: c_int = 0;
        unsafe {
            glib::gobject_ffi::g_signal_emit_by_name(
                src as *mut _,
                c"push-buffer".as_ptr(),
                buf,
                &mut ret as *mut c_int,
            );
            (self.gst.mini_object_unref)(buf);
        }
        match ret {
            r if r >= 0 => Ok(()),
            -3 => Err("the file was closed".into()),
            _ => Err(self
                .error()
                .unwrap_or_else(|| format!("GStreamer: flow {ret}"))),
        }
    }

    /// Pushes a copy of the compressed buffer of `sample` into the appsrc `name`, as it is (its
    /// bytes, duration, delta-unit and other flags) with its time stamps moved `shift` earlier
    /// (the stream copy of a cut: the file starts at 0).
    pub(crate) fn push_sample(
        &self,
        name: &str,
        sample: &Sample,
        shift: Duration,
    ) -> Result<(), String> {
        let src = self.src(name).ok_or("no such source")?;
        let g = self.gst;
        // SAFETY: the sample's buffer is borrowed while mapped; the copy is ours until pushed.
        unsafe {
            let from = (g.sample_get_buffer)(sample.raw);
            if from.is_null() {
                return Err("GStreamer: an empty buffer".into());
            }
            let mut read: MapInfo = std::mem::zeroed();
            if (g.buffer_map)(from, &mut read, MAP_READ) == 0 {
                return Err("GStreamer: a buffer could not be read".into());
            }
            let buf =
                (g.buffer_new_allocate)(std::ptr::null_mut(), read.size, std::ptr::null_mut());
            let mut write: MapInfo = std::mem::zeroed();
            if buf.is_null() || (g.buffer_map)(buf, &mut write, MAP_WRITE) == 0 {
                (g.buffer_unmap)(from, &mut read);
                return Err("GStreamer: no memory for a buffer".into());
            }
            std::ptr::copy_nonoverlapping(read.data, write.data, read.size);
            (g.buffer_unmap)(buf, &mut write);
            (g.buffer_unmap)(from, &mut read);
            // GstBuffer's public layout (64-bit): the mini object (flags at 16), the pool, then
            // pts 72, dts 80, duration 88 (u64::MAX: none)
            let at = |b: *mut c_void, off: usize| (b as *mut u8).add(off);
            let moved =
                |t: u64| crate::shared::platform::encode::moved_time(t, shift.as_nanos() as u64);
            at(buf, BUFFER_PTS)
                .cast::<u64>()
                .write(moved(at(from, BUFFER_PTS).cast::<u64>().read()));
            at(buf, BUFFER_PTS + 8)
                .cast::<u64>()
                .write(moved(at(from, BUFFER_PTS + 8).cast::<u64>().read()));
            at(buf, BUFFER_PTS + 16)
                .cast::<u64>()
                .write(at(from, BUFFER_PTS + 16).cast::<u64>().read());
            // the buffer's own flags (delta unit: not a keyframe), not the mini object's lock bits
            let old = at(from, 16).cast::<u32>().read();
            let own = at(buf, 16).cast::<u32>();
            own.write((own.read() & 0xF) | (old & !0xF));
            self.emit(src, buf)
        }
    }

    /// The pipeline's first error message, if it posted one (a push that failed asks).
    pub(crate) fn error(&self) -> Option<String> {
        self.gst.bus_error(self.pipe)
    }

    /// True once the `venc:src` pad probe has seen the first encoded video buffer enter the muxer.
    pub(crate) fn video_reached_mux(&self) -> bool {
        self.video_at_mux.load(Ordering::Acquire)
    }

    /// Pops an ERROR message from `bus` waiting up to `timeout_ns` nanoseconds.
    ///
    /// SAFETY: `bus` is a live `GstBus`.
    unsafe fn pop_bus_error(&self, bus: *mut c_void, timeout_ns: u64) -> Option<String> {
        unsafe {
            let msg = (self.gst.bus_timed_pop_filtered)(bus, timeout_ns, MESSAGE_ERROR);
            (!msg.is_null()).then(|| self.gst.error_words(msg))
        }
    }

    /// Polls the bus (no fixed sleep) until either the first encoded video buffer reaches `mux`
    /// (`Ok(true)`), the pipeline posts an error / fails state change (`Err`), or `timeout` elapses
    /// without error (`Ok(false)`).
    pub(crate) fn wait_for_video_at_mux(&self, timeout: Duration) -> Result<bool, String> {
        let deadline = std::time::Instant::now() + timeout;
        // SAFETY: `self.pipe` is live; bus ref is balanced.
        unsafe {
            let bus = (self.gst.element_get_bus)(self.pipe);
            if bus.is_null() {
                return Err("GStreamer: no bus".into());
            }
            let res = loop {
                if let Some(err) = self.pop_bus_error(bus, 0) {
                    break Err(err);
                }
                if self.video_reached_mux() {
                    break Ok(true);
                }
                let mut cur: c_int = 0;
                let mut pending: c_int = 0;
                let ret = (self.gst.get_state)(self.pipe, &mut cur, &mut pending, 0);
                if ret == STATE_CHANGE_FAILURE {
                    break Err(self
                        .pop_bus_error(bus, 50_000_000)
                        .unwrap_or_else(|| "GStreamer: pipeline failed to start".into()));
                }
                let now = std::time::Instant::now();
                if now >= deadline {
                    break Ok(false);
                }
                let step = (deadline - now).min(Duration::from_millis(10));
                if let Some(err) = self.pop_bus_error(bus, step.as_nanos() as u64) {
                    break Err(err);
                }
            };
            (self.gst.object_unref)(bus);
            res
        }
    }

    /// Polls the bus and `get_state` (no fixed sleep) until the pipeline reaches `STATE_PLAYING`
    /// (`Ok(true)`), posts an error / fails (`Err`), or `timeout` elapses still `ASYNC` (`Ok(false)`).
    pub(crate) fn wait_for_playing(&self, timeout: Duration) -> Result<bool, String> {
        let deadline = std::time::Instant::now() + timeout;
        // SAFETY: `self.pipe` is live; bus ref is balanced.
        unsafe {
            let bus = (self.gst.element_get_bus)(self.pipe);
            if bus.is_null() {
                return Err("GStreamer: no bus".into());
            }
            let res = loop {
                if let Some(err) = self.pop_bus_error(bus, 0) {
                    break Err(err);
                }
                let mut cur: c_int = 0;
                let mut pending: c_int = 0;
                let ret = (self.gst.get_state)(self.pipe, &mut cur, &mut pending, 0);
                if ret == STATE_CHANGE_FAILURE {
                    break Err(self
                        .pop_bus_error(bus, 50_000_000)
                        .unwrap_or_else(|| "GStreamer: pipeline failed to play".into()));
                }
                if cur == STATE_PLAYING && ret != STATE_CHANGE_ASYNC {
                    break Ok(true);
                }
                let now = std::time::Instant::now();
                if now >= deadline {
                    break Ok(false);
                }
                let step = (deadline - now).min(Duration::from_millis(10));
                if let Some(err) = self.pop_bus_error(bus, step.as_nanos() as u64) {
                    break Err(err);
                }
            };
            (self.gst.object_unref)(bus);
            res
        }
    }

    /// Ends the one source `name` (its stream has nothing more), so the muxer does not wait for
    /// it while the other source goes on. A later push on it fails.
    pub(crate) fn end(&self, name: &str) {
        if let Some(src) = self.src(name) {
            let mut ret: c_int = 0;
            // SAFETY: a live appsrc; "end-of-stream" is its action signal.
            unsafe {
                glib::gobject_ffi::g_signal_emit_by_name(
                    src as *mut _,
                    c"end-of-stream".as_ptr(),
                    &mut ret as *mut c_int,
                );
            }
        }
    }

    /// Ends every source and waits until the muxer wrote and closed `file`, for as long as the
    /// file still changes: it is given up on when it stood still for `wait` (never for the
    /// whole time a slow drive takes).
    pub(crate) fn finish(&self, wait: Duration, file: &Path) -> Result<(), String> {
        self.finish_unless(wait, &std::sync::atomic::AtomicBool::new(false), file)
    }

    /// `finish`, looking at `cancel` every 50 ms: "cancelled" when stopped.
    pub(crate) fn finish_unless(
        &self,
        wait: Duration,
        cancel: &std::sync::atomic::AtomicBool,
        file: &Path,
    ) -> Result<(), String> {
        let g = self.gst;
        for (_, src) in &self.srcs {
            let mut ret: c_int = 0;
            // SAFETY: a live appsrc; "end-of-stream" is its action signal.
            unsafe {
                glib::gobject_ffi::g_signal_emit_by_name(
                    *src as *mut _,
                    c"end-of-stream".as_ptr(),
                    &mut ret as *mut c_int,
                );
            }
        }
        let mut idle = Idle::new(wait);
        // SAFETY: the bus is ours, unreffed; a popped message is unreffed.
        unsafe {
            let bus = (g.element_get_bus)(self.pipe);
            if bus.is_null() {
                return Err("GStreamer: no bus".into());
            }
            let done = loop {
                // one pop for both: whichever comes first (an error is not read as the end)
                let msg = (g.bus_timed_pop_filtered)(bus, 50_000_000, MESSAGE_EOS | MESSAGE_ERROR);
                if !msg.is_null() {
                    let kind = (msg as *const u8).add(MESSAGE_TYPE).cast::<u32>().read();
                    break match kind as c_int & MESSAGE_ERROR != 0 {
                        true => Err(g.error_words(msg)),
                        false => {
                            (g.mini_object_unref)(msg);
                            Ok(())
                        }
                    };
                }
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    break Err("cancelled".into());
                }
                if idle.expired(std::time::Instant::now(), file_state(file)) {
                    break Err("GStreamer: the file did not close in time".into());
                }
            };
            (g.object_unref)(bus);
            done
        }
    }
}

impl Gst {
    /// The words of an error message (and the message freed).
    ///
    /// SAFETY: `msg` is a live GstMessage of type ERROR.
    unsafe fn error_words(&self, msg: *mut c_void) -> String {
        unsafe {
            let mut err = std::ptr::null_mut();
            let mut debug: *mut c_char = std::ptr::null_mut();
            (self.message_parse_error)(msg, &mut err, &mut debug);
            let why = match err.is_null() {
                true => "unknown".to_string(),
                false => CStr::from_ptr((*err).message)
                    .to_string_lossy()
                    .into_owned(),
            };
            if !err.is_null() {
                glib::ffi::g_error_free(err);
            }
            glib::ffi::g_free(debug as *mut c_void);
            (self.mini_object_unref)(msg);
            format!("GStreamer: {why}")
        }
    }

    /// The first error message `pipe` posted, if any.
    fn bus_error(&self, pipe: *mut c_void) -> Option<String> {
        // SAFETY: the bus and message are ours, unreffed.
        unsafe {
            let bus = (self.element_get_bus)(pipe);
            if bus.is_null() {
                return None;
            }
            let msg = (self.bus_timed_pop_filtered)(bus, 0, MESSAGE_ERROR);
            (self.object_unref)(bus);
            (!msg.is_null()).then(|| self.error_words(msg))
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        // SAFETY: ours from `feed`, freed once.
        unsafe {
            (self.gst.set_state)(self.pipe, STATE_NULL);
            for (_, src) in &self.srcs {
                (self.gst.object_unref)(*src);
            }
            (self.gst.object_unref)(self.pipe);
        }
    }
}

/// How far a cut has come: the file's time `pos`, between the first position seen (`first`: the
/// keyframe the cut started on, however deep into the clip) and the cut's `end`; never 100 % before
/// the end of stream.
pub(crate) fn cut_fraction(first: i64, pos: i64, end: i64) -> f32 {
    let span = (end - first).max(1) as f64;
    ((pos - first).max(0) as f64 / span).clamp(0.0, 0.99) as f32
}

#[cfg(test)]
mod cut_tests {
    use super::*;
    use crate::shared::platform::encode::moved_time;

    /// R-16: pictures decoded before they are shown have a decode time under the keyframe's
    /// presentation time; one shift (the earlier of the two) keeps the distance between them and
    /// leaves no time under 0, where a shift by the presentation time alone would flatten the
    /// decode time to 0.
    #[test]
    fn r16_a_decode_time_below_the_keyframe_keeps_its_distance() {
        let s = 1_000_000_000u64;
        let (pts, dts) = (2 * s, 2 * s - s / 25);
        let shift = pts.min(dts);
        assert_eq!(moved_time(pts, shift), s / 25);
        assert_eq!(moved_time(dts, shift), 0);
        assert_eq!(moved_time(pts, shift) - moved_time(dts, shift), pts - dts);
        // the old shift (the presentation time alone) lost the distance
        assert_eq!(moved_time(dts, pts), 0);
        assert_eq!(moved_time(u64::MAX, shift), u64::MAX, "none stays none");
    }

    /// R-16: a cut deep in a long clip moves from its first position, not from 0 (the position
    /// of the file starts near the cut, so a fraction of the whole file would sit at 0 %).
    #[test]
    fn r16_progress_of_a_deep_cut_moves_from_the_start_of_the_cut() {
        let s = 1_000_000_000i64;
        let (first, end) = (298 * s, 360 * s); // 300-360 s landed on the keyframe at 298 s
        assert_eq!(cut_fraction(first, first, end), 0.0);
        let mid = cut_fraction(first, 329 * s, end);
        assert!((mid - 0.5).abs() < 0.01, "{mid}");
        assert!(
            cut_fraction(first, end + s, end) <= 0.99,
            "never full before the end"
        );
        assert!(cut_fraction(first, 329 * s, end) > cut_fraction(first, 310 * s, end));
    }
}

/// Quotes a path for a GStreamer `filesrc location="..."` launch string.
pub(crate) fn quote_location(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    let escaped = raw.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// An in-process audio playback pipeline (`filesrc ! decodebin ! audioconvert ! audioresample !
/// autoaudiosink`), stopped and freed on drop.
pub(crate) struct Play {
    gst: &'static Gst,
    pipe: *mut c_void,
    playing: bool,
    eos: bool,
}

// SAFETY: GStreamer pipelines are thread-safe; `Play` is driven by one owner at a time.
unsafe impl Send for Play {}

impl Gst {
    /// Opens an audio file and starts playing it in-process through `autoaudiosink`.
    pub(crate) fn play_file(&'static self, path: &std::path::Path) -> Result<Play, String> {
        let loc = quote_location(path);
        let line = format!(
            "filesrc location={loc} ! decodebin ! audioconvert ! audioresample ! autoaudiosink"
        );
        let pipe = self.parse(&line)?;
        // (a `Play` first: its drop frees the pipeline on the error return too)
        let play = Play {
            gst: self,
            pipe,
            playing: true,
            eos: false,
        };
        // SAFETY: `pipe` is a live pipeline owned by `play`.
        if unsafe { (self.set_state)(pipe, STATE_PLAYING) } == STATE_CHANGE_FAILURE {
            return Err(self
                .bus_error(pipe)
                .unwrap_or_else(|| "GStreamer could not play the file".into()));
        }
        Ok(play)
    }

    /// Decodes an audio file to mono 8 kHz `f32` samples, handing each to `each` as it
    /// comes (waveform extraction: never the whole track in memory). `false`: nothing decoded.
    pub(crate) fn decode_mono_f32_each(
        &'static self,
        path: &std::path::Path,
        mut each: impl FnMut(f32),
    ) -> bool {
        let loc = quote_location(path);
        let line = format!(
            "filesrc location={loc} ! decodebin ! audioconvert ! audioresample !              audio/x-raw,format=F32LE,channels=1,rate=8000 ! appsink name=sink sync=false"
        );
        let Ok(pipe) = self.launch(&line) else {
            return false;
        };
        let mut any = false;
        loop {
            let sample = pipe.pull(Duration::from_millis(500));
            if sample.is_null() {
                break;
            }
            // SAFETY: `sample` is a live GstSample returned by `pull`, unreffed right below.
            unsafe {
                let buf = (self.sample_get_buffer)(sample);
                if !buf.is_null() {
                    let mut map: MapInfo = std::mem::zeroed();
                    if (self.buffer_map)(buf, &mut map, MAP_READ) != 0 {
                        let bytes = std::slice::from_raw_parts(map.data, map.size);
                        for &chunk in bytes.as_chunks::<4>().0 {
                            each(f32::from_le_bytes(chunk));
                            any = true;
                        }
                        (self.buffer_unmap)(buf, &mut map);
                    }
                }
                (self.mini_object_unref)(sample);
            }
        }
        any
    }
}

impl Play {
    pub(crate) fn pause(&mut self) {
        if self.playing {
            // SAFETY: `pipe` is live until Drop.
            unsafe {
                (self.gst.set_state)(self.pipe, STATE_PAUSED);
            }
            self.playing = false;
        }
    }

    pub(crate) fn resume(&mut self) {
        if !self.playing && !self.eos {
            // SAFETY: `pipe` is live until Drop.
            unsafe {
                (self.gst.set_state)(self.pipe, STATE_PLAYING);
            }
            self.playing = true;
        }
    }

    pub(crate) fn restart(&mut self) {
        // SAFETY: `pipe` is live until Drop.
        unsafe {
            (self.gst.seek_simple)(self.pipe, FORMAT_TIME, SEEK_FLAG_FLUSH, 0);
            (self.gst.set_state)(self.pipe, STATE_PLAYING);
        }
        self.playing = true;
        self.eos = false;
    }

    pub(crate) fn seek(&mut self, to: Duration) {
        // SAFETY: `pipe` is live until Drop.
        unsafe {
            (self.gst.seek_simple)(
                self.pipe,
                FORMAT_TIME,
                SEEK_FLAG_FLUSH | SEEK_FLAG_KEY_UNIT,
                to.as_nanos().min(i64::MAX as u128) as i64,
            );
        }
        self.eos = false;
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing && !self.eos
    }

    pub(crate) fn position(&self) -> Duration {
        let mut pos: i64 = 0;
        // SAFETY: `pipe` is live until Drop.
        let ok = unsafe { (self.gst.query_position)(self.pipe, FORMAT_TIME, &mut pos) };
        if ok != 0 && pos > 0 {
            Duration::from_nanos(pos as u64)
        } else {
            Duration::ZERO
        }
    }

    pub(crate) fn poll_finished(&mut self) -> bool {
        if self.eos {
            return true;
        }
        // SAFETY: bus and popped message are unreffed before returning.
        unsafe {
            let bus = (self.gst.element_get_bus)(self.pipe);
            if bus.is_null() {
                return false;
            }
            let msg = (self.gst.bus_timed_pop_filtered)(bus, 0, MESSAGE_EOS | MESSAGE_ERROR);
            (self.gst.object_unref)(bus);
            if !msg.is_null() {
                (self.gst.mini_object_unref)(msg);
                self.eos = true;
                self.playing = false;
                return true;
            }
        }
        false
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        // SAFETY: `pipe` is ours from `play_file`, freed once.
        unsafe {
            (self.gst.set_state)(self.pipe, STATE_NULL);
            (self.gst.object_unref)(self.pipe);
        }
    }
}

impl Gst {
    /// Checks whether `path` has a decodable audio stream (short preroll, no output device).
    pub(crate) fn has_audio(&'static self, path: &std::path::Path) -> bool {
        let loc = quote_location(path);
        let line = format!("filesrc location={loc} ! decodebin ! audioconvert ! fakesink");
        let Ok(pipe) = self.parse(&line) else {
            return false;
        };
        unsafe {
            (self.set_state)(pipe, STATE_PAUSED);
            let mut cur = 0;
            let mut pend = 0;
            let st = (self.get_state)(pipe, &mut cur, &mut pend, 2_000_000_000);
            let has = st != STATE_CHANGE_FAILURE && cur == STATE_PAUSED;
            (self.set_state)(pipe, STATE_NULL);
            (self.object_unref)(pipe);
            has
        }
    }

    /// Whether ANY installed decoder takes H.264, asked of the registry the way decodebin picks
    /// one (decoder factories for video that can sink `video/x-h264`): `avdec_h264`
    /// (gstreamer1.0-libav), openh264, VA, V4L2, NVIDIA, Intel, Vulkan, ... Looked up once.
    pub(crate) fn has_h264_decoder(&self) -> bool {
        static HAS: OnceLock<bool> = OnceLock::new();
        *HAS.get_or_init(|| {
            // GST_ELEMENT_FACTORY_TYPE_DECODER | _MEDIA_VIDEO, at least GST_RANK_MARGINAL
            const DECODER_VIDEO: u64 = 1 | (1 << 49);
            let mut found = false;
            // SAFETY: the list and the caps are ours, freed here; the factories belong to the list.
            unsafe {
                let caps = (self.caps_from_string)(c"video/x-h264".as_ptr());
                let list = (self.factory_list)(DECODER_VIDEO, 64);
                let mut at = list;
                while !caps.is_null() && !at.is_null() && !found {
                    found = (self.factory_can_sink)((*at).data, caps) != 0;
                    at = (*at).next;
                }
                (self.feature_list_free)(list);
                if !caps.is_null() {
                    (self.mini_object_unref)(caps);
                }
            }
            found
        })
    }

    /// Why a video gave no picture: an H.264 container (our MP4) with no H.264 decoder installed
    /// says that (the message the user can act on), anything else `generic`.
    pub(crate) fn no_picture_text(&self, path: &std::path::Path, generic: &str) -> String {
        failure_text(!h264_container(path) || self.has_h264_decoder(), generic)
    }

    /// Opens a video file paused for in-process playback and frame scrubbing in the trim player:
    /// pictures come at most `PREVIEW_W` px wide (scaled before the RGBA conversion).
    pub(crate) fn open_video(&'static self, path: &std::path::Path) -> Result<VideoPlay, String> {
        self.video_pipe(path, true, super::audio::player::PREVIEW_W)
    }

    /// The first picture of a video file at most `max_w` px wide, RGBA: a paused picture-only
    /// pipeline (no sound decoded, no output device).
    pub(crate) fn first_frame(
        &'static self,
        path: &std::path::Path,
        max_w: u32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        self.video_pipe(path, false, max_w)?
            .poll_frame()
            .ok_or_else(|| "no picture".to_string())
    }

    /// The pipeline of `open_video` / `first_frame`. The decoder's picture is scaled (still
    /// YUV, a third of the RGBA bytes) to fit `max_w` x `max_w`, its aspect kept (square pixels
    /// pinned, so the scaler gives up width and height together), then made RGBA.
    fn video_pipe(
        &'static self,
        path: &std::path::Path,
        playback: bool,
        max_w: u32,
    ) -> Result<VideoPlay, String> {
        let loc = quote_location(path);
        let with_audio = playback && self.has_audio(path);
        let picture = format!(
            "queue ! videoscale name=vs ! video/x-raw,width=[1,{max_w}],height=[1,{max_w}],pixel-aspect-ratio=1/1 ! videoconvert ! video/x-raw,format=RGBA ! appsink name=sink max-buffers=2 drop=true sync={playback}"
        );
        let line = if with_audio {
            format!(
                "filesrc location={loc} ! decodebin name=d  d. ! {picture}  d. ! queue ! audioconvert ! audioresample ! autoaudiosink"
            )
        } else {
            format!("filesrc location={loc} ! decodebin ! {picture}")
        };
        let pipe = self.parse(&line)?;
        let sink = unsafe { (self.bin_get_by_name)(pipe, c"sink".as_ptr()) };
        if sink.is_null() {
            unsafe { (self.object_unref)(pipe) };
            return Err("GStreamer video sink missing".into());
        }
        let mut source = (0, 0);
        unsafe {
            (self.set_state)(pipe, STATE_PAUSED);
            let mut cur = 0;
            let mut pend = 0;
            let ret = (self.get_state)(pipe, &mut cur, &mut pend, 3_000_000_000);
            // decodebin links no picture branch without a decoder ("Delayed linking failed"):
            // the pipeline never reaches PAUSED. Say why only when that is the reason.
            // only for an H.264 container: a WebM (VP8, no x264) never gets the H.264 message
            let stuck = ret == STATE_CHANGE_FAILURE || cur != STATE_PAUSED;
            if stuck && h264_container(path) && !self.has_h264_decoder() {
                (self.set_state)(pipe, STATE_NULL);
                (self.object_unref)(sink);
                (self.object_unref)(pipe);
                return Err(NO_H264.into());
            }
            // the file's own picture size: what the scaler was given
            let scaler = (self.bin_get_by_name)(pipe, c"vs".as_ptr());
            if !scaler.is_null() {
                let pad = (self.element_get_static_pad)(scaler, c"sink".as_ptr());
                if !pad.is_null() {
                    let caps = (self.pad_get_current_caps)(pad);
                    if !caps.is_null() {
                        let s = (self.caps_get_structure)(caps, 0);
                        let (mut w, mut h) = (0, 0);
                        (self.structure_get_int)(s, c"width".as_ptr(), &mut w);
                        (self.structure_get_int)(s, c"height".as_ptr(), &mut h);
                        source = (w.max(0) as u32, h.max(0) as u32);
                        (self.mini_object_unref)(caps);
                    }
                    (self.object_unref)(pad);
                }
                (self.object_unref)(scaler);
            }
        }
        Ok(VideoPlay {
            gst: self,
            pipe,
            sink,
            source,
            playing: false,
            eos: false,
        })
    }
}

/// The containers OpenCircle writes H.264 into (a WebM recording is VP8).
fn h264_container(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["mp4", "m4v", "mov"].contains(&e.to_ascii_lowercase().as_str()))
}

/// `generic` unless no decoder takes H.264 (then the words the app turns into the install hint).
fn failure_text(h264_decoder_exists: bool, generic: &str) -> String {
    match h264_decoder_exists {
        true => generic.into(),
        false => NO_H264.into(),
    }
}

/// In-process video playback + frame scrubbing pipeline (`appsink` RGBA + optional audio).
pub(crate) struct VideoPlay {
    gst: &'static Gst,
    pipe: *mut c_void,
    sink: *mut c_void,
    /// The file's own picture size (0 x 0 when the pipeline would not say).
    source: (u32, u32),
    playing: bool,
    eos: bool,
}

unsafe impl Send for VideoPlay {}

impl VideoPlay {
    /// The file's own picture size (the pictures come at most `PREVIEW_W` wide).
    pub(crate) fn source_size(&self) -> Option<(u32, u32)> {
        (self.source.0 > 0 && self.source.1 > 0).then_some(self.source)
    }

    pub(crate) fn play(&mut self) {
        if !self.playing {
            unsafe { (self.gst.set_state)(self.pipe, STATE_PLAYING) };
            self.playing = true;
            self.eos = false;
        }
    }

    pub(crate) fn pause(&mut self) {
        if self.playing {
            unsafe { (self.gst.set_state)(self.pipe, STATE_PAUSED) };
            self.playing = false;
        }
    }

    pub(crate) fn seek(&mut self, to: Duration) {
        unsafe {
            (self.gst.seek_simple)(
                self.pipe,
                FORMAT_TIME,
                SEEK_FLAG_FLUSH | SEEK_FLAG_KEY_UNIT,
                to.as_nanos().min(i64::MAX as u128) as i64,
            );
        }
        self.eos = false;
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing && !self.eos
    }

    pub(crate) fn position(&self) -> Duration {
        let mut pos: i64 = 0;
        let ok = unsafe { (self.gst.query_position)(self.pipe, FORMAT_TIME, &mut pos) };
        if ok != 0 && pos > 0 {
            Duration::from_nanos(pos as u64)
        } else {
            Duration::ZERO
        }
    }

    pub(crate) fn poll_frame(&self) -> Option<(u32, u32, Vec<u8>)> {
        let mut sample: *mut c_void = std::ptr::null_mut();
        let sig = if self.playing {
            c"try-pull-sample".as_ptr()
        } else {
            c"try-pull-preroll".as_ptr()
        };
        unsafe {
            glib::gobject_ffi::g_signal_emit_by_name(
                self.sink as *mut _,
                sig,
                0u64,
                &mut sample as *mut *mut c_void,
            );
        }
        if sample.is_null() {
            return None;
        }
        unsafe {
            let res = self.gst.read(sample, |bytes, w, h| {
                let need = (w as usize).saturating_mul(h as usize).saturating_mul(4);
                if w > 0 && h > 0 && bytes.len() >= need {
                    Ok((w, h, bytes[..need].to_vec()))
                } else {
                    Err("short frame".into())
                }
            });
            (self.gst.mini_object_unref)(sample);
            res.ok()
        }
    }

    pub(crate) fn poll_finished(&mut self) -> bool {
        if self.eos {
            return true;
        }
        unsafe {
            let bus = (self.gst.element_get_bus)(self.pipe);
            if bus.is_null() {
                return false;
            }
            let msg = (self.gst.bus_timed_pop_filtered)(bus, 0, MESSAGE_EOS | MESSAGE_ERROR);
            (self.gst.object_unref)(bus);
            if !msg.is_null() {
                (self.gst.mini_object_unref)(msg);
                self.eos = true;
                self.playing = false;
                return true;
            }
        }
        false
    }
}

impl Drop for VideoPlay {
    fn drop(&mut self) {
        unsafe {
            (self.gst.set_state)(self.pipe, STATE_NULL);
            if !self.sink.is_null() {
                (self.gst.object_unref)(self.sink);
            }
            (self.gst.object_unref)(self.pipe);
        }
    }
}

#[cfg(test)]
mod h264_tests {
    use super::*;

    /// F4: the wait for a file to close slides with the file's progress (a slow drive) and ends
    /// when the file stands still for the limit.
    #[test]
    fn f4_the_close_wait_slides_with_progress() {
        let t0 = std::time::Instant::now();
        let s = Duration::from_secs;
        let mut idle = Idle::new(s(20));
        assert!(!idle.expired(t0, Some(1)));
        // 60 s of wall time with a change every 10 s: never given up on
        for n in 1..=6u64 {
            assert!(!idle.expired(t0 + s(10 * n), Some(n + 1)), "step {n}");
        }
        assert!(!idle.expired(t0 + s(79), Some(7)));
        assert!(idle.expired(t0 + s(80), Some(7)));
    }

    /// P-07 A: a failed decode says "install a decoder" only when none takes H.264.
    #[test]
    fn p07_a_the_message_names_the_decoder_only_when_none_exists() {
        assert_eq!(failure_text(false, "no picture"), NO_H264);
        assert_eq!(failure_text(true, "no picture"), "no picture");
    }

    /// P-07 A: only an H.264 container can get the H.264 message (a WebM never does).
    #[test]
    fn p07_a_only_an_h264_container_gets_the_decoder_message() {
        use std::path::Path;
        assert!(h264_container(Path::new("rec-1.mp4")));
        assert!(h264_container(Path::new("REC.MOV")));
        assert!(!h264_container(Path::new("rec-1.webm")));
        assert!(!h264_container(Path::new("rec-1")));
    }

    /// P-07 A: the registry answer agrees with a plain element lookup (avdec_h264 alone counts).
    #[test]
    fn p07_a_the_registry_sees_avdec_h264() {
        let Some(gst) = Gst::get() else { return };
        if gst.has("avdec_h264") {
            assert!(gst.has_h264_decoder());
        }
    }
}
