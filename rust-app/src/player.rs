use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_void, CString};
use std::ptr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const GST_STATE_NULL: c_int = 1;
const GST_STATE_PAUSED: c_int = 3;
const GST_STATE_PLAYING: c_int = 4;
const GST_FORMAT_TIME: c_int = 3;
const GST_FORMAT_PERCENT: c_int = 5;
const GST_FORMAT_PERCENT_MAX: f64 = 1_000_000.0;
const GST_SEEK_FLAG_FLUSH: c_int = 1 << 0;
const GST_SEEK_FLAG_ACCURATE: c_int = 1 << 1;
const GST_SEEK_FLAG_KEY_UNIT: c_int = 1 << 2;
const GST_SEEK_TYPE_NONE: c_int = 0;
const GST_SEEK_TYPE_SET: c_int = 1;
const GST_SECOND: i64 = 1_000_000_000;

type FnGstInit = unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char);
type FnElementMake = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void;
type FnParseBin = unsafe extern "C" fn(*const c_char, c_int, *mut *mut c_void) -> *mut c_void;
type FnBinGetByName = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type FnSetState = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnQueryPos = unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int;
type FnQueryDur = unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int;
type FnElementQuery = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type FnQueryNewBuffering = unsafe extern "C" fn(c_int) -> *mut c_void;
type FnQueryParseBufPercent = unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int);
type FnQueryParseBufRange =
    unsafe extern "C" fn(*mut c_void, *mut c_int, *mut i64, *mut i64, *mut i64) -> c_int;
type FnSeekSimple = unsafe extern "C" fn(*mut c_void, c_int, c_int, i64) -> c_int;
type FnSeek = unsafe extern "C" fn(*mut c_void, c_double, c_int, c_int, c_int, i64, c_int, i64) -> c_int;
type FnSampleGetBuf = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnSampleGetCaps = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnCapsGetStruct = unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void;
type FnStructGetInt = unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> c_int;
type FnBufGetSize = unsafe extern "C" fn(*mut c_void) -> usize;
type FnBufExtract = unsafe extern "C" fn(*mut c_void, usize, *mut c_void, usize) -> usize;
type FnMiniUnref = unsafe extern "C" fn(*mut c_void);
type FnObjUnref = unsafe extern "C" fn(*mut c_void);
type FnUtilSetArg = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char);
type FnAppSinkTryPull = unsafe extern "C" fn(*mut c_void, u64) -> *mut c_void;
type FnAppSinkIsEos = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnGObjectSetPtr = unsafe extern "C" fn(*mut c_void, *const c_char, ...);

struct GstApi {
    _gst_lib: Library,
    _app_lib: Library,
    _gobj_lib: Library,
    element_make: FnElementMake,
    parse_bin: FnParseBin,
    bin_get_by_name: FnBinGetByName,
    set_state: FnSetState,
    query_pos: FnQueryPos,
    query_dur: FnQueryDur,
    element_query: FnElementQuery,
    query_new_buffering: FnQueryNewBuffering,
    query_parse_buf_percent: FnQueryParseBufPercent,
    query_parse_buf_range: FnQueryParseBufRange,
    seek_simple: FnSeekSimple,
    seek: FnSeek,
    sample_get_buf: FnSampleGetBuf,
    sample_get_caps: FnSampleGetCaps,
    caps_get_struct: FnCapsGetStruct,
    struct_get_int: FnStructGetInt,
    buf_get_size: FnBufGetSize,
    buf_extract: FnBufExtract,
    mini_unref: FnMiniUnref,
    obj_unref: FnObjUnref,
    util_set_arg: FnUtilSetArg,
    appsink_try_pull: FnAppSinkTryPull,
    appsink_is_eos: FnAppSinkIsEos,
    g_object_set_ptr: FnGObjectSetPtr,
}

unsafe impl Send for GstApi {}
unsafe impl Sync for GstApi {}

