//! The Windows encoder: Media Foundation's Sink Writer. H.264 on the GPU's encoder where the
//! writer finds one (`MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS`; Microsoft's software encoder
//! otherwise), AAC 128 kbps, fragmented MP4 (a crash leaves a playable file), audio only too
//! (an `.m4a` that is a fragmented MP4: P-04). The writer adds the colour converter itself (RGB32 in).
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HSTRING, IUnknown, Interface, Result as Hr, implement};

use super::{FromInPoint, HeldPicture, Plan, RatePlan, VideoFmt, keyframe_interval, moved_time};

/// Media Foundation's time unit: 100 ns.
const HNS: i64 = 10_000_000;

pub(super) struct Imp {
    /// Output file path, kept so a first-sample hardware failure can reopen in software.
    path: PathBuf,
    /// Released BEFORE Media Foundation is shut down (`Drop`).
    codec: Option<ICodecAPI>,
    writer: Option<IMFSinkWriter>,
    video: Option<(u32, VideoFmt)>,
    audio: Option<u32>,
    /// True while using a hardware MFT; enables a one-shot software fallback on first WriteSample.
    use_hardware: bool,
    /// Only true when `GetValue(CODECAPI_AVEncMPVGOPSize)` did not confirm the 2 s GOP:
    /// falls back to requesting `CODECAPI_AVEncVideoForceKeyFrame` every `gop` frames.
    force_gop_fallback: bool,
    /// Count of video frames written.
    video_frames: u64,
    /// The newest picture, not yet written: its length is known when the next one comes.
    held: HeldPicture<IMFSample>,
    /// Early audio buffered while a hardware video writer has not yet confirmed its first video
    /// sample, so a first-sample restart onto software never loses audio written before video.
    pending_audio: Vec<(Vec<f32>, Duration)>,
    /// `finish` ran: the writer is closed (else `Drop` still shuts Media Foundation down).
    finished: bool,
    /// The video samples the encoder has let go of, to be written again (`video_sample`).
    spare: Spare,
    /// What Media Foundation calls when it lets go of one of them.
    back: IMFAsyncCallback,
}

impl Drop for Imp {
    fn drop(&mut self) {
        if !self.finished {
            crate::log!("[opencircle] recording: the writer was dropped before it was finished");
        }
        // COM objects first (they need Media Foundation alive to release), then the shutdown
        self.held = HeldPicture::default();
        drop(self.codec.take());
        drop(self.writer.take());
        // (none from now on: a sample the encoder lets go of late is dropped, not kept, and
        // cannot make a cycle with the callback that holds this list)
        self.spare.lock().unwrap().take();
        // SAFETY: pairs the MFStartup of `open`, once.
        let _ = unsafe { MFShutdown() };
    }
}

// SAFETY: the Sink Writer is free-threaded; the session uses it from one thread at a time.
unsafe impl Send for Imp {}

/// The length of a file whose header does not say it, from Media Foundation's own reader
/// (`MF_PD_DURATION`). A file it cannot read either gives `None`: its export covers the whole
/// file and its trim view keeps the handles locked (`TrimPlayer::unknown`).
pub(super) fn length_of(path: &Path) -> Option<Duration> {
    thread_init();
    // SAFETY: plain Media Foundation calls, shut down below.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.ok()?;
    let len = (|| {
        let url = HSTRING::from(path.as_os_str());
        let reader: IMFSourceReader = unsafe { MFCreateSourceReaderFromURL(&url, None) }.ok()?;
        let v = unsafe {
            reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        }
        .ok()?;
        let hns = u64::try_from(&v).ok()?;
        // (a missing length never becomes 0; a corrupt one never overflows)
        hns.checked_mul(100)
            .map(Duration::from_nanos)
            .filter(|d| !d.is_zero())
    })();
    let _ = unsafe { MFShutdown() };
    len
}

/// COM for the thread that writes (the Sink Writer is free-threaded: the multithreaded apartment).
pub(super) fn thread_init() {
    // SAFETY: plain COM init; "already initialised in another mode" is fine.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub(super) fn plan(video: bool) -> Result<Plan, String> {
    Ok(match video {
        true => Plan {
            ext: "mp4",
            h264: true,
        },
        false => Plan {
            ext: "m4a",
            h264: false,
        },
    })
}

fn media(video: bool) -> Hr<IMFMediaType> {
    let t = unsafe { MFCreateMediaType()? };
    let major = if video {
        MFMediaType_Video
    } else {
        MFMediaType_Audio
    };
    unsafe { t.SetGUID(&MF_MT_MAJOR_TYPE, &major)? };
    Ok(t)
}

fn pack(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

fn guid(t: &IMFMediaType, key: &GUID, value: &GUID) -> Hr<()> {
    unsafe { t.SetGUID(key, value) }
}

fn u32_(t: &IMFMediaType, key: &GUID, value: u32) -> Hr<()> {
    unsafe { t.SetUINT32(key, value) }
}

/// Builds the `IMFAttributes` encoding parameter store passed as the third argument of
/// `IMFSinkWriter::SetInputMediaType` so rate-control, GOP, B-frame=0 and (for non-Baseline
/// profiles) CABAC settings are applied before the encoder fixes its output type.
///
/// Note on types: `IMFAttributes` only supports `MF_ATTRIBUTE_TYPE` (`UINT32`, `UINT64`, `double`,
/// `GUID`, `LPWSTR`, `Blob`, `IUnknown`); `IMFAttributes::SetItem` rejects `VT_BOOL` with
/// `MF_E_INVALIDTYPE`. Boolean codec properties (`CODECAPI_AVEncMPVGOPOpen`,
/// `CODECAPI_AVEncH264CABACEnable`) therefore go into `IMFAttributes` as `UINT32` (`0`/`1`), and
/// `verify_h264_codec` follows up via `ICodecAPI::SetValue` using `VT_BOOL` (`VARIANT::from(bool)`).
fn h264_encoding_parameters(
    v: VideoFmt,
    rate_mode: eAVEncCommonRateControlMode,
    profile: eAVEncH264VProfile,
) -> Hr<IMFAttributes> {
    let rate = RatePlan::for_video(v);
    let gop = keyframe_interval(v.fps);
    // SAFETY: plain Media Foundation attribute store creation and population.
    unsafe {
        let mut params = None;
        MFCreateAttributes(&mut params, 9)?;
        let params = params.ok_or_else(windows::core::Error::empty)?;
        params.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, rate_mode.0 as u32)?;
        params.SetUINT32(&CODECAPI_AVEncCommonQuality, rate.mf_quality)?;
        params.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, rate.mean_bps)?;
        params.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, rate.peak_bps)?;
        params.SetUINT32(&CODECAPI_AVEncMPVGOPSize, gop)?;
        params.SetUINT32(&CODECAPI_AVEncMPVGOPOpen, 0)?;
        params.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
        params.SetUINT32(&CODECAPI_AVEncMPVGOPSInSeq, 1)?;
        // H.264 Baseline profile forbids CABAC (CAVLC only); never request CABAC for Baseline.
        if profile != eAVEncH264VProfile_Base {
            params.SetUINT32(&CODECAPI_AVEncH264CABACEnable, 1)?;
        }
        Ok(params)
    }
}

/// Calls `set_input` with `Some(&params)` for `Quality` mode first, then `PeakConstrainedVBR` if
/// `Quality` is rejected. Never passes `None` for `pEncodingParameters`.
fn negotiate_h264_input<F>(v: VideoFmt, profile: eAVEncH264VProfile, mut set_input: F) -> Hr<()>
where
    F: FnMut(Option<&IMFAttributes>) -> Hr<()>,
{
    let quality_params = h264_encoding_parameters(v, eAVEncCommonRateControlMode_Quality, profile)?;
    if set_input(Some(&quality_params)).is_ok() {
        return Ok(());
    }
    let vbr_params =
        h264_encoding_parameters(v, eAVEncCommonRateControlMode_PeakConstrainedVBR, profile)?;
    set_input(Some(&vbr_params))
}

fn rate_mode_name(mode: Option<u32>) -> String {
    match mode {
        Some(v) if v == eAVEncCommonRateControlMode_CBR.0 as u32 => "CBR".into(),
        Some(v) if v == eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32 => {
            "PeakConstrainedVBR".into()
        }
        Some(v) if v == eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32 => {
            "UnconstrainedVBR".into()
        }
        Some(v) if v == eAVEncCommonRateControlMode_Quality.0 as u32 => "Quality".into(),
        Some(v) => format!("unknown({v})"),
        None => "unread".into(),
    }
}

/// Read-back summary of what the H.264 encoder MFT actually accepted.
struct CodecState {
    api: Option<ICodecAPI>,
    /// True when `GetValue(CODECAPI_AVEncMPVDefaultBPictureCount)` confirmed 0.
    b_frames_zero: bool,
    /// True when `GetValue(CODECAPI_AVEncMPVGOPSize)` confirmed `gop`.
    gop_confirmed: bool,
}

fn codec_get_u32(api: &ICodecAPI, key: &GUID) -> Option<u32> {
    // SAFETY: GetValue returns an owned VARIANT; TryFrom reads its scalar value.
    let var = unsafe { api.GetValue(key) }.ok()?;
    u32::try_from(&var)
        .ok()
        .or_else(|| i32::try_from(&var).ok().and_then(|n| u32::try_from(n).ok()))
}

fn codec_get_bool(api: &ICodecAPI, key: &GUID) -> Option<bool> {
    // SAFETY: GetValue returns an owned VARIANT; TryFrom reads its boolean/integer value.
    let var = unsafe { api.GetValue(key) }.ok()?;
    bool::try_from(&var)
        .ok()
        .or_else(|| u32::try_from(&var).ok().map(|n| n != 0))
}

fn codec_set_u32(api: &ICodecAPI, key: &GUID, name: &str, val: u32) {
    let var = VARIANT::from(val);
    // SAFETY: SetValue takes a valid VARIANT reference.
    if let Err(e) = unsafe { api.SetValue(key, &var) } {
        crate::log!("[opencircle] recording: MF ICodecAPI SetValue({name}={val}) failed: {e}");
    }
}

fn codec_set_bool(api: &ICodecAPI, key: &GUID, name: &str, val: bool) {
    let var = VARIANT::from(val);
    // SAFETY: SetValue takes a valid VARIANT reference.
    if let Err(e) = unsafe { api.SetValue(key, &var) } {
        crate::log!("[opencircle] recording: MF ICodecAPI SetValue({name}={val}) failed: {e}");
    }
}

/// Verifies the encoder's `ICodecAPI` settings after `SetInputMediaType`, fills any boolean/scalar
/// properties that `pEncodingParameters` did not apply (checking each `SetValue` result), reads
/// every value back with `GetValue`, and logs only what was actually read back.
unsafe fn verify_h264_codec(
    writer: &IMFSinkWriter,
    stream: u32,
    v: VideoFmt,
    profile: eAVEncH264VProfile,
    use_hardware: bool,
) -> CodecState {
    let mut raw: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: GetServiceForStream with GUID_NULL queries the stream's encoder MFT for ICodecAPI.
    if unsafe { writer.GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, &mut raw) }
        .is_err()
        || raw.is_null()
    {
        crate::log!(
            "[opencircle] recording: MF H.264 ICodecAPI unavailable (hw={use_hardware}, profile={})",
            profile.0
        );
        return CodecState {
            api: None,
            b_frames_zero: false,
            gop_confirmed: false,
        };
    }
    let api = unsafe { ICodecAPI::from_raw(raw) };
    let rate = RatePlan::for_video(v);
    let gop = keyframe_interval(v.fps);

    // Ensure properties that some MFTs only accept via VT_BOOL or direct ICodecAPI::SetValue.
    if codec_get_u32(&api, &CODECAPI_AVEncMPVGOPSize) != Some(gop) {
        codec_set_u32(&api, &CODECAPI_AVEncMPVGOPSize, "GOPSize", gop);
    }
    if codec_get_bool(&api, &CODECAPI_AVEncMPVGOPOpen) != Some(false) {
        codec_set_bool(&api, &CODECAPI_AVEncMPVGOPOpen, "GOPOpen", false);
    }
    if codec_get_u32(&api, &CODECAPI_AVEncMPVDefaultBPictureCount) != Some(0) {
        codec_set_u32(&api, &CODECAPI_AVEncMPVDefaultBPictureCount, "BFrames", 0);
    }
    if codec_get_u32(&api, &CODECAPI_AVEncMPVGOPSInSeq) != Some(1) {
        codec_set_u32(&api, &CODECAPI_AVEncMPVGOPSInSeq, "GOPSInSeq", 1);
    }
    if profile != eAVEncH264VProfile_Base
        && codec_get_bool(&api, &CODECAPI_AVEncH264CABACEnable) != Some(true)
    {
        codec_set_bool(&api, &CODECAPI_AVEncH264CABACEnable, "CABAC", true);
    }

    // Read back every value from the MFT; never log a setting that was not read back.
    let actual_mode = codec_get_u32(&api, &CODECAPI_AVEncCommonRateControlMode);
    let actual_q = codec_get_u32(&api, &CODECAPI_AVEncCommonQuality);
    let actual_mean = codec_get_u32(&api, &CODECAPI_AVEncCommonMeanBitRate);
    let actual_max = codec_get_u32(&api, &CODECAPI_AVEncCommonMaxBitRate);
    let actual_gop = codec_get_u32(&api, &CODECAPI_AVEncMPVGOPSize);
    let actual_b = codec_get_u32(&api, &CODECAPI_AVEncMPVDefaultBPictureCount);
    let actual_cabac = codec_get_bool(&api, &CODECAPI_AVEncH264CABACEnable);

    crate::log!(
        "[opencircle] recording: MF H.264 readback (hw={use_hardware}, profile={}, mode={}, q={:?}, mean={:?}, max={:?}, gop={:?}/want={gop}, b={:?}, cabac={:?}, target_mean={}k, target_peak={}k)",
        profile.0,
        rate_mode_name(actual_mode),
        actual_q,
        actual_mean,
        actual_max,
        actual_gop,
        actual_b,
        actual_cabac,
        rate.mean_bps / 1000,
        rate.peak_bps / 1000,
    );

    CodecState {
        api: Some(api),
        b_frames_zero: actual_b == Some(0),
        gop_confirmed: actual_gop == Some(gop),
    }
}

/// Opened Sink Writer resources (without `MFShutdown` on drop, so retries and first-sample
/// fallback can cleanly close and reopen the writer without touching MFStartup/MFShutdown).
struct OpenedWriter {
    codec: Option<ICodecAPI>,
    writer: IMFSinkWriter,
    video: Option<(u32, VideoFmt)>,
    audio: Option<u32>,
    b_frames_zero: bool,
    gop_confirmed: bool,
}