impl GstApi {
    fn load() -> Result<Self, String> {
        unsafe {
            let gst_lib = Library::new("/usr/lib64/libgstreamer-1.0.so.0")
                .or_else(|_| Library::new("libgstreamer-1.0.so.0"))
                .or_else(|_| Library::new("libgstreamer-1.0.0.dylib"))
                .or_else(|_| Library::new("/opt/homebrew/lib/libgstreamer-1.0.0.dylib"))
                .or_else(|_| Library::new("gstreamer-1.0-0.dll"))
                .map_err(|e| format!("Failed to load libgstreamer-1.0: {e}"))?;
            let app_lib = Library::new("/usr/lib64/libgstapp-1.0.so.0")
                .or_else(|_| Library::new("libgstapp-1.0.so.0"))
                .or_else(|_| Library::new("libgstapp-1.0.0.dylib"))
                .or_else(|_| Library::new("/opt/homebrew/lib/libgstapp-1.0.0.dylib"))
                .or_else(|_| Library::new("gstapp-1.0-0.dll"))
                .map_err(|e| format!("Failed to load libgstapp-1.0: {e}"))?;
            let gobj_lib = Library::new("/usr/lib64/libgobject-2.0.so.0")
                .or_else(|_| Library::new("libgobject-2.0.so.0"))
                .or_else(|_| Library::new("libgobject-2.0.0.dylib"))
                .or_else(|_| Library::new("/opt/homebrew/lib/libgobject-2.0.0.dylib"))
                .or_else(|_| Library::new("gobject-2.0-0.dll"))
                .map_err(|e| format!("Failed to load libgobject-2.0: {e}"))?;

            // On Linux desktops (especially Pascal/NVIDIA & Vulkan video drivers), hardware decoders
            // (vulkanh264dec / nvh264dec / vah264dec) often corrupt HLS streams & Hi10P anime with
            // macroblocking / green-pink "loose cable TV" glitches when downloading frames into appsink.
            // Use rock-solid multi-threaded libav (avdec_h264 / avdec_h265) unless the user overrides it.
            #[cfg(target_os = "linux")]
            if std::env::var_os("GST_PLUGIN_FEATURE_RANK").is_none() {
                std::env::set_var(
                    "GST_PLUGIN_FEATURE_RANK",
                    "vulkanh264dec:NONE,vulkanh265dec:NONE,nvh264dec:NONE,nvh265dec:NONE,vah264dec:NONE,vah265dec:NONE",
                );
            }

            let gst_init: FnGstInit = *gst_lib
                .get(b"gst_init\0")
                .map_err(|e| format!("missing gst_init: {e}"))?;
            gst_init(ptr::null_mut(), ptr::null_mut());

            macro_rules! sym {
                ($lib:expr, $name:literal, $ty:ty) => {
                    *$lib
                        .get::<$ty>(concat!($name, "\0").as_bytes())
                        .map_err(|e| format!("missing {}: {e}", $name))?
                };
            }

            Ok(Self {
                element_make: sym!(gst_lib, "gst_element_factory_make", FnElementMake),
                parse_bin: sym!(gst_lib, "gst_parse_bin_from_description", FnParseBin),
                bin_get_by_name: sym!(gst_lib, "gst_bin_get_by_name", FnBinGetByName),
                set_state: sym!(gst_lib, "gst_element_set_state", FnSetState),
                query_pos: sym!(gst_lib, "gst_element_query_position", FnQueryPos),
                query_dur: sym!(gst_lib, "gst_element_query_duration", FnQueryDur),
                element_query: sym!(gst_lib, "gst_element_query", FnElementQuery),
                query_new_buffering: sym!(gst_lib, "gst_query_new_buffering", FnQueryNewBuffering),
                query_parse_buf_percent: sym!(
                    gst_lib,
                    "gst_query_parse_buffering_percent",
                    FnQueryParseBufPercent
                ),
                query_parse_buf_range: sym!(
                    gst_lib,
                    "gst_query_parse_buffering_range",
                    FnQueryParseBufRange
                ),
                seek_simple: sym!(gst_lib, "gst_element_seek_simple", FnSeekSimple),
                seek: sym!(gst_lib, "gst_element_seek", FnSeek),
                sample_get_buf: sym!(gst_lib, "gst_sample_get_buffer", FnSampleGetBuf),
                sample_get_caps: sym!(gst_lib, "gst_sample_get_caps", FnSampleGetCaps),
                caps_get_struct: sym!(gst_lib, "gst_caps_get_structure", FnCapsGetStruct),
                struct_get_int: sym!(gst_lib, "gst_structure_get_int", FnStructGetInt),
                buf_get_size: sym!(gst_lib, "gst_buffer_get_size", FnBufGetSize),
                buf_extract: sym!(gst_lib, "gst_buffer_extract", FnBufExtract),
                mini_unref: sym!(gst_lib, "gst_mini_object_unref", FnMiniUnref),
                obj_unref: sym!(gst_lib, "gst_object_unref", FnObjUnref),
                util_set_arg: sym!(gst_lib, "gst_util_set_object_arg", FnUtilSetArg),
                appsink_try_pull: sym!(app_lib, "gst_app_sink_try_pull_sample", FnAppSinkTryPull),
                appsink_is_eos: sym!(app_lib, "gst_app_sink_is_eos", FnAppSinkIsEos),
                g_object_set_ptr: sym!(gobj_lib, "g_object_set", FnGObjectSetPtr),
                _gst_lib: gst_lib,
                _app_lib: app_lib,
                _gobj_lib: gobj_lib,
            })
        }
    }
}