fn open_writer_with_profile(
    path: &Path,
    video: Option<VideoFmt>,
    audio: bool,
    use_hardware: bool,
    profile: eAVEncH264VProfile,
) -> Hr<OpenedWriter> {
    // SAFETY: plain Media Foundation use; every object is released by its wrapper's drop.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 5)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(
            &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
            u32::from(use_hardware),
        )?;
        // fragmented for audio only too: a crash leaves a playable file, not an unreadable mdat
        attrs.SetGUID(
            &MF_TRANSCODE_CONTAINERTYPE,
            &MFTranscodeContainerType_FMPEG4,
        )?;
        // 2 s fragment duration aligns fragments with the 2 s IDR cadence; passthrough keeps
        // SPS/PPS with each IDR so VLC never smears on slide changes or seeks.
        let _ = attrs.SetUINT64(&MF_MPEG4SINK_MIN_FRAGMENT_DURATION, (2 * HNS) as u64);
        let _ = attrs.SetUINT32(&MF_MPEG4SINK_SPSPPS_PASSTHROUGH, 1);
        let url = HSTRING::from(path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;

        let mut codec_state = CodecState {
            api: None,
            b_frames_zero: true,
            gop_confirmed: true,
        };
        let video = match video {
            Some(v) => {
                let rate = RatePlan::for_video(v);
                let gop = keyframe_interval(v.fps);
                let out = media(true)?;
                guid(&out, &MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                u32_(&out, &MF_MT_AVG_BITRATE, rate.mean_bps)?;
                u32_(&out, &MF_MT_MAX_KEYFRAME_SPACING, gop)?;
                u32_(&out, &MF_MT_MPEG2_PROFILE, profile.0 as u32)?;
                u32_(
                    &out,
                    &MF_MT_INTERLACE_MODE,
                    MFVideoInterlace_Progressive.0 as u32,
                )?;
                out.SetUINT64(&MF_MT_FRAME_SIZE, pack(v.width, v.height))?;
                out.SetUINT64(&MF_MT_FRAME_RATE, pack(v.fps, 1))?;
                out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                let index = writer.AddStream(&out)?;
                let input = media(true)?;
                guid(&input, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                u32_(
                    &input,
                    &MF_MT_INTERLACE_MODE,
                    MFVideoInterlace_Progressive.0 as u32,
                )?;
                // the frames as they are pushed: the writer's video processor scales them to the output size
                input.SetUINT64(&MF_MT_FRAME_SIZE, pack(v.from.0, v.from.1))?;
                input.SetUINT64(&MF_MT_FRAME_RATE, pack(v.fps, 1))?;
                input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                // a positive stride: the rows run top to bottom
                u32_(&input, &MF_MT_DEFAULT_STRIDE, v.from.0 * 4)?;
                // Pass encoder settings via SetInputMediaType's pEncodingParameters before the
                // output type is fixed: try Quality mode first, then PeakConstrainedVBR.
                negotiate_h264_input(v, profile, |params| {
                    writer.SetInputMediaType(index, &input, params)
                })?;
                codec_state = verify_h264_codec(&writer, index, v, profile, use_hardware);
                Some((index, v))
            }
            None => None,
        };
        let audio = match audio {
            true => {
                let out = media(false)?;
                guid(&out, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                u32_(&out, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                u32_(&out, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                u32_(&out, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                u32_(&out, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16_000)?;
                u32_(&out, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 1)?;
                let index = writer.AddStream(&out)?;
                let input = media(false)?;
                guid(&input, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                u32_(&input, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                u32_(&input, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                u32_(&input, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                u32_(&input, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                u32_(&input, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000)?;
                writer.SetInputMediaType(index, &input, None)?;
                Some(index)
            }
            false => None,
        };
        writer.BeginWriting()?;
        Ok(OpenedWriter {
            codec: codec_state.api,
            writer,
            video,
            audio,
            b_frames_zero: codec_state.b_frames_zero,
            gop_confirmed: codec_state.gop_confirmed,
        })
    }
}

/// Tries Main profile first; if video is present and B=0 is not confirmed, runs `cleanup` and
/// reopens with Baseline profile (which forbids B-frames by specification).
fn open_h264_guaranteeing_no_b_frames<W, Open, BZero, Cleanup>(
    has_video: bool,
    mut open_profile: Open,
    b_frames_zero: BZero,
    mut cleanup: Cleanup,
) -> Hr<W>
where
    Open: FnMut(eAVEncH264VProfile) -> Hr<W>,
    BZero: Fn(&W) -> bool,
    Cleanup: FnMut(W),
{
    let opened = open_profile(eAVEncH264VProfile_Main)?;
    if has_video && !b_frames_zero(&opened) {
        cleanup(opened);
        return open_profile(eAVEncH264VProfile_Base);
    }
    Ok(opened)
}

/// Opens the Sink Writer, guaranteeing no B-frames: tries Main profile with
/// `CODECAPI_AVEncMPVDefaultBPictureCount=0`, and if `GetValue` cannot confirm B=0, reopens with
/// Baseline profile (which forbids B-frames by specification).
fn open_with_hardware(
    path: &Path,
    video: Option<VideoFmt>,
    audio: bool,
    use_hardware: bool,
) -> Hr<OpenedWriter> {
    open_h264_guaranteeing_no_b_frames(
        video.is_some(),
        |profile| open_writer_with_profile(path, video, audio, use_hardware, profile),
        |opened| opened.b_frames_zero,
        |opened| {
            crate::log!(
                "[opencircle] recording: MF H.264 Main profile could not confirm B=0 (hw={use_hardware}), switching to Baseline"
            );
            drop(opened);
            let _ = std::fs::remove_file(path);
        },
    )
}

fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Hr<Imp> {
    // SAFETY: paired with MFShutdown in Imp::drop (or Imp::open's error path).
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
    let (opened, use_hardware) = if video.is_some() {
        match open_with_hardware(path, video, audio, true) {
            Ok(w) => (w, true),
            Err(e) => {
                crate::log!(
                    "[opencircle] recording: hardware H.264 open failed ({e}), falling back to software"
                );
                let _ = std::fs::remove_file(path);
                (open_with_hardware(path, video, audio, false)?, false)
            }
        }
    } else {
        (open_with_hardware(path, video, audio, false)?, false)
    };
    // (Media Foundation's samples are free-threaded: the callback gives them back from its threads)
    #[allow(clippy::arc_with_non_send_sync)]
    let spare = Spare::new(Mutex::new(Some(Vec::new())));
    Ok(Imp {
        path: path.to_path_buf(),
        codec: opened.codec,
        writer: Some(opened.writer),
        video: opened.video,
        audio: opened.audio,
        use_hardware,
        force_gop_fallback: !opened.gop_confirmed,
        video_frames: 0,
        held: HeldPicture::default(),
        pending_audio: Vec::new(),
        finished: false,
        spare: spare.clone(),
        back: Back(spare).into(),
    })
}

/// A sample of `bytes` at `at` lasting `len` (both in 100 ns).
fn sample(bytes: &[u8], at: i64, len: i64) -> Hr<IMFSample> {
    // SAFETY: the buffer's memory is locked while it is written, `bytes.len()` fits it.
    unsafe {
        let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buffer)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(len)?;
        Ok(s)
    }
}

/// Video samples whose memory is free to be written again.
/// (`None` once the writer is gone.)
type Spare = Arc<Mutex<Option<Vec<IMFSample>>>>;

/// How many video samples are kept to be written again; a writer that holds more at once gets a
/// fresh one for the frames beyond (as before).
const KEPT_BUFFERS: usize = 6;

/// The tracked samples' allocator: Media Foundation calls `Invoke` when the writer and the encoder
/// have let go of a sample (the documented signal, `IMFTrackedSample::SetAllocator`), and the
/// sample goes back to the spare ones.
#[implement(IMFAsyncCallback)]
struct Back(Spare);

impl IMFAsyncCallback_Impl for Back_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> Hr<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, result: windows::core::Ref<'_, IMFAsyncResult>) -> Hr<()> {
        // SAFETY: a live async result of a tracked sample, whose object is the sample.
        let sample: IMFSample = unsafe { result.ok()?.GetObject()? }.cast()?;
        shelve(&self.0, sample);
        Ok(())
    }
}

/// Keeps a sample the encoder let go of, unless the list is full or the writer is gone.
fn shelve<T>(spare: &Mutex<Option<Vec<T>>>, item: T) {
    if let Some(list) = spare.lock().unwrap().as_mut()
        && list.len() < KEPT_BUFFERS
    {
        list.push(item);
    }
}

/// A sample of `n` bytes at `at` (its length is set when it is written), filled by `fill` (the frame's picture, swapped
/// on its way in if need be): a sample the encoder let go of, else a new one, so a 20 MB frame is
/// not allocated and zeroed for every frame of a recording.
fn video_sample(
    spare: &Spare,
    back: &IMFAsyncCallback,
    n: usize,
    at: i64,
    fill: impl FnOnce(&mut [u8]),
) -> Hr<IMFSample> {
    // SAFETY: plain Media Foundation use; the buffer's memory is locked while it is written, `n`
    // bytes fit it (checked against its maximum length).
    unsafe {
        let reused = spare.lock().unwrap().as_mut().and_then(Vec::pop);
        let sample = match reused {
            Some(s) if s.GetBufferByIndex(0)?.GetMaxLength()? as usize >= n => {
                // (the writer may have put its own marks on it)
                s.DeleteAllItems()?;
                s
            }
            _ => {
                let s: IMFSample = MFCreateTrackedSample()?.cast()?;
                s.AddBuffer(&MFCreateMemoryBuffer(n as u32)?)?;
                s
            }
        };
        let buffer = sample.GetBufferByIndex(0)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        fill(std::slice::from_raw_parts_mut(data, n));
        buffer.Unlock()?;
        buffer.SetCurrentLength(n as u32)?;
        sample.SetSampleTime(at)?;
        // (the allocator is called once: set it again for every write)
        sample
            .cast::<IMFTrackedSample>()?
            .SetAllocator(back, None::<&IUnknown>)?;
        Ok(sample)
    }
}

fn why(e: windows::core::Error) -> String {
    format!("Media Foundation: {e}")
}

impl Imp {
    pub(super) fn open(path: &Path, video: Option<VideoFmt>, audio: bool) -> Result<Imp, String> {
        open(path, video, audio).map_err(|e| {
            // started in `open`: every way out closes Media Foundation again
            // SAFETY: pairs the MFStartup of `open` (a failed one is harmless to shut down).
            let _ = unsafe { MFShutdown() };
            why(e)
        })
    }

    pub(super) fn video(&mut self, rgba: &[u8], pts: Duration) -> Result<(), String> {
        // RGB32 is B, G, R, x in memory: the capture's R, G, B, A with red and blue swapped,
        // on their way into the sample's own memory (no copy of the frame beside it)
        self.video_with(rgba.len(), pts, |dst| {
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(rgba.as_chunks::<4>().0)
            {
                *d = [s[2], s[1], s[0], s[3]];
            }
        })
    }

    /// `video` for a picture that is B, G, R, x already (a trim's decoded pictures are).
    pub(super) fn video_bgrx(&mut self, bgra: &[u8], pts: Duration) -> Result<(), String> {
        self.video_with(bgra.len(), pts, |dst| dst.copy_from_slice(bgra))
    }

    /// A picture of `n` bytes made by `fill` into the sample's memory, written at `pts`.
    fn video_with(
        &mut self,
        n: usize,
        pts: Duration,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<(), String> {
        if self.video.is_none() {
            return Ok(());
        }
        let at = (pts.as_nanos() / 100) as i64;
        let s = video_sample(&self.spare, &self.back, n, at, fill).map_err(why)?;
        match self.held.push(s, at) {
            Some((before, len)) => self.write_picture(before, len),
            None => Ok(()),
        }
    }

    /// The picture still held, one frame long: at the end of the pictures.
    fn write_held(&mut self) -> Result<(), String> {
        let Some((_, v)) = self.video else {
            return Ok(());
        };
        match self.held.last(v.fps) {
            Some((s, len)) => self.write_picture(s, len),
            None => Ok(()),
        }
    }

    fn write_picture(&mut self, s: IMFSample, len: i64) -> Result<(), String> {
        let Some((index, v)) = self.video else {
            return Ok(());
        };
        // SAFETY: a live sample of ours.
        unsafe { s.SetSampleDuration(len) }.map_err(why)?;
        if self.force_gop_fallback {
            let gop = u64::from(keyframe_interval(v.fps));
            if self.video_frames > 0
                && self.video_frames.is_multiple_of(gop)
                && let Some(api) = &self.codec
            {
                let force = VARIANT::from(1u32);
                // SAFETY: documented fallback when GetValue(CODECAPI_AVEncMPVGOPSize) did not
                // confirm the 2 s GOP.
                let _ = unsafe { api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &force) };
            }
        }
        // SAFETY: a live writer and sample.
        let write_res = unsafe {
            self.writer
                .as_ref()
                .ok_or("the writer is closed")?
                .WriteSample(index, &s)
        };
        if let Err(err) = write_res {
            // Async hardware MFTs often fail on the first WriteSample; restart once in software
            // on the same path while nothing has been written yet.
            if self.use_hardware && self.video_frames == 0 {
                crate::log!(
                    "[opencircle] recording: hardware H.264 failed on first WriteSample ({err}), falling back to software"
                );
                let has_audio = self.audio.is_some();
                drop(self.codec.take());
                drop(self.writer.take());
                let _ = std::fs::remove_file(&self.path);
                let opened =
                    open_with_hardware(&self.path, Some(v), has_audio, false).map_err(why)?;
                self.codec = opened.codec;
                self.writer = Some(opened.writer);
                self.video = opened.video;
                self.audio = opened.audio;
                self.use_hardware = false;
                self.force_gop_fallback = !opened.gop_confirmed;
                let new_index = self.video.map(|(i, _)| i).unwrap_or(index);
                // SAFETY: fresh software writer and valid sample.
                unsafe {
                    self.writer
                        .as_ref()
                        .ok_or("the writer is closed")?
                        .WriteSample(new_index, &s)
                }
                .map_err(why)?;
            } else {
                return Err(why(err));
            }
        }
        self.video_frames += 1;
        if !self.pending_audio.is_empty() {
            self.flush_pending_audio()?;
        }
        Ok(())
    }

    fn write_audio_sample(&self, index: u32, pcm: &[f32], pts: Duration) -> Result<(), String> {
        let bytes: Vec<u8> = pcm
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        let at = (pts.as_nanos() / 100) as i64;
        let len = (pcm.len() as i64 / 2) * HNS / 48_000;
        let s = sample(&bytes, at, len).map_err(why)?;
        // SAFETY: a live writer and sample.
        unsafe {
            self.writer
                .as_ref()
                .ok_or("the writer is closed")?
                .WriteSample(index, &s)
        }
        .map_err(why)
    }

    fn flush_pending_audio(&mut self) -> Result<(), String> {
        let Some(index) = self.audio else {
            self.pending_audio.clear();
            return Ok(());
        };
        let pending = std::mem::take(&mut self.pending_audio);
        for (pcm, pts) in pending {
            self.write_audio_sample(index, &pcm, pts)?;
        }
        Ok(())
    }

    pub(super) fn audio(&mut self, pcm: &[f32], pts: Duration) -> Result<(), String> {
        let Some(index) = self.audio else {
            return Ok(());
        };
        // Buffer audio arriving before the first video sample on a hardware writer so a
        // first-sample software restart never loses early audio when the partial file is removed.
        if self.video.is_some() && self.use_hardware && self.video_frames == 0 {
            self.pending_audio.push((pcm.to_vec(), pts));
            return Ok(());
        }
        self.write_audio_sample(index, pcm, pts)
    }

    /// Timestamps come from the session (pauses already left out): nothing to stop here.
    pub(super) fn pause(&mut self, _paused: bool) {}

    /// A stream that ended long before the other: tell the writer (`SendStreamTick`), else it
    /// waits for that stream's next sample and throttles the other (a 57 min recording sat at 0 %).
    pub(super) fn lane_ended(&mut self, audio: bool, at: Duration) {
        if !audio && let Err(e) = self.write_held() {
            crate::log!("[opencircle] recording: the last picture could not be written: {e}");
        }
        let index = match audio {
            true => self.audio,
            false => self.video.map(|(i, _)| i),
        };
        if let (Some(i), Some(w)) = (index, self.writer.as_ref()) {
            // SAFETY: a live writer.
            let _ = unsafe { w.SendStreamTick(i, (at.as_nanos() / 100) as i64) };
        }
    }

    /// A stopped trim: the file is given up, the writer's drop is no surprise.
    pub(super) fn abandon(mut self) {
        self.finished = true;
    }

    pub(super) fn finish(mut self) -> Result<(), String> {
        let held = self.write_held();
        let audio = self.flush_pending_audio();
        // closed whatever failed before: what was recorded is offered for saving
        // SAFETY: a live writer; the shutdown is `Drop`'s (once, whatever way this ends).
        let closed = match self.writer.as_ref() {
            Some(w) => unsafe { w.Finalize() }.map_err(why),
            None => Err("the writer is closed".to_string()),
        };
        self.finished = true;
        held.and(audio).and(closed)
    }
}

/// How long `samp` is shown, when it says.
fn sample_len(samp: &IMFSample) -> Option<Duration> {
    // SAFETY: a plain query on a live sample.
    let hns = unsafe { samp.GetSampleDuration() }.ok()?;
    Some(Duration::from_nanos((hns.max(0) as u64) * 100))
}

/// A reader lent to the decoding thread of a trim. Media Foundation's source reader is free-threaded
/// (it may be called from any thread of the multithreaded apartment); the other thread never touches
/// it while it is lent, so one thread uses it at a time.
struct Lent<'a>(&'a IMFSourceReader);
// SAFETY: see above: a single user at a time, and the lender waits for the thread (a scope).
unsafe impl Send for Lent<'_> {}
impl Lent<'_> {
    fn get(&self) -> &IMFSourceReader {
        self.0
    }
}

/// The fast reader (advanced video processing); a PC that refuses it gets the plain one, and the
/// caller scales in Rust (what the picture's size says, as ever).
fn reader_fast(path: &Path) -> Hr<IMFSourceReader> {
    reader_of(path, true).or_else(|e| {
        crate::log!("[opencircle] advanced video processing refused ({e}), the plain reader");
        reader_of(path, false)
    })
}

/// A reader of `path` with video processing (RGB32 out); `resizing`: the reader's advanced video processing, which can also scale the
/// picture it delivers (the GIF asks for its small size, so no full-size picture is ever copied).
fn reader_of(path: &Path, resizing: bool) -> Hr<IMFSourceReader> {
    let url = HSTRING::from(path.as_os_str());
    let mut attrs = None;
    // SAFETY: plain Media Foundation calls on objects this function owns.
    unsafe {
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        // no frames held back for reordering beyond what the decoder needs
        let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
        match resizing {
            true => attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?,
            false => attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?,
        }
        MFCreateSourceReaderFromURL(&url, &attrs)
    }
}

/// Moves `reader` to `at` (100 ns): it lands on the keyframe at or before it. Not seekable or
/// at the start already: it reads from the beginning, and the caller skips by time stamps.
fn seek_to(reader: &IMFSourceReader, at: i64) {
    let prop = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(at);
    // SAFETY: a live reader; GUID_NULL is the 100 ns time format.
    if let Err(e) = unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &prop) } {
        crate::log!("[opencircle] trim: SetCurrentPosition({at}) failed: {e}");
    }
}

/// The picture of `reader` as RGB32: the size and rate a file is written at, and the picture's
/// own size with the stride the reader REALLY delivers (negative: its rows run bottom-up, see
/// `rgba_rows`).
fn rgb_picture(reader: &IMFSourceReader) -> Result<(VideoFmt, (usize, usize, i32)), String> {
    rgb_picture_at(reader, None)
}

/// `rgb_picture`, asking the reader for the picture at `size` (w, h) when it can scale; a reader
/// that refuses delivers the picture's own size (what comes back says which).
fn rgb_picture_at(
    reader: &IMFSourceReader,
    size: Option<(u32, u32)>,
) -> Result<(VideoFmt, (usize, usize, i32)), String> {
    let video_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let vtype = media(true).map_err(why)?;
    guid(&vtype, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(why)?;
    // only the subtype is asked for (more attributes on the requested type are refused by
    // some readers); the stride the reader REALLY delivers is read back below
    let mut set = Err(windows::core::Error::empty());
    if let Some((w, h)) = size {
        let sized = media(true).map_err(why)?;
        guid(&sized, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(why)?;
        // SAFETY: a live media type; the frame size is two u32 packed in one u64.
        let packed =
            unsafe { sized.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(w) << 32) | u64::from(h)) };
        if packed.is_ok() {
            set = unsafe { reader.SetCurrentMediaType(video_idx, None, &sized) };
        }
        if set.is_err() {
            crate::log!("[opencircle] gif: the reader does not scale to {w}x{h}: {set:?}");
        }
    }
    if set.is_err() {
        set = unsafe { reader.SetCurrentMediaType(video_idx, None, &vtype) };
    }
    let got = unsafe { reader.GetCurrentMediaType(video_idx) };
    match (&set, &got) {
        (Ok(()), Ok(actual)) => {
            let packed = unsafe { actual.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
            let w = (packed >> 32) as u32;
            let h = (packed & 0xFFFF_FFFF) as u32;
            let rate = unsafe { actual.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0);
            let num = (rate >> 32) as u32;
            let den = (rate & 0xFFFF_FFFF) as u32;
            let fps = if den > 0 && num > 0 {
                (num / den).clamp(1, 120)
            } else {
                30
            };
            if w >= 2 && h >= 2 {
                let fmt = VideoFmt::of(w & !1, h & !1, fps);
                // the delivered stride (negative: bottom-up); missing: what Media
                // Foundation gives for RGB32 of this width
                let stride = match unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) } {
                    Ok(v) => v as i32,
                    Err(_) => {
                        unsafe { MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, w) }
                            .unwrap_or(0)
                    }
                };
                Ok((fmt, (w as usize, h as usize, stride)))
            } else {
                Err(format!("the recording's picture has no size ({w}x{h})"))
            }
        }
        (Err(e), _) => {
            crate::log!("[opencircle] trim: SetCurrentMediaType(RGB32) failed: {e}");
            Err(format!(
                "could not decode the recording's picture: SetCurrentMediaType(RGB32) {e}"
            ))
        }
        (_, Err(e)) => {
            crate::log!("[opencircle] trim: GetCurrentMediaType failed: {e}");
            Err(format!(
                "could not decode the recording's picture: GetCurrentMediaType {e}"
            ))
        }
    }
}

/// Every picture of `src` in `[start, end)` as RGBA (`each(rgba, width, height, time since start)`),
/// decoded in order; `each` failing or `cancel` raised ends it. (R-18: the GIF's source.)
pub(super) fn frames(
    src: &Path,
    start: Duration,
    end: Duration,
    cancel: &std::sync::atomic::AtomicBool,
    each: super::gif_clip::Each,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    thread_init();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(why)?;
    struct MfGuard;
    impl Drop for MfGuard {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }
    let _guard = MfGuard;

    let video_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // the picture at the size the GIF is written at (never enlarged), scaled by the reader
    let reader: IMFSourceReader = reader_fast(src).map_err(why)?;
    let own = unsafe { reader.GetNativeMediaType(video_idx, 0) }
        .ok()
        .and_then(|t| unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }.ok())
        .map(|p| super::gif_clip::size((p >> 32) as u32, (p & 0xFFFF_FFFF) as u32));
    let (fmt, (pw, ph, stride)) = rgb_picture_at(&reader, own)?;
    let _ = unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
    let _ = unsafe { reader.SetStreamSelection(video_idx, true) };
    let (start_hns, end_hns) = (
        (start.as_nanos() / 100) as i64,
        (end.as_nanos() / 100) as i64,
    );
    if start_hns > 0 {
        seek_to(&reader, start_hns);
    }
    let mut any = false;
    let mut cut = FromInPoint::new(start);
    let mut give = |samp: IMFSample, at: Duration| -> Result<(), String> {
        let Some(rgba) = crate::shared::platform::audio::player::sample_rgba(&samp, pw, ph, stride)
        else {
            return Err("a picture of the recording could not be read".into());
        };
        each(&rgba, pw as u32, ph as u32, at)?;
        any = true;
        Ok(())
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let (mut flags, mut ts) = (0u32, 0i64);
        let mut samp: Option<IMFSample> = None;
        // SAFETY: plain call on a live reader with out-parameters of the right types.
        unsafe {
            reader.ReadSample(
                video_idx,
                0,
                None,
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut samp),
            )
        }
        .map_err(why)?;
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 || ts >= end_hns {
            break;
        }
        let Some(samp) = samp else {
            continue;
        };
        let shown = Duration::from_nanos((ts.max(0) as u64) * 100);
        let len = sample_len(&samp);
        for (samp, at) in cut.push(samp, shown, len, fmt.fps).into_iter().flatten() {
            give(samp, at)?;
        }
    }
    if let Some((samp, at)) = cut.end() {
        give(samp, at)?;
    }
    match any {
        true => Ok(()),
        false => Err("the recording gave no usable picture".into()),
    }
}

pub(super) fn trim_file(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    use crate::shared::platform::audio::resample::Resampler;
    use std::sync::atomic::Ordering;

    thread_init();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(why)?;
    struct MfGuard;
    impl Drop for MfGuard {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }
    let _guard = MfGuard;

    let url = HSTRING::from(src.as_os_str());
    // (the advanced processing converts the picture to RGB32 far faster than the plain reader)
    let reader: IMFSourceReader = match audio_only {
        true => reader_of(src, false),
        false => reader_fast(src),
    }
    .map_err(why)?;

    let video_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let audio_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

    let mut video_fmt: Option<VideoFmt> = None;
    // the picture's own size, and whether its rows run bottom-up (`rgba_rows`)
    let mut video_px = (0usize, 0usize, 0i32);
    if !audio_only {
        let (fmt, px) = rgb_picture(&reader)?;
        video_fmt = Some(fmt);
        video_px = px;
    }

    let mut audio_info: Option<(u32, u16)> = None;
    let atype = media(false).map_err(why)?;
    guid(&atype, &MF_MT_SUBTYPE, &MFAudioFormat_Float).map_err(why)?;
    if unsafe { reader.SetCurrentMediaType(audio_idx, None, &atype) }.is_ok()
        && let Ok(actual) = unsafe { reader.GetCurrentMediaType(audio_idx) }
    {
        let rate = unsafe { actual.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
            .unwrap_or(48_000)
            .max(1);
        let ch =
            (unsafe { actual.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2) as u16).max(1);
        audio_info = Some((rate, ch));
    }

    if video_fmt.is_none() && audio_info.is_none() {
        return Err("could not decode any audio or video stream".into());
    }

    let mut sink = super::FileSink::open(dst, video_fmt, audio_info.is_some())?;
    let start_hns = (start.as_nanos() / 100) as i64;
    let end_hns = (end.as_nanos() / 100) as i64;
    let span_hns = (end_hns - start_hns).max(1) as f64;

    let mut resampler = audio_info.map(|(r, c)| Resampler::new(r, c, 48_000));
    let mut audio_frames_out: u64 = 0;

    // The sound is read by its own reader and written INTERLEAVED with the pictures (by time):
    // the fragmented-MP4 sink throttles a stream that runs ahead of the other, so all the video
    // first stalled `WriteSample` for seconds per second of picture (P-10: a long trim sat at 0 %).
    let areader: Option<IMFSourceReader> = match audio_info {
        Some(_) => {
            let r: IMFSourceReader =
                unsafe { MFCreateSourceReaderFromURL(&url, None) }.map_err(why)?;
            let _ = unsafe { r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
            let _ = unsafe { r.SetStreamSelection(audio_idx, true) };
            let atype2 = media(false).map_err(why)?;
            guid(&atype2, &MF_MT_SUBTYPE, &MFAudioFormat_Float).map_err(why)?;
            unsafe { r.SetCurrentMediaType(audio_idx, None, &atype2) }.map_err(why)?;
            if start_hns > 0 {
                seek_to(&r, start_hns);
            }
            Some(r)
        }
        None => None,
    };
    let mut pcm_in: Vec<f32> = Vec::new();
    let mut stereo_out: Vec<f32> = Vec::new();
    let (mut a_last, mut a_done) = (i64::MIN, areader.is_none());
    // writes the sound up to `until` (100 ns; the end of the range and of the file for MAX)
    let mut pump_audio = |sink: &mut dyn super::Sink,
                          progress: &mut dyn FnMut(f32),
                          until: i64,
                          video_over: bool|
     -> Result<bool, String> {
        let Some(areader) = &areader else {
            return Ok(true);
        };
        let (rate, ch) = audio_info.unwrap_or((48_000, 2));
        while !a_done && a_last < until {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let mut flags: u32 = 0;
            let mut ts: i64 = 0;
            let mut samp: Option<IMFSample> = None;
            unsafe {
                areader.ReadSample(
                    audio_idx,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut samp),
                )
            }
            .map_err(why)?;
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 || ts >= end_hns {
                a_done = true;
                break;
            }
            a_last = ts;
            let Some(samp) = samp else {
                continue;
            };
            let buf = unsafe { samp.ConvertToContiguousBuffer() }.map_err(why)?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len: u32 = 0;
            pcm_in.clear();
            unsafe { buf.Lock(&mut ptr, None, Some(&mut cur_len)) }.map_err(why)?;
            if !ptr.is_null() && cur_len >= 4 {
                let bytes = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
                pcm_in.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                );
            }
            let _ = unsafe { buf.Unlock() };
            let frames_in = pcm_in.len() / usize::from(ch);
            if frames_in == 0 {
                continue;
            }
            let buf_dur_hns = (frames_in as i64) * HNS / i64::from(rate);
            let buf_end_hns = ts + buf_dur_hns;
            if buf_end_hns <= start_hns {
                continue;
            }
            let skip_frames = if ts < start_hns {
                (((start_hns - ts) * i64::from(rate)) / HNS).clamp(0, frames_in as i64) as usize
            } else {
                0
            };
            let take_end = if buf_end_hns > end_hns {
                (((end_hns - ts) * i64::from(rate)) / HNS).clamp(0, frames_in as i64) as usize
            } else {
                frames_in
            };
            if take_end <= skip_frames {
                continue;
            }
            let slice = &pcm_in[skip_frames * usize::from(ch)..take_end * usize::from(ch)];
            stereo_out.clear();
            if let Some(r) = &mut resampler {
                r.push(slice.iter().copied(), &mut stereo_out);
            }
            if !stereo_out.is_empty() {
                let pts = Duration::from_nanos(audio_frames_out * 1_000_000_000 / 48_000);
                if video_over {
                    sink.lane_ended(false, pts);
                }
                sink.audio(&stereo_out, pts)?;
                audio_frames_out += (stereo_out.len() / 2) as u64;
            }
            if video_fmt.is_none() {
                let p = ((ts - start_hns).max(0) as f64 / span_hns).clamp(0.0, 0.99) as f32;
                progress(p);
            }
        }
        if a_done && let Some(r) = &mut resampler {
            stereo_out.clear();
            r.flush(&mut stereo_out);
            if !stereo_out.is_empty() {
                let pts = Duration::from_nanos(audio_frames_out * 1_000_000_000 / 48_000);
                sink.audio(&stereo_out, pts)?;
            }
            resampler = None;
        }
        Ok(a_done)
    };

    // Decode video stream (if video recording)
    if let Some(vf) = video_fmt {
        let _ = unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
        let _ = unsafe { reader.SetStreamSelection(video_idx, true) };
        // straight to the keyframe before the start (the pictures up to it are dropped below),
        // never a decode from the beginning of an hour
        if start_hns > 0 {
            seek_to(&reader, start_hns);
        }
        let expected_bytes = vf.frame_bytes();
        let mut written = 0u32;
        let (pw, ph, stride) = video_px;
        // Two threads (the decode + convert, and the encoder with the sound) joined by a
        // channel of at most 3 pictures (3 x 20 MB at 2880x1800: the peak held): neither waits
        // for the other, so a trim takes the longer of the two, not their sum.
        type Picture = Result<(Vec<u8>, Duration), String>;
        let (tx, rx) = std::sync::mpsc::sync_channel::<Picture>(3);
        let times = std::thread::scope(|scope| -> Result<(Duration, Duration, Duration), String> {
            let reader = Lent(&reader);
            let producer = scope.spawn(move || {
                thread_init();
                let (mut t_read, mut t_conv) = (Duration::ZERO, Duration::ZERO);
                let sent = (|| -> Result<(), String> {
                    let mut cut = FromInPoint::new(start);
                    // converts a picture due at `at` into the cut and hands it over; false once
                    // the writer gave up (a closed channel: its error is the answer)
                    let mut send = |samp: IMFSample, at: Duration| -> Result<bool, String> {
                        let began = std::time::Instant::now();
                        // a frame that cannot be read fails the trim: never a file with frames missing
                        let Some(whole) = crate::shared::platform::audio::player::sample_bgrx(
                            &samp, pw, ph, stride,
                        ) else {
                            return Err("a picture of the recording could not be read".into());
                        };
                        // (an odd size is cut to the even one the file is written at)
                        let bgrx = match (pw as u32 == vf.from.0, ph as u32 == vf.from.1) {
                            (true, true) => whole,
                            _ => (0..vf.from.1 as usize)
                                .flat_map(|y| {
                                    whole[y * pw * 4..y * pw * 4 + vf.from.0 as usize * 4]
                                        .iter()
                                        .copied()
                                })
                                .collect(),
                        };
                        t_conv += began.elapsed();
                        Ok(tx.send(Ok((bgrx, at))).is_ok())
                    };
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            return Err("cancelled".into());
                        }
                        let mut flags: u32 = 0;
                        let mut ts: i64 = 0;
                        let mut samp: Option<IMFSample> = None;
                        let began = std::time::Instant::now();
                        unsafe {
                            reader.get().ReadSample(
                                video_idx,
                                0,
                                None,
                                Some(&mut flags),
                                Some(&mut ts),
                                Some(&mut samp),
                            )
                        }
                        .map_err(why)?;
                        t_read += began.elapsed();
                        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 || ts >= end_hns {
                            break;
                        }
                        let Some(samp) = samp else {
                            continue;
                        };
                        let shown = Duration::from_nanos((ts.max(0) as u64) * 100);
                        let len = sample_len(&samp);
                        for (samp, at) in cut.push(samp, shown, len, vf.fps).into_iter().flatten() {
                            if !send(samp, at)? {
                                return Ok(());
                            }
                        }
                    }
                    if let Some((samp, at)) = cut.end() {
                        send(samp, at)?;
                    }
                    Ok(())
                })();
                if let Err(e) = sent {
                    let _ = tx.send(Err(e));
                }
                (t_read, t_conv)
            });
            let mut t_enc = Duration::ZERO;
            let mut consumed = || -> Result<(), String> {
                for picture in &rx {
                    let (bgrx, pts) = picture?;
                    let ts = start_hns + (pts.as_nanos() / 100) as i64;
                    if cancel.load(Ordering::Relaxed) {
                        return Err("cancelled".into());
                    }
                    if bgrx.len() == expected_bytes {
                        let began = std::time::Instant::now();
                        // the sound ended long before the picture: the writer is told, else it waits
                        if pump_audio(&mut *sink, progress, ts, false)? && audio_info.is_some() {
                            sink.lane_ended(true, pts);
                        }
                        sink.video_bgrx(&bgrx, pts)?;
                        t_enc += began.elapsed();
                        written += 1;
                    }
                    let p = ((ts - start_hns).max(0) as f64 / span_hns).clamp(0.0, 0.85) as f32;
                    progress(p);
                }
                Ok(())
            };
            let done = consumed();
            drop(rx); // a failed writer stops the decoder
            let (t_read, t_conv) = producer.join().map_err(|_| "the decoder stopped")?;
            done.map(|()| (t_read, t_conv, t_enc))
        });
        let (t_read, t_conv, t_enc) = match times {
            Ok(t) => t,
            Err(e) => {
                sink.abandon();
                return Err(e);
            }
        };
        crate::log!(
            "[opencircle] trim: {written} pictures; decode {t_read:?}, convert {t_conv:?}, encoder {t_enc:?} (two threads)"
        );
        // every picture refused: an error, never a trim of the sound alone (the original stays)
        if written == 0 {
            sink.abandon();
            return Err("the recording gave no usable picture".into());
        }
    }

    // the rest of the sound (all of it for a recording without picture)
    if let Err(e) = pump_audio(&mut *sink, progress, i64::MAX, video_fmt.is_some()) {
        sink.abandon();
        return Err(e);
    }
    sink.finish()?;
    progress(1.0);
    Ok(())
}