pub struct FrameSlot {
    pub frame_id: u64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Default for FrameSlot {
    fn default() -> Self {
        Self {
            frame_id: 0,
            width: 0,
            height: 0,
            rgba: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PlaybackStatus {
    pub has_media: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub buffered_sec: f64,
    pub buffer_percent: i32,
    pub is_playing: bool,
    pub is_loading: bool,
    pub eos: bool,
    pub video_width: usize,
    pub video_height: usize,
    pub error: Option<String>,
}

enum PlayerCmd {
    Open { url: String, start_sec: f64 },
    TogglePause,
    SetPaused(bool),
    SeekSec(f64),
    SetVolume(f64),
    SetMute(bool),
    SetRate(f64),
    SetNormalize(bool),
    SetAudioMix { voice: f64, bgm: f64 },
    Stop,
    Shutdown,
}

/// Computes normalized Mid/Side matrix coefficients `(a, b)` strictly inside `[-1.0, 1.0]`,
/// makeup `gain` (`>= 1.0`) for a separate `volume` element, and 10-band EQ dB gains
/// for separating centered character dialogue from wide stereo BGM/SFX.
/// When `voice == bgm`, matrix is diagonal identity, `gain == 1.0`, and all EQ bands are `0.0`.
pub fn compute_voice_bgm_dsp(voice_vol: f64, bgm_vol: f64) -> ((f64, f64), f64, [f64; 10]) {
    let v = voice_vol.clamp(0.0, 2.0);
    let m = bgm_vol.clamp(0.0, 2.0);
    let raw_a = 0.5 * (v + m);
    let raw_b = 0.5 * (v - m);

    // GStreamer `audiomixmatrix` rejects any coefficient outside [-1.0, 1.0]
    let scale = raw_a.abs().max(raw_b.abs()).max(1.0);
    let a = (raw_a / scale).clamp(-1.0, 1.0);
    let b = (raw_b / scale).clamp(-1.0, 1.0);

    let diff = (v - m).clamp(-2.0, 2.0);
    let eq = if diff >= 0.0 {
        // Strong speech-core focus (474-3770 Hz), duck sub-bass & highs/air
        [
            (-7.5 * diff).clamp(-24.0, 12.0), // band0: 29 Hz
            (-6.5 * diff).clamp(-24.0, 12.0), // band1: 59 Hz
            (-5.0 * diff).clamp(-24.0, 12.0), // band2: 119 Hz
            (0.5 * diff).clamp(-24.0, 12.0),  // band3: 237 Hz
            (3.0 * diff).clamp(-24.0, 12.0),  // band4: 474 Hz
            (4.5 * diff).clamp(-24.0, 12.0),  // band5: 947 Hz
            (4.0 * diff).clamp(-24.0, 12.0),  // band6: 1889 Hz
            (2.2 * diff).clamp(-24.0, 12.0),  // band7: 3770 Hz
            (-4.0 * diff).clamp(-24.0, 12.0), // band8: 7523 Hz
            (-5.0 * diff).clamp(-24.0, 12.0), // band9: 15011 Hz
        ]
    } else {
        // Strong vocal carve (474-3770 Hz) while keeping bass & stereo ambience
        let k = -diff; // positive magnitude in (0, 2]
        [
            (1.2 * k).clamp(-24.0, 12.0),   // band0: 29 Hz
            (1.5 * k).clamp(-24.0, 12.0),   // band1: 59 Hz
            (0.8 * k).clamp(-24.0, 12.0),   // band2: 119 Hz
            (-3.0 * k).clamp(-24.0, 12.0),  // band3: 237 Hz
            (-8.0 * k).clamp(-24.0, 12.0),  // band4: 474 Hz
            (-11.0 * k).clamp(-24.0, 12.0), // band5: 947 Hz
            (-10.0 * k).clamp(-24.0, 12.0), // band6: 1889 Hz
            (-5.5 * k).clamp(-24.0, 12.0),  // band7: 3770 Hz
            (1.2 * k).clamp(-24.0, 12.0),   // band8: 7523 Hz
            (1.6 * k).clamp(-24.0, 12.0),   // band9: 15011 Hz
        ]
    };

    ((a, b), scale, eq)
}

unsafe fn apply_audio_mix(
    api: &GstApi,
    ms_matrix: *mut c_void,
    mix_gain: *mut c_void,
    voice_eq: *mut c_void,
    voice_vol: f64,
    bgm_vol: f64,
) {
    let ((a, b), gain, eq) = compute_voice_bgm_dsp(voice_vol, bgm_vol);
    if !ms_matrix.is_null() {
        let prop_mat = CString::new("matrix").unwrap();
        let val = CString::new(format!(
            "<< (double){a:.4}, (double){b:.4} >, < (double){b:.4}, (double){a:.4} >>"
        ))
        .unwrap();
        (api.util_set_arg)(ms_matrix, prop_mat.as_ptr(), val.as_ptr());
    }
    if !mix_gain.is_null() {
        let prop_vol = CString::new("volume").unwrap();
        let val = CString::new(format!("{gain:.4}")).unwrap();
        (api.util_set_arg)(mix_gain, prop_vol.as_ptr(), val.as_ptr());
    }
    if !voice_eq.is_null() {
        for (i, band_gain) in eq.iter().enumerate() {
            let prop = CString::new(format!("band{i}")).unwrap();
            let val = CString::new(format!("{band_gain:.2}")).unwrap();
            (api.util_set_arg)(voice_eq, prop.as_ptr(), val.as_ptr());
        }
    }
}

pub struct GstPlayer {
    tx: Sender<PlayerCmd>,
    pub frame: Arc<Mutex<FrameSlot>>,
    pub status: Arc<Mutex<PlaybackStatus>>,
}

impl GstPlayer {
    pub fn new(
        ctx: egui::Context,
        initial_volume: f64,
        initial_normalize: bool,
        initial_voice: f64,
        initial_bgm: f64,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<PlayerCmd>();
        let frame = Arc::new(Mutex::new(FrameSlot::default()));
        let status = Arc::new(Mutex::new(PlaybackStatus::default()));

        let f_clone = Arc::clone(&frame);
        let s_clone = Arc::clone(&status);

        thread::spawn(move || {
            player_thread(
                rx,
                f_clone,
                s_clone,
                ctx,
                initial_volume,
                initial_normalize,
                initial_voice,
                initial_bgm,
            )
        });

        Self { tx, frame, status }
    }

    pub fn open(&self, url: String, start_sec: f64) {
        let _ = self.tx.send(PlayerCmd::Open { url, start_sec });
    }

    pub fn toggle_pause(&self) {
        let _ = self.tx.send(PlayerCmd::TogglePause);
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.tx.send(PlayerCmd::SetPaused(paused));
    }

    pub fn seek_sec(&self, sec: f64) {
        let _ = self.tx.send(PlayerCmd::SeekSec(sec.max(0.0)));
    }

    pub fn set_volume(&self, vol: f64) {
        let _ = self.tx.send(PlayerCmd::SetVolume(vol.clamp(0.0, 2.0)));
    }

    pub fn set_mute(&self, mute: bool) {
        let _ = self.tx.send(PlayerCmd::SetMute(mute));
    }

    pub fn set_rate(&self, rate: f64) {
        let _ = self.tx.send(PlayerCmd::SetRate(rate.clamp(0.25, 4.0)));
    }

    pub fn set_normalize(&self, on: bool) {
        let _ = self.tx.send(PlayerCmd::SetNormalize(on));
    }

    pub fn set_audio_mix(&self, voice: f64, bgm: f64) {
        let _ = self.tx.send(PlayerCmd::SetAudioMix {
            voice: voice.clamp(0.0, 2.0),
            bgm: bgm.clamp(0.0, 2.0),
        });
    }

    pub fn stop(&self) {
        let _ = self.tx.send(PlayerCmd::Stop);
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        let _ = self.tx.send(PlayerCmd::Shutdown);
    }
}

struct ActivePipeline {
    pipe: *mut c_void,
    vsink: *mut c_void,
    ms_matrix: *mut c_void,
    mix_gain: *mut c_void,
    voice_eq: *mut c_void,
    playing: bool,
    pending_start_sec: Option<f64>,
    rate: f64,
    last_frame_id: u64,
    eos_reported: bool,
    opened_at: Instant,
    timed_out: bool,
}

fn destroy_pipeline(api: &GstApi, active: &mut Option<ActivePipeline>) {
    if let Some(ap) = active.take() {
        unsafe {
            (api.set_state)(ap.pipe, GST_STATE_NULL);
            if !ap.ms_matrix.is_null() {
                (api.obj_unref)(ap.ms_matrix);
            }
            if !ap.mix_gain.is_null() {
                (api.obj_unref)(ap.mix_gain);
            }
            if !ap.voice_eq.is_null() {
                (api.obj_unref)(ap.voice_eq);
            }
            (api.obj_unref)(ap.vsink);
            (api.obj_unref)(ap.pipe);
        }
    }
}

fn open_pipeline(
    api: &GstApi,
    url: &str,
    start_sec: f64,
    volume: f64,
    muted: bool,
    rate: f64,
    normalize: bool,
    voice_vol: f64,
    bgm_vol: f64,
) -> Result<ActivePipeline, String> {
    unsafe {
        let playbin_name = CString::new("playbin3").unwrap();
        let pipe = (api.element_make)(playbin_name.as_ptr(), ptr::null());
        if pipe.is_null() {
            return Err("Не удалось создать GStreamer playbin3".to_string());
        }

        let bin_desc = CString::new(
            "videoconvert ! video/x-raw,format=RGBA ! appsink name=vsink sync=true max-buffers=2 drop=true",
        )
        .unwrap();
        let vbin = (api.parse_bin)(bin_desc.as_ptr(), 1, ptr::null_mut());
        if vbin.is_null() {
            (api.obj_unref)(pipe);
            return Err("Не удалось создать video-sink".to_string());
        }

        let vsink_name = CString::new("vsink").unwrap();
        let vsink = (api.bin_get_by_name)(vbin, vsink_name.as_ptr());
        if vsink.is_null() {
            (api.obj_unref)(vbin);
            (api.obj_unref)(pipe);
            return Err("appsink vsink не найден".to_string());
        }

        let mut asink = (api.element_make)(CString::new("autoaudiosink").unwrap().as_ptr(), ptr::null());
        if asink.is_null() {
            asink = (api.element_make)(CString::new("pulsesink").unwrap().as_ptr(), ptr::null());
        }
        if asink.is_null() {
            asink = (api.element_make)(CString::new("fakesink").unwrap().as_ptr(), ptr::null());
        }

        let prop_uri = CString::new("uri").unwrap();
        let uri_c = CString::new(url).map_err(|_| "Invalid stream URI".to_string())?;
        (api.util_set_arg)(pipe, prop_uri.as_ptr(), uri_c.as_ptr());

        let prop_vsink = CString::new("video-sink").unwrap();
        (api.g_object_set_ptr)(pipe, prop_vsink.as_ptr(), vbin, ptr::null::<c_char>());

        if !asink.is_null() {
            let prop_asink = CString::new("audio-sink").unwrap();
            (api.g_object_set_ptr)(pipe, prop_asink.as_ptr(), asink, ptr::null::<c_char>());
        }

        let mut ms_matrix: *mut c_void = ptr::null_mut();
        let mut mix_gain: *mut c_void = ptr::null_mut();
        let mut voice_eq: *mut c_void = ptr::null_mut();

        let mix_part = "audioconvert ! audio/x-raw,channels=2,format=F32LE ! audiomixmatrix name=ms_matrix in-channels=2 out-channels=2 matrix=\"<< (double)1.0, (double)0.0 >, < (double)0.0, (double)1.0 >>\" ! volume name=mix_gain volume=1.0 ! equalizer-10bands name=voice_eq";
        let desc_full = if normalize {
            format!(
                "{mix_part} ! audiodynamic mode=compressor characteristics=soft-knee threshold=0.35 ratio=0.35 ! rgvolume pre-amp=3.0 ! audioconvert"
            )
        } else {
            format!("{mix_part} ! audioconvert")
        };
        let desc_fallback = if normalize {
            format!(
                "{mix_part} ! audiodynamic mode=compressor characteristics=soft-knee threshold=0.35 ratio=0.35 ! audioconvert"
            )
        } else {
            format!("{mix_part} ! audioconvert")
        };
        let mut abin = (api.parse_bin)(CString::new(desc_full).unwrap().as_ptr(), 1, ptr::null_mut());
        if abin.is_null() {
            abin = (api.parse_bin)(CString::new(desc_fallback).unwrap().as_ptr(), 1, ptr::null_mut());
        }
        if abin.is_null() && normalize {
            let norm_only = CString::new(
                "audioconvert ! audiodynamic mode=compressor characteristics=soft-knee threshold=0.35 ratio=0.35 ! audioconvert",
            )
            .unwrap();
            abin = (api.parse_bin)(norm_only.as_ptr(), 1, ptr::null_mut());
        }
        if !abin.is_null() {
            ms_matrix = (api.bin_get_by_name)(abin, CString::new("ms_matrix").unwrap().as_ptr());
            mix_gain = (api.bin_get_by_name)(abin, CString::new("mix_gain").unwrap().as_ptr());
            voice_eq = (api.bin_get_by_name)(abin, CString::new("voice_eq").unwrap().as_ptr());
            apply_audio_mix(api, ms_matrix, mix_gain, voice_eq, voice_vol, bgm_vol);
            let prop_afilter = CString::new("audio-filter").unwrap();
            (api.g_object_set_ptr)(pipe, prop_afilter.as_ptr(), abin, ptr::null::<c_char>());
        }

        let prop_vol = CString::new("volume").unwrap();
        let vol_c = CString::new(format!("{volume:.3}")).unwrap();
        (api.util_set_arg)(pipe, prop_vol.as_ptr(), vol_c.as_ptr());

        let prop_mute = CString::new("mute").unwrap();
        let mute_c = CString::new(if muted { "true" } else { "false" }).unwrap();
        (api.util_set_arg)(pipe, prop_mute.as_ptr(), mute_c.as_ptr());

        (api.set_state)(pipe, GST_STATE_PLAYING);

        Ok(ActivePipeline {
            pipe,
            vsink,
            ms_matrix,
            mix_gain,
            voice_eq,
            playing: true,
            pending_start_sec: if start_sec > 2.0 { Some(start_sec) } else { None },
            rate,
            last_frame_id: 0,
            eos_reported: false,
            opened_at: Instant::now(),
            timed_out: false,
        })
    }
}

fn player_thread(
    rx: Receiver<PlayerCmd>,
    frame_slot: Arc<Mutex<FrameSlot>>,
    status_slot: Arc<Mutex<PlaybackStatus>>,
    ctx: egui::Context,
    initial_volume: f64,
    initial_normalize: bool,
    initial_voice: f64,
    initial_bgm: f64,
) {
    let api = match GstApi::load() {
        Ok(a) => a,
        Err(e) => {
            if let Ok(mut s) = status_slot.lock() {
                s.error = Some(e);
            }
            ctx.request_repaint();
            return;
        }
    };

    let mut active: Option<ActivePipeline> = None;
    let mut current_url: Option<String> = None;
    let mut volume = initial_volume.clamp(0.0, 2.0);
    let mut muted = false;
    let mut rate = 1.0f64;
    let mut normalize = initial_normalize;
    let mut voice_vol = initial_voice.clamp(0.0, 2.0);
    let mut bgm_vol = initial_bgm.clamp(0.0, 2.0);
    let mut scratch = Vec::<u8>::new();
    let mut frame_counter = 0u64;
    let mut last_query = Instant::now();
    let mut last_buf_query = Instant::now();

    let w_key = CString::new("width").unwrap();
    let h_key = CString::new("height").unwrap();
    let prop_vol = CString::new("volume").unwrap();
    let prop_mute = CString::new("mute").unwrap();

    loop {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                PlayerCmd::Open { url, start_sec } => {
                    current_url = Some(url.clone());
                    destroy_pipeline(&api, &mut active);
                    {
                        if let Ok(mut f) = frame_slot.lock() {
                            f.width = 0;
                            f.height = 0;
                            f.rgba.clear();
                            f.frame_id = f.frame_id.wrapping_add(1);
                        }
                        if let Ok(mut s) = status_slot.lock() {
                            *s = PlaybackStatus {
                                has_media: true,
                                is_loading: true,
                                is_playing: true,
                                position_sec: start_sec.max(0.0),
                                ..Default::default()
                            };
                        }
                    }
                    match open_pipeline(
                        &api,
                        &url,
                        start_sec,
                        volume,
                        muted,
                        rate,
                        normalize,
                        voice_vol,
                        bgm_vol,
                    ) {
                        Ok(ap) => active = Some(ap),
                        Err(err) => {
                            if let Ok(mut s) = status_slot.lock() {
                                s.is_loading = false;
                                s.is_playing = false;
                                s.error = Some(err);
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                PlayerCmd::TogglePause => {
                    if let Some(ref mut ap) = active {
                        ap.playing = !ap.playing;
                        unsafe {
                            (api.set_state)(
                                ap.pipe,
                                if ap.playing { GST_STATE_PLAYING } else { GST_STATE_PAUSED },
                            );
                        }
                        if let Ok(mut s) = status_slot.lock() {
                            s.is_playing = ap.playing;
                        }
                        ctx.request_repaint();
                    }
                }
                PlayerCmd::SetPaused(paused) => {
                    if let Some(ref mut ap) = active {
                        ap.playing = !paused;
                        unsafe {
                            (api.set_state)(
                                ap.pipe,
                                if ap.playing { GST_STATE_PLAYING } else { GST_STATE_PAUSED },
                            );
                        }
                        if let Ok(mut s) = status_slot.lock() {
                            s.is_playing = ap.playing;
                        }
                        ctx.request_repaint();
                    }
                }
                PlayerCmd::SeekSec(sec) => {
                    if let Some(ref mut ap) = active {
                        ap.pending_start_sec = None;
                        ap.eos_reported = false;
                        let target_ns = (sec.max(0.0) * GST_SECOND as f64) as i64;
                        unsafe {
                            if (ap.rate - 1.0).abs() < 0.01 {
                                (api.seek_simple)(
                                    ap.pipe,
                                    GST_FORMAT_TIME,
                                    GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_KEY_UNIT,
                                    target_ns,
                                );
                            } else {
                                (api.seek)(
                                    ap.pipe,
                                    ap.rate,
                                    GST_FORMAT_TIME,
                                    GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE,
                                    GST_SEEK_TYPE_SET,
                                    target_ns,
                                    GST_SEEK_TYPE_NONE,
                                    -1,
                                );
                            }
                        }
                        if let Ok(mut s) = status_slot.lock() {
                            s.position_sec = sec;
                            s.eos = false;
                        }
                        ctx.request_repaint();
                    }
                }
                PlayerCmd::SetVolume(vol) => {
                    volume = vol;
                    if let Some(ref ap) = active {
                        let vol_c = CString::new(format!("{volume:.3}")).unwrap();
                        unsafe { (api.util_set_arg)(ap.pipe, prop_vol.as_ptr(), vol_c.as_ptr()) };
                    }
                }
                PlayerCmd::SetMute(m) => {
                    muted = m;
                    if let Some(ref ap) = active {
                        let mute_c = CString::new(if muted { "true" } else { "false" }).unwrap();
                        unsafe { (api.util_set_arg)(ap.pipe, prop_mute.as_ptr(), mute_c.as_ptr()) };
                    }
                }
                PlayerCmd::SetRate(new_rate) => {
                    rate = new_rate;
                    if let Some(ref mut ap) = active {
                        ap.rate = new_rate;
                        let mut cur_ns = 0i64;
                        unsafe {
                            if (api.query_pos)(ap.pipe, GST_FORMAT_TIME, &mut cur_ns) != 0 {
                                (api.seek)(
                                    ap.pipe,
                                    ap.rate,
                                    GST_FORMAT_TIME,
                                    GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE,
                                    GST_SEEK_TYPE_SET,
                                    cur_ns.max(0),
                                    GST_SEEK_TYPE_NONE,
                                    -1,
                                );
                            }
                        }
                    }
                }
                PlayerCmd::SetNormalize(on) => {
                    if normalize != on {
                        normalize = on;
                        if let (Some(ap), Some(ref url)) = (active.as_ref(), current_url.clone()) {
                            let mut pos_ns = 0i64;
                            let resume = unsafe {
                                if (api.query_pos)(ap.pipe, GST_FORMAT_TIME, &mut pos_ns) != 0 && pos_ns > 0 {
                                    pos_ns as f64 / GST_SECOND as f64
                                } else {
                                    0.0
                                }
                            };
                            let was_playing = ap.playing;
                            destroy_pipeline(&api, &mut active);
                            if let Ok(mut new_ap) = open_pipeline(
                                &api,
                                url,
                                resume,
                                volume,
                                muted,
                                rate,
                                normalize,
                                voice_vol,
                                bgm_vol,
                            ) {
                                if !was_playing {
                                    new_ap.playing = false;
                                    unsafe { (api.set_state)(new_ap.pipe, GST_STATE_PAUSED) };
                                }
                                active = Some(new_ap);
                            }
                        }
                    }
                }
                PlayerCmd::SetAudioMix { voice, bgm } => {
                    voice_vol = voice.clamp(0.0, 2.0);
                    bgm_vol = bgm.clamp(0.0, 2.0);
                    if let Some(ref ap) = active {
                        unsafe {
                            apply_audio_mix(
                                &api,
                                ap.ms_matrix,
                                ap.mix_gain,
                                ap.voice_eq,
                                voice_vol,
                                bgm_vol,
                            );
                        }
                    }
                }
                PlayerCmd::Stop => {
                    current_url = None;
                    destroy_pipeline(&api, &mut active);
                    if let Ok(mut s) = status_slot.lock() {
                        *s = PlaybackStatus::default();
                    }
                    if let Ok(mut f) = frame_slot.lock() {
                        f.width = 0;
                        f.height = 0;
                        f.rgba.clear();
                        f.frame_id = f.frame_id.wrapping_add(1);
                    }
                    ctx.request_repaint();
                }
                PlayerCmd::Shutdown => {
                    destroy_pipeline(&api, &mut active);
                    return;
                }
            }
        }

        if let Some(ref mut ap) = active {
            let sample = unsafe { (api.appsink_try_pull)(ap.vsink, 16_000_000) };
            if !sample.is_null() {
                unsafe {
                    let caps = (api.sample_get_caps)(sample);
                    let buf = (api.sample_get_buf)(sample);
                    if !caps.is_null() && !buf.is_null() {
                        let st = (api.caps_get_struct)(caps, 0);
                        let mut w: c_int = 0;
                        let mut h: c_int = 0;
                        if !st.is_null()
                            && (api.struct_get_int)(st, w_key.as_ptr(), &mut w) != 0
                            && (api.struct_get_int)(st, h_key.as_ptr(), &mut h) != 0
                            && w > 0
                            && h > 0
                        {
                            let w_us = w as usize;
                            let h_us = h as usize;
                            let expected = w_us * h_us * 4;
                            let buf_size = (api.buf_get_size)(buf);
                            if buf_size >= expected {
                                scratch.resize(buf_size, 0);
                                let copied = (api.buf_extract)(
                                    buf,
                                    0,
                                    scratch.as_mut_ptr() as *mut c_void,
                                    buf_size,
                                );
                                if copied >= expected {
                                    frame_counter = frame_counter.wrapping_add(1);
                                    if let Ok(mut f) = frame_slot.lock() {
                                        f.width = w_us;
                                        f.height = h_us;
                                        f.rgba.resize(expected, 0);
                                        let row_bytes = w_us * 4;
                                        if buf_size == expected || (buf_size % row_bytes == 0 && buf_size >= expected) {
                                            // Tightly packed rows (or height-aligned buffer like 1080 -> 1088):
                                            // never divide buf_size by h_us or every scanline shears diagonally!
                                            f.rgba.copy_from_slice(&scratch[..expected]);
                                        } else {
                                            // Handle true per-row stride padding
                                            let stride = buf_size / h_us;
                                            for y in 0..h_us {
                                                let src_off = y * stride;
                                                let dst_off = y * row_bytes;
                                                if src_off + row_bytes <= copied {
                                                    f.rgba[dst_off..dst_off + row_bytes]
                                                        .copy_from_slice(&scratch[src_off..src_off + row_bytes]);
                                                }
                                            }
                                        }
                                        f.frame_id = frame_counter;
                                        ap.last_frame_id = frame_counter;
                                    }
                                    if let Ok(mut s) = status_slot.lock() {
                                        s.is_loading = false;
                                        s.video_width = w_us;
                                        s.video_height = h_us;
                                    }
                                    ctx.request_repaint();
                                }
                            }
                        }
                    }
                    (api.mini_unref)(sample);
                }

                // Perform deferred initial seek once pipeline is actively delivering frames
                if let Some(target_sec) = ap.pending_start_sec.take() {
                    let target_ns = (target_sec * GST_SECOND as f64) as i64;
                    unsafe {
                        (api.seek_simple)(
                            ap.pipe,
                            GST_FORMAT_TIME,
                            GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_KEY_UNIT,
                            target_ns,
                        );
                    }
                }
            }

            if last_query.elapsed() >= Duration::from_millis(80) {
                last_query = Instant::now();
                let mut pos_ns = 0i64;
                let mut dur_ns = 0i64;
                let (has_pos, has_dur, is_eos) = unsafe {
                    (
                        (api.query_pos)(ap.pipe, GST_FORMAT_TIME, &mut pos_ns) != 0,
                        (api.query_dur)(ap.pipe, GST_FORMAT_TIME, &mut dur_ns) != 0,
                        (api.appsink_is_eos)(ap.vsink) != 0,
                    )
                };
                if let Ok(mut s) = status_slot.lock() {
                    if has_pos && pos_ns >= 0 {
                        s.position_sec = pos_ns as f64 / GST_SECOND as f64;
                    }
                    if has_dur && dur_ns > 0 {
                        s.duration_sec = dur_ns as f64 / GST_SECOND as f64;
                    }
                    if last_buf_query.elapsed() >= Duration::from_millis(240) {
                        last_buf_query = Instant::now();
                        unsafe {
                            let q = (api.query_new_buffering)(GST_FORMAT_PERCENT);
                            if !q.is_null() {
                                if (api.element_query)(ap.pipe, q) != 0 {
                                    let mut busy: c_int = 0;
                                    let mut pct: c_int = 0;
                                    (api.query_parse_buf_percent)(q, &mut busy, &mut pct);
                                    let mut fmt: c_int = 0;
                                    let mut bstart: i64 = 0;
                                    let mut bstop: i64 = 0;
                                    let mut best: i64 = -1;
                                    let _ = (api.query_parse_buf_range)(
                                        q,
                                        &mut fmt,
                                        &mut bstart,
                                        &mut bstop,
                                        &mut best,
                                    );
                                    s.buffer_percent = pct.clamp(0, 100);
                                    if s.duration_sec > 0.0 {
                                        if bstop > 0 && fmt == GST_FORMAT_PERCENT {
                                            s.buffered_sec = ((bstop as f64 / GST_FORMAT_PERCENT_MAX)
                                                .clamp(0.0, 1.0)
                                                * s.duration_sec)
                                                .max(s.position_sec);
                                        } else if pct > 0 {
                                            s.buffered_sec = (s.position_sec
                                                + 18.0 * (pct as f64 / 100.0))
                                                .min(s.duration_sec);
                                        }
                                    }
                                }
                                (api.mini_unref)(q);
                            }
                        }
                    }
                    if is_eos && !ap.eos_reported && s.duration_sec > 5.0 {
                        ap.eos_reported = true;
                        s.eos = true;
                        ctx.request_repaint();
                    }
                    if ap.last_frame_id == 0 && !ap.timed_out && ap.opened_at.elapsed().as_secs() >= 15 {
                        ap.timed_out = true;
                        s.is_loading = false;
                        s.error = Some(
                            "Поток не ответил за 15с. Попробуйте другую озвучку или серию."
                                .to_string(),
                        );
                        ctx.request_repaint();
                    }
                }
            }
        } else {
            thread::sleep(Duration::from_millis(16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_bgm_dsp_identity_and_isolation() {
        // Default 1.0/1.0 is exact stereo identity with flat EQ
        let ((a, b), gain, eq) = compute_voice_bgm_dsp(1.0, 1.0);
        assert!((a - 1.0).abs() < 1e-6);
        assert!(b.abs() < 1e-6);
        assert!((gain - 1.0).abs() < 1e-6);
        assert!(eq.iter().all(|g| g.abs() < 1e-6));

        // Voice-only extracts center mono and boosts speech bands
        let ((a_v, b_v), g_v, eq_v) = compute_voice_bgm_dsp(1.0, 0.0);
        assert!((a_v - 0.5).abs() < 1e-6);
        assert!((b_v - 0.5).abs() < 1e-6);
        assert!((g_v - 1.0).abs() < 1e-6);
        assert!(eq_v[5] > 0.0 && eq_v[0] < 0.0);

        // BGM-only extracts stereo side and carves vocal presence band
        let ((a_m, b_m), g_m, eq_m) = compute_voice_bgm_dsp(0.0, 1.0);
        assert!((a_m - 0.5).abs() < 1e-6);
        assert!((b_m + 0.5).abs() < 1e-6);
        assert!((g_m - 1.0).abs() < 1e-6);
        assert!(eq_m[5] < 0.0 && eq_m[1] > 0.0);

        // High boost keeps matrix strictly inside [-1.0, 1.0] and pushes excess to makeup gain
        let ((a_hi, b_hi), g_hi, eq_max) = compute_voice_bgm_dsp(2.0, 1.0);
        assert!((-1.0..=1.0).contains(&a_hi) && (-1.0..=1.0).contains(&b_hi));
        assert!((g_hi - 1.5).abs() < 1e-6);
        assert!((a_hi * g_hi - 1.5).abs() < 1e-6);
        let ((a_lo, b_lo), g_lo, eq_min) = compute_voice_bgm_dsp(0.0, 2.0);
        assert!((-1.0..=1.0).contains(&a_lo) && (-1.0..=1.0).contains(&b_lo));
        assert!((g_lo - 1.0).abs() < 1e-6);
        assert!(eq_max.iter().chain(eq_min.iter()).all(|&g| (-24.0..=12.0).contains(&g)));
    }
}