/// The stream of `reader` whose major type is `major`: its index and native (compressed) type.
fn native_stream(reader: &IMFSourceReader, major: &GUID) -> Option<(u32, IMFMediaType)> {
    (0u32..16).find_map(|i| {
        // SAFETY: plain queries on a live reader; a stream number past the last one is an error.
        let t = unsafe { reader.GetNativeMediaType(i, 0) }.ok()?;
        (unsafe { t.GetGUID(&MF_MT_MAJOR_TYPE) }.ok()? == *major).then_some((i, t))
    })
}

/// Cuts `[start, end]` by copying the compressed samples (no decoder, no encoder): the source
/// reader hands out each stream in its own compressed type and the sink writer takes it as it is.
/// The picture starts at the keyframe at or before `start`; the sound starts there too.
#[allow(clippy::too_many_arguments)]
pub(super) fn trim_copy(
    src: &Path,
    dst: &Path,
    start: Duration,
    end: Duration,
    audio_only: bool,
    no_sound: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    thread_init();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(why)?;
    struct MfGuard;
    impl Drop for MfGuard {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }
    // declared first: dropped last, after the reader and the writer
    let _guard = MfGuard;

    let url = HSTRING::from(src.as_os_str());
    let mut attrs = None;
    unsafe { MFCreateAttributes(&mut attrs, 1) }.map_err(why)?;
    let attrs = attrs.ok_or("Media Foundation: no attributes")?;
    unsafe {
        attrs.SetGUID(
            &MF_TRANSCODE_CONTAINERTYPE,
            &MFTranscodeContainerType_FMPEG4,
        )
    }
    .map_err(why)?;
    let out_url = HSTRING::from(dst.as_os_str());
    let writer: IMFSinkWriter =
        unsafe { MFCreateSinkWriterFromURL(&out_url, None, &attrs) }.map_err(why)?;

    // The streams copied, each read by a reader of its own (the picture's lands on a keyframe
    // BEFORE the in-point, the sound is then moved to that keyframe's time: one reader has one
    // position): (its reader, the stream's index there, the writer's stream index, is the picture)
    let mut lanes: Vec<(IMFSourceReader, u32, u32, bool)> = Vec::new();
    for (major, is_video) in [(&MFMediaType_Video, true), (&MFMediaType_Audio, false)] {
        // `no_sound` (R-18): the picture's stream alone
        if (audio_only && is_video) || (no_sound && !is_video) {
            continue;
        }
        let reader: IMFSourceReader =
            unsafe { MFCreateSourceReaderFromURL(&url, None) }.map_err(why)?;
        let _ = unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
        let Some((idx, native)) = native_stream(&reader, major) else {
            continue;
        };
        // the stream's own type asked for as the output: the reader adds no decoder
        let set = unsafe { reader.SetStreamSelection(idx, true) }
            .and_then(|()| unsafe { reader.SetCurrentMediaType(idx, None, &native) });
        let out = unsafe { writer.AddStream(&native) }
            .and_then(|w| unsafe { writer.SetInputMediaType(w, &native, None) }.map(|()| w));
        match (set, out) {
            (Ok(()), Ok(w)) => lanes.push((reader, idx, w, is_video)),
            (a, b) => {
                let e = a.err().or(b.err()).map(why).unwrap_or_default();
                return Err(format!(
                    "the recording cannot be cut without re-encoding: {e}"
                ));
            }
        }
    }
    if lanes.is_empty() {
        return Err("could not find any audio or video stream".into());
    }
    unsafe { writer.BeginWriting() }.map_err(why)?;
    let (start_hns, end_hns) = (
        (start.as_nanos() / 100) as i64,
        (end.as_nanos() / 100) as i64,
    );
    let picture = lanes.iter().position(|l| l.3);
    let sound = lanes.iter().position(|l| !l.3);
    // the picture samples already read and still to be written (see below): at most one GOP
    let lead: std::cell::RefCell<std::collections::VecDeque<(i64, IMFSample)>> =
        std::cell::RefCell::new(std::collections::VecDeque::new());
    // the next sample of lane `k` (its time, the sample); none at the end of its stream
    let read = |k: usize| -> Result<Option<(i64, IMFSample)>, String> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let (mut flags, mut ts) = (0u32, 0i64);
            let mut samp: Option<IMFSample> = None;
            // SAFETY: plain call on a live reader with out-parameters of the right types.
            unsafe {
                lanes[k].0.ReadSample(
                    lanes[k].1,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut samp),
                )
            }
            .map_err(why)?;
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Ok(None);
            }
            if let Some(s) = samp {
                return Ok(Some((ts, s)));
            }
        }
    };
    // the next sample of lane `k`: the picture's run read ahead first
    let next = |k: usize| -> Result<Option<(i64, IMFSample)>, String> {
        if Some(k) == picture
            && let Some(first) = lead.borrow_mut().pop_front()
        {
            return Ok(Some(first));
        }
        read(k)
    };
    // the picture first: it lands on the keyframe at or before the in-point (1 ms past it: a
    // keyframe stamped 100 ns under the in-point would otherwise be missed); the sound follows
    // to that keyframe's time
    let mut held: Vec<Option<(i64, IMFSample)>> = (0..lanes.len()).map(|_| None).collect();
    if start_hns > 0 {
        // the picture's reader (or the sound's, for a sound alone) goes to the in-point
        seek_to(&lanes[picture.or(sound).unwrap_or(0)].0, start_hns + 10_000);
    }
    // The reader lands on a keyframe somewhere before the in-point, up to two GOPs early. Read
    // forward and start the run again at every keyframe at or before the in-point, so the copy
    // begins on the LAST one and at most one GOP is held; the first sample past the in-point ends
    // the reading and is the next to be written after the run.
    if let (Some(k), true) = (picture, start_hns > 0) {
        while let Some((ts, samp)) = read(k)? {
            if ts > start_hns && !lead.borrow().is_empty() {
                lead.borrow_mut().push_back((ts, samp));
                break;
            }
            // SAFETY: a live sample.
            let key = unsafe { samp.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0;
            if key && ts <= start_hns {
                lead.borrow_mut().clear();
            }
            lead.borrow_mut().push_back((ts, samp));
        }
    }
    if let Some(k) = picture {
        held[k] = next(k)?;
    }
    // `base`: the time the file starts at, the first picture's (the keyframe), else the first
    // sound's. `shift`: where the file's own time 0 lies on the source's clock: the earlier of the
    // first picture's presentation time and its decode time, so a decode time that runs ahead of
    // the presentation time (reordered pictures) keeps its distance and never goes below 0
    let mut base_shift = picture.and_then(|k| held[k].as_ref()).map(|(ts, samp)| {
        // SAFETY: a live sample.
        let dts =
            unsafe { samp.GetUINT64(&MFSampleExtension_DecodeTimestamp) }.map_or(*ts, |d| d as i64);
        (*ts, (*ts).min(dts))
    });
    if let Some(k) = sound {
        if let Some((base, _)) = base_shift {
            // the sound starts where the picture does, not at the in-point
            seek_to(&lanes[k].0, base);
        }
        held[k] = next(k)?;
        if picture.is_none() {
            // a sound alone has no keyframes: it starts at the in-point (the reader lands on a
            // packet a little before it)
            while held[k].as_ref().is_some_and(|(ts, _)| *ts < start_hns) {
                held[k] = next(k)?;
            }
            base_shift = held[k].as_ref().map(|(ts, _)| (*ts, *ts));
        }
    }
    let (base, shift) = base_shift.ok_or("the recording gave nothing to copy")?;
    let mut over = vec![false; lanes.len()];
    let mut written = 0u32;
    let mut shown = 0.0f32;
    progress(0.0);
    while over.iter().any(|o| !*o) {
        // the lane whose next sample is earliest goes first (the writer wants them interleaved)
        let Some(k) = (0..lanes.len())
            .filter(|k| !over[*k])
            .min_by_key(|k| held[*k].as_ref().map_or(i64::MAX, |h| h.0))
        else {
            break;
        };
        let Some((ts, samp)) = held[k].take() else {
            over[k] = true;
            continue;
        };
        if ts >= end_hns {
            over[k] = true;
            continue;
        }
        // (the sound before the first picture is no part of the copy)
        if ts >= base {
            let at = moved_time(ts as u64, shift as u64) as i64;
            // SAFETY: a live writer and sample.
            unsafe {
                samp.SetSampleTime(at).map_err(why)?;
                // the decode time moves by the same amount (none on this sample: nothing to move)
                if let Ok(dts) = samp.GetUINT64(&MFSampleExtension_DecodeTimestamp) {
                    let _ = samp.SetUINT64(
                        &MFSampleExtension_DecodeTimestamp,
                        moved_time(dts, shift as u64),
                    );
                }
                writer.WriteSample(lanes[k].2, &samp).map_err(why)?;
                // a stream that has ended must not make the writer wait for it
                for (j, lane) in lanes.iter().enumerate() {
                    if over[j] {
                        let _ = writer.SendStreamTick(lane.2, at);
                    }
                }
            }
            written += 1;
            // (the readers hand out the streams a little apart: never back)
            let span = (end_hns - base).max(1) as f64;
            shown = shown.max(((ts - base) as f64 / span).clamp(0.0, 0.99) as f32);
            progress(shown);
        }
        held[k] = next(k)?;
        if held[k].is_none() {
            over[k] = true;
        }
    }
    if written == 0 {
        return Err("the recording gave nothing to copy".into());
    }
    unsafe { writer.Finalize() }.map_err(why)?;
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::*;

    /// The last end time (100 ns to s) of the picture stream and of the sound stream of a file,
    /// each read alone from its own reader: how long each of the two really is.
    fn stream_ends(path: &Path) -> (Option<f64>, Option<f64>) {
        thread_init();
        // SAFETY: plain Media Foundation calls, shut down below.
        if unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.is_err() {
            return (None, None);
        }
        let end_of = |major: &GUID| -> Option<f64> {
            let url = HSTRING::from(path.as_os_str());
            let reader: IMFSourceReader =
                unsafe { MFCreateSourceReaderFromURL(&url, None) }.ok()?;
            let (idx, native) = native_stream(&reader, major)?;
            let _ =
                unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
            unsafe { reader.SetStreamSelection(idx, true) }.ok()?;
            unsafe { reader.SetCurrentMediaType(idx, None, &native) }.ok()?;
            let mut last = None;
            loop {
                let (mut flags, mut ts) = (0u32, 0i64);
                let mut samp: Option<IMFSample> = None;
                unsafe {
                    reader.ReadSample(
                        idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    return last;
                }
                if let Some(s) = samp {
                    let len = unsafe { s.GetSampleDuration() }.unwrap_or(0);
                    last = Some((ts + len) as f64 / HNS as f64);
                }
            }
        };
        let both = (end_of(&MFMediaType_Video), end_of(&MFMediaType_Audio));
        let _ = unsafe { MFShutdown() };
        both
    }

    /// The times (s) of a file's keyframes, read from its compressed picture stream.
    fn keyframes_of(path: &Path) -> Vec<f64> {
        thread_init();
        // SAFETY: plain Media Foundation calls, shut down below.
        if unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.is_err() {
            return Vec::new();
        }
        let keys = (|| {
            let url = HSTRING::from(path.as_os_str());
            let reader: IMFSourceReader =
                unsafe { MFCreateSourceReaderFromURL(&url, None) }.ok()?;
            let (idx, native) = native_stream(&reader, &MFMediaType_Video)?;
            let _ =
                unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) };
            unsafe { reader.SetStreamSelection(idx, true) }.ok()?;
            unsafe { reader.SetCurrentMediaType(idx, None, &native) }.ok()?;
            let mut keys = Vec::new();
            loop {
                let (mut flags, mut ts) = (0u32, 0i64);
                let mut samp: Option<IMFSample> = None;
                unsafe {
                    reader.ReadSample(
                        idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    return Some(keys);
                }
                if let Some(s) = samp
                    && unsafe { s.GetUINT32(&MFSampleExtension_CleanPoint) }.unwrap_or(0) != 0
                {
                    keys.push(ts as f64 / HNS as f64);
                }
            }
        })();
        let _ = unsafe { MFShutdown() };
        keys.unwrap_or_default()
    }

    /// R-16 / P-10 follow-up (run on the Windows VM: `cargo test r16_ -- --nocapture`): a clip is
    /// cut both ways and, in each result, the sound ends where the picture ends (within 150 ms).
    /// A PC without the encoders skips with a note.
    #[test]
    fn r16_the_sound_and_the_picture_of_a_cut_end_together() {
        let dir = std::env::temp_dir().join(format!("oc-r16-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("rec.mp4");
        if let Err(why) = super::super::tests::write_clip(&src, true, 120) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), not run");
        }
        let stop = std::sync::atomic::AtomicBool::new(false);
        let (a, b) = (Duration::from_secs(1), Duration::from_secs(3));
        for (name, copy) in [("exact.mp4", false), ("copy.mp4", true)] {
            let out = dir.join(name);
            let done = match copy {
                true => super::super::trim_copy(&src, &out, a, b, false, &stop, &mut |_| {}),
                false => super::super::trim_exact(&src, &out, a, b, false, &stop, &mut |_| {}),
            };
            done.unwrap();
            let (v, au) = stream_ends(&out);
            let (v, au) = (v.expect("a picture"), au.expect("a sound"));
            assert!(
                (v - au).abs() <= 0.15,
                "{name}: picture {v} s, sound {au} s"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// R-16: the stream copy on Windows (no encoder): 5-7 s and 8-9 s of a 10 s clip, MP4 and M4A.
    #[test]
    fn r16_a_stream_copy_keeps_the_range_within_one_gop() {
        // the copy starts on the last keyframe at or before the in-point (the reader lands up to
        // two GOPs earlier; the copy reads forward to the right one): no early window
        super::super::tests::copy_a_real_clip(
            "mp4",
            true,
            length_of,
            picture_of,
            keyframes_of,
            0.0,
        );
        super::super::tests::copy_a_real_clip(
            "m4a",
            false,
            length_of,
            picture_of,
            |_| Vec::new(),
            0.0,
        );
    }

    /// R-18: the three exports of a real clip (the shared check, this backend's readers).
    #[test]
    fn r18_the_real_exports_have_their_streams() {
        super::super::tests::export_a_real_clip(
            "m4a",
            |p| {
                let (v, a) = stream_ends(p);
                (v.is_some(), a.is_some())
            },
            length_of,
            picture_of,
        );
    }

    /// The decoded pictures of a file by Media Foundation's own reader, as R, G, B, A with their
    /// size. `None`: no video stream.
    fn pictures_of(path: &Path) -> Option<(usize, usize, Vec<Vec<u8>>)> {
        thread_init();
        // SAFETY: plain Media Foundation calls, shut down below.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.ok()?;
        let seen = (|| {
            let reader = reader_of(path, false).ok()?;
            let idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let t = media(true).ok()?;
            guid(&t, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            unsafe { reader.SetCurrentMediaType(idx, None, &t) }.ok()?;
            let actual = unsafe { reader.GetCurrentMediaType(idx) }.ok()?;
            let packed = unsafe { actual.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
            let (w, h) = ((packed >> 32) as usize, (packed & 0xFFFF_FFFF) as usize);
            let stride = unsafe { actual.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;
            let mut pictures = Vec::new();
            loop {
                let (mut flags, mut ts) = (0u32, 0i64);
                let mut samp: Option<IMFSample> = None;
                unsafe {
                    reader.ReadSample(
                        idx,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut samp),
                    )
                }
                .ok()?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
                let Some(samp) = samp else { continue };
                if let Some(rgba) =
                    crate::shared::platform::audio::player::sample_rgba(&samp, w, h, stride)
                {
                    pictures.push(rgba);
                }
            }
            Some((w, h, pictures))
        })();
        let _ = unsafe { MFShutdown() };
        seen.filter(|(.., pictures)| !pictures.is_empty())
    }

    /// The decoded pictures of a file: how many, whether any is not one flat colour, and whether
    /// the first one is upright and unsheared (the test clip's top half is red, its bottom half
    /// blue: sampled at three columns of each). `None`: no video stream.
    fn picture_of(path: &Path) -> Option<(u32, bool, bool)> {
        let (w, h, pictures) = pictures_of(path)?;
        let varied = pictures
            .iter()
            .any(|rgba| rgba.chunks(4).any(|p| p[..3] != rgba[..3]));
        let upright = super::super::tests::red_over_blue(&pictures[0], w, h);
        Some((pictures.len() as u32, varied, upright))
    }

    /// P1-1: frames written through the pooled samples come back with their own colours (RGBA
    /// through `video` and B, G, R, x through `video_bgrx`), and a sample the encoder still
    /// holds is never written over: the picture flips between red-over-blue and blue-over-red
    /// every 3 frames, 36 frames (more than the samples kept), and each decoded frame must show
    /// its own phase.
    #[test]
    fn p1_1_pooled_frames_come_back_with_their_own_colours() {
        for bgrx in [false, true] {
            let path =
                std::env::temp_dir().join(format!("oc-p1-pool-{}-{bgrx}.mp4", std::process::id()));
            let mut sink = super::super::FileSink::open(
                &path,
                Some(super::super::VideoFmt::of(640, 360, 30)),
                false,
            )
            .expect("an encoder");
            let phase = |n: u32| (n / 3).is_multiple_of(2);
            for n in 0..36u32 {
                let (top, bottom) = match phase(n) {
                    true => ([220u8, 40, 30, 255], [30u8, 40, 220, 255]),
                    false => ([30, 40, 220, 255], [220, 40, 30, 255]),
                };
                let mut frame = vec![0u8; 640 * 360 * 4];
                for (i, px) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *px = if i / 640 < 180 { top } else { bottom };
                    if bgrx {
                        px.swap(0, 2);
                    }
                }
                let pts = Duration::from_millis(u64::from(n) * 1000 / 30);
                match bgrx {
                    true => sink.video_bgrx(&frame, pts),
                    false => sink.video(&frame, pts),
                }
                .unwrap();
            }
            sink.finish().unwrap();
            let (w, h, pictures) = pictures_of(&path).expect("pictures");
            let _ = std::fs::remove_file(&path);
            assert_eq!(pictures.len(), 36, "bgrx {bgrx}");
            for (n, rgba) in pictures.iter().enumerate() {
                let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..][..3];
                let (top, bottom) = (at(w / 4, h / 4), at(w / 4, h * 3 / 4));
                let red_top = top[0] > top[2] && bottom[2] > bottom[0];
                let blue_top = top[2] > top[0] && bottom[0] > bottom[2];
                assert!(
                    if phase(n as u32) { red_top } else { blue_top },
                    "bgrx {bgrx}, frame {n}: top {top:?}, bottom {bottom:?}"
                );
            }
        }
    }

    /// R-17: the MF encoding parameter store carries rate-control, 2 s GOP, B=0, closed GOP,
    /// CABAC for Main profile, NO CABAC for Baseline profile (Baseline forbids CABAC), and no
    /// camera hint.
    #[test]
    fn r17_h264_encoding_parameters_set_rate_mode_gop_and_zero_b_frames() {
        thread_init();
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.expect("MFStartup");
        let v30 = VideoFmt::of(1920, 1080, 30);
        let rate = RatePlan::for_video(v30);
        let main_params = h264_encoding_parameters(
            v30,
            eAVEncCommonRateControlMode_Quality,
            eAVEncH264VProfile_Main,
        )
        .expect("main params");
        unsafe {
            assert_eq!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncCommonRateControlMode)
                    .unwrap(),
                eAVEncCommonRateControlMode_Quality.0 as u32
            );
            assert_eq!(
                main_params.GetUINT32(&CODECAPI_AVEncCommonQuality).unwrap(),
                rate.mf_quality
            );
            assert_eq!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncCommonMaxBitRate)
                    .unwrap(),
                rate.peak_bps
            );
            assert_eq!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncCommonMeanBitRate)
                    .unwrap(),
                rate.mean_bps
            );
            assert_eq!(
                main_params.GetUINT32(&CODECAPI_AVEncMPVGOPSize).unwrap(),
                60
            );
            assert_eq!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount)
                    .unwrap(),
                0
            );
            assert_eq!(main_params.GetUINT32(&CODECAPI_AVEncMPVGOPOpen).unwrap(), 0);
            assert_eq!(
                main_params.GetUINT32(&CODECAPI_AVEncMPVGOPSInSeq).unwrap(),
                1
            );
            assert_eq!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncH264CABACEnable)
                    .unwrap(),
                1
            );
            assert!(
                main_params
                    .GetUINT32(&CODECAPI_AVEncVideoContentType)
                    .is_err(),
                "camera hint must not be set for screen recording"
            );
        }

        // Baseline profile forbids CABAC: CABAC must not be set, B=0 still set.
        let base_params = h264_encoding_parameters(
            v30,
            eAVEncCommonRateControlMode_Quality,
            eAVEncH264VProfile_Base,
        )
        .expect("baseline params");
        unsafe {
            assert!(
                base_params
                    .GetUINT32(&CODECAPI_AVEncH264CABACEnable)
                    .is_err(),
                "Baseline profile must not set CABAC"
            );
            assert_eq!(
                base_params
                    .GetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount)
                    .unwrap(),
                0
            );
            assert_eq!(
                base_params.GetUINT32(&CODECAPI_AVEncMPVGOPSize).unwrap(),
                60
            );
        }

        let v60 = VideoFmt::of(1920, 1080, 60);
        let vbr = h264_encoding_parameters(
            v60,
            eAVEncCommonRateControlMode_PeakConstrainedVBR,
            eAVEncH264VProfile_Main,
        )
        .expect("vbr params");
        unsafe {
            assert_eq!(
                vbr.GetUINT32(&CODECAPI_AVEncCommonRateControlMode).unwrap(),
                eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32
            );
            assert_eq!(vbr.GetUINT32(&CODECAPI_AVEncMPVGOPSize).unwrap(), 120);
            assert_eq!(
                vbr.GetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount)
                    .unwrap(),
                0
            );
        }
        let _ = unsafe { MFShutdown() };
    }

    /// R-17: SetInputMediaType negotiation must never pass `None` for `pEncodingParameters`, tries
    /// Quality mode first, and falls back to PeakConstrainedVBR with the same profile rules.
    #[test]
    fn r17_set_input_media_type_passes_encoding_params_and_falls_back_quality_to_vbr() {
        thread_init();
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.expect("MFStartup");
        let v30 = VideoFmt::of(1920, 1080, 30);

        // Quality accepted on first try: must receive Some(params) with Quality mode + CABAC.
        let mut seen_modes = Vec::new();
        negotiate_h264_input(v30, eAVEncH264VProfile_Main, |params| {
            let p = params.expect("SetInputMediaType must receive Some(pEncodingParameters)");
            let mode = unsafe { p.GetUINT32(&CODECAPI_AVEncCommonRateControlMode) }?;
            let cabac = unsafe { p.GetUINT32(&CODECAPI_AVEncH264CABACEnable) }?;
            assert_eq!(cabac, 1);
            seen_modes.push(mode);
            Ok(())
        })
        .expect("quality succeeds");
        assert_eq!(
            seen_modes,
            vec![eAVEncCommonRateControlMode_Quality.0 as u32]
        );

        // Quality rejected on Baseline: falls back to PeakConstrainedVBR, still Some(params), no CABAC.
        let mut fallback_modes = Vec::new();
        negotiate_h264_input(v30, eAVEncH264VProfile_Base, |params| {
            let p = params.expect("SetInputMediaType must receive Some(pEncodingParameters)");
            let mode = unsafe { p.GetUINT32(&CODECAPI_AVEncCommonRateControlMode) }?;
            assert!(
                unsafe { p.GetUINT32(&CODECAPI_AVEncH264CABACEnable) }.is_err(),
                "Baseline negotiation must not set CABAC"
            );
            fallback_modes.push(mode);
            if mode == eAVEncCommonRateControlMode_Quality.0 as u32 {
                Err(windows::core::Error::empty())
            } else {
                Ok(())
            }
        })
        .expect("vbr fallback succeeds");
        assert_eq!(
            fallback_modes,
            vec![
                eAVEncCommonRateControlMode_Quality.0 as u32,
                eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
            ]
        );
        let _ = unsafe { MFShutdown() };
    }

    /// R-17: when Main profile cannot confirm B=0, the opener cleans up and reopens with Baseline.
    #[test]
    fn r17_main_profile_falls_back_to_baseline_when_b_frames_unconfirmed() {
        // B=0 confirmed on Main -> stays on Main, no cleanup.
        let mut tried = Vec::new();
        let mut cleaned = 0u32;
        let chosen = open_h264_guaranteeing_no_b_frames(
            true,
            |profile| {
                tried.push(profile);
                Ok((profile, true))
            },
            |&(_, b_zero)| b_zero,
            |_| cleaned += 1,
        )
        .expect("main confirmed");
        assert_eq!(tried, vec![eAVEncH264VProfile_Main]);
        assert_eq!(chosen.0, eAVEncH264VProfile_Main);
        assert_eq!(cleaned, 0);

        // B=0 NOT confirmed on Main -> cleans up and reopens with Baseline.
        let mut tried = Vec::new();
        let mut cleaned = 0u32;
        let chosen = open_h264_guaranteeing_no_b_frames(
            true,
            |profile| {
                tried.push(profile);
                Ok((profile, profile == eAVEncH264VProfile_Base))
            },
            |&(_, b_zero)| b_zero,
            |_| cleaned += 1,
        )
        .expect("baseline fallback");
        assert_eq!(
            tried,
            vec![eAVEncH264VProfile_Main, eAVEncH264VProfile_Base]
        );
        assert_eq!(chosen.0, eAVEncH264VProfile_Base);
        assert_eq!(cleaned, 1);

        // Audio-only (has_video = false) -> never reopens with Baseline.
        let mut tried = Vec::new();
        let mut cleaned = 0u32;
        let chosen = open_h264_guaranteeing_no_b_frames(
            false,
            |profile| {
                tried.push(profile);
                Ok((profile, false))
            },
            |&(_, b_zero)| b_zero,
            |_| cleaned += 1,
        )
        .expect("audio only");
        assert_eq!(tried, vec![eAVEncH264VProfile_Main]);
        assert_eq!(chosen.0, eAVEncH264VProfile_Main);
        assert_eq!(cleaned, 0);
    }

    /// A video trim that writes no picture at all (here a range past the end of the clip) is an
    /// error, never a sound-only file (the `written == 0` guard); the original is untouched.
    #[test]
    fn a_trim_that_writes_no_picture_is_an_error_not_a_sound_only_file() {
        let dir = std::env::temp_dir().join(format!("oc-trim-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("rec.mp4");
        if let Err(why) = super::super::tests::write_clip(&src, true, 30) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), not run");
        }
        let before = std::fs::read(&src).unwrap();
        let out = dir.join("out.mp4");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let done = super::super::trim_exact(
            &src,
            &out,
            Duration::from_secs(10),
            Duration::from_secs(11),
            false,
            &stop,
            &mut |_| {},
        );
        assert!(done.is_err(), "no picture: {done:?}");
        assert_eq!(
            std::fs::read(&src).unwrap(),
            before,
            "the original is untouched"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// U05B-2: the real trim on Windows (Media Foundation): MP4 with sound, and audio only (M4A).
    /// A PC without the H.264 / AAC encoders skips with a note.
    #[test]
    fn a_real_trim_keeps_the_range_and_leaves_the_original() {
        super::super::tests::trim_a_real_clip("mp4", true, length_of, picture_of);
        super::super::tests::trim_a_real_clip("m4a", false, length_of, picture_of);
    }

    /// P-10: the whole of a 10 s clip (sound + picture) is trimmed without the sink writer
    /// stalling (video written all before the sound stalled `WriteSample` for ~15 s per second of
    /// picture: a 57 min recording sat at 0 %). The copy keeps the length. A PC without the
    /// encoders skips with a note.
    #[test]
    fn p10_a_full_range_trim_of_a_long_clip_does_not_stall() {
        let dir = std::env::temp_dir().join(format!("oc-p10-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, out) = (dir.join("rec.mp4"), dir.join("out.mp4"));
        if let Err(why) = super::super::tests::write_clip(&src, true, 300) {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("no sink here ({why}), not run");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (s2, o2) = (src.clone(), out.clone());
        std::thread::spawn(move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let done = super::super::trim_exact(
                &s2,
                &o2,
                Duration::ZERO,
                Duration::from_secs(10),
                false,
                &stop,
                &mut |_| {},
            );
            let _ = tx.send(done);
        });
        let done = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("the trim stalled (10 s of clip, 60 s allowed)");
        assert_eq!(done, Ok(()));
        let kept = length_of(&out).expect("a length").as_secs_f64();
        assert!((kept - 10.0).abs() <= 0.2, "{kept} s kept of 10 s");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A measurement, not a check (`OC_TRIM_SRC=<recording.mp4> OC_TRIM_SECS=<n>`, `--ignored
    /// --nocapture`): the exact cut of the first seconds of a real recording, with its time. The
    /// process' peak memory is read from outside (Task Manager's peak working set).
    #[test]
    #[ignore = "a measurement: needs OC_TRIM_SRC"]
    fn measure_the_exact_cut_of_a_real_recording() {
        let Ok(src) = std::env::var("OC_TRIM_SRC") else {
            return;
        };
        let secs: u64 = std::env::var("OC_TRIM_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(10);
        let out = std::env::temp_dir().join(format!("oc-measure-{}.mp4", std::process::id()));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let began = std::time::Instant::now();
        let done = super::super::trim_exact(
            Path::new(&src),
            &out,
            Duration::ZERO,
            Duration::from_secs(secs),
            false,
            &stop,
            &mut |_| {},
        );
        eprintln!("exact cut of {secs} s: {done:?} in {:?}", began.elapsed());
        let _ = std::fs::remove_file(out);
    }

    /// A sample let go of after the writer is gone is dropped, not kept (it would be a cycle with
    /// the callback that holds the list), and the list keeps at most `KEPT_BUFFERS`.
    #[test]
    fn p1_1_a_sample_let_go_of_late_is_dropped_not_kept() {
        let list = Mutex::new(Some(Vec::new()));
        let kept = Arc::new(());
        for _ in 0..KEPT_BUFFERS + 3 {
            shelve(&list, kept.clone());
        }
        assert_eq!(
            list.lock().unwrap().as_ref().map(Vec::len),
            Some(KEPT_BUFFERS)
        );
        list.lock().unwrap().take();
        shelve(&list, kept.clone());
        assert!(list.lock().unwrap().is_none());
        assert_eq!(Arc::strong_count(&kept), 1, "nothing is left holding it");
    }
}
