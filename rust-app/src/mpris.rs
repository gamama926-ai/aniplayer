use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_uint, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tokio::sync::mpsc;

const DBUS_BUS_SESSION: c_int = 0;
const DBUS_REQUEST_NAME_FLAG_REPLACE_EXISTING: c_uint = 2;

const DBUS_TYPE_BOOLEAN: c_int = b'b' as c_int;
const DBUS_TYPE_INT64: c_int = b'x' as c_int;
const DBUS_TYPE_DOUBLE: c_int = b'd' as c_int;
const DBUS_TYPE_STRING: c_int = b's' as c_int;
const DBUS_TYPE_OBJECT_PATH: c_int = b'o' as c_int;
const DBUS_TYPE_ARRAY: c_int = b'a' as c_int;
const DBUS_TYPE_VARIANT: c_int = b'v' as c_int;
const DBUS_TYPE_DICT_ENTRY: c_int = b'e' as c_int;

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const BUS_NAME: &str = "org.mpris.MediaPlayer2.aniplayer";
const IFACE_ROOT: &str = "org.mpris.MediaPlayer2";
const IFACE_PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const IFACE_PROPS: &str = "org.freedesktop.DBus.Properties";
const IFACE_INTROSPECT: &str = "org.freedesktop.DBus.Introspectable";

const INTROSPECT_XML: &str = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
  <interface name="org.freedesktop.DBus.Introspectable">
    <method name="Introspect"><arg name="xml_data" type="s" direction="out"/></method>
  </interface>
  <interface name="org.freedesktop.DBus.Properties">
    <method name="Get">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="property_name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="GetAll">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="properties" type="a{sv}" direction="out"/>
    </method>
    <method name="Set">
      <arg name="interface_name" type="s" direction="in"/>
      <arg name="property_name" type="s" direction="in"/>
      <arg name="value" type="v" direction="in"/>
    </method>
    <signal name="PropertiesChanged">
      <arg name="interface_name" type="s"/>
      <arg name="changed_properties" type="a{sv}"/>
      <arg name="invalidated_properties" type="as"/>
    </signal>
  </interface>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg name="Offset" type="x" direction="in"/></method>
    <method name="SetPosition">
      <arg name="TrackId" type="o" direction="in"/>
      <arg name="Position" type="x" direction="in"/>
    </method>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="Rate" type="d" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>"#;

#[repr(C, align(8))]
struct RawDBusError([u8; 64]);

impl RawDBusError {
    fn new() -> Self {
        Self([0u8; 64])
    }
}

#[repr(C, align(8))]
struct RawDBusIter([u8; 160]);

impl RawDBusIter {
    fn new() -> Self {
        Self([0u8; 160])
    }
}

type FnErrorInit = unsafe extern "C" fn(*mut RawDBusError);
type FnErrorIsSet = unsafe extern "C" fn(*const RawDBusError) -> c_int;
type FnErrorFree = unsafe extern "C" fn(*mut RawDBusError);
type FnBusGet = unsafe extern "C" fn(c_int, *mut RawDBusError) -> *mut c_void;
type FnBusRequestName =
    unsafe extern "C" fn(*mut c_void, *const c_char, c_uint, *mut RawDBusError) -> c_int;
type FnConnReadWrite = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnConnPopMessage = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnConnSend = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_uint) -> c_int;
type FnConnFlush = unsafe extern "C" fn(*mut c_void);
type FnMsgGetInterface = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type FnMsgGetMember = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type FnMsgGetPath = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type FnMsgNewReturn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnMsgNewSignal =
    unsafe extern "C" fn(*const c_char, *const c_char, *const c_char) -> *mut c_void;
type FnMsgUnref = unsafe extern "C" fn(*mut c_void);
type FnIterInit = unsafe extern "C" fn(*mut c_void, *mut RawDBusIter) -> c_int;
type FnIterInitAppend = unsafe extern "C" fn(*mut c_void, *mut RawDBusIter);
type FnIterGetArgType = unsafe extern "C" fn(*mut RawDBusIter) -> c_int;
type FnIterGetBasic = unsafe extern "C" fn(*mut RawDBusIter, *mut c_void);
type FnIterNext = unsafe extern "C" fn(*mut RawDBusIter) -> c_int;
type FnIterRecurse = unsafe extern "C" fn(*mut RawDBusIter, *mut RawDBusIter);
type FnIterOpenContainer =
    unsafe extern "C" fn(*mut RawDBusIter, c_int, *const c_char, *mut RawDBusIter) -> c_int;
type FnIterCloseContainer = unsafe extern "C" fn(*mut RawDBusIter, *mut RawDBusIter) -> c_int;
type FnIterAppendBasic =
    unsafe extern "C" fn(*mut RawDBusIter, c_int, *const c_void) -> c_int;

struct DBusApi {
    _lib: Library,
    error_init: FnErrorInit,
    error_is_set: FnErrorIsSet,
    error_free: FnErrorFree,
    bus_get: FnBusGet,
    bus_request_name: FnBusRequestName,
    conn_read_write: FnConnReadWrite,
    conn_pop_message: FnConnPopMessage,
    conn_send: FnConnSend,
    conn_flush: FnConnFlush,
    msg_get_interface: FnMsgGetInterface,
    msg_get_member: FnMsgGetMember,
    msg_get_path: FnMsgGetPath,
    msg_new_return: FnMsgNewReturn,
    msg_new_signal: FnMsgNewSignal,
    msg_unref: FnMsgUnref,
    iter_init: FnIterInit,
    iter_init_append: FnIterInitAppend,
    iter_get_arg_type: FnIterGetArgType,
    iter_get_basic: FnIterGetBasic,
    iter_next: FnIterNext,
    iter_recurse: FnIterRecurse,
    iter_open_container: FnIterOpenContainer,
    iter_close_container: FnIterCloseContainer,
    iter_append_basic: FnIterAppendBasic,
}

unsafe impl Send for DBusApi {}

impl DBusApi {
    fn load() -> Result<Self, String> {
        unsafe {
            let lib = Library::new("/usr/lib64/libdbus-1.so.3")
                .or_else(|_| Library::new("libdbus-1.so.3"))
                .map_err(|e| format!("libdbus-1 load failed: {e}"))?;
            macro_rules! sym {
                ($name:literal, $ty:ty) => {
                    *lib.get::<$ty>(concat!($name, "\0").as_bytes())
                        .map_err(|e| format!("missing {}: {e}", $name))?
                };
            }
            Ok(Self {
                error_init: sym!("dbus_error_init", FnErrorInit),
                error_is_set: sym!("dbus_error_is_set", FnErrorIsSet),
                error_free: sym!("dbus_error_free", FnErrorFree),
                bus_get: sym!("dbus_bus_get", FnBusGet),
                bus_request_name: sym!("dbus_bus_request_name", FnBusRequestName),
                conn_read_write: sym!("dbus_connection_read_write", FnConnReadWrite),
                conn_pop_message: sym!("dbus_connection_pop_message", FnConnPopMessage),
                conn_send: sym!("dbus_connection_send", FnConnSend),
                conn_flush: sym!("dbus_connection_flush", FnConnFlush),
                msg_get_interface: sym!("dbus_message_get_interface", FnMsgGetInterface),
                msg_get_member: sym!("dbus_message_get_member", FnMsgGetMember),
                msg_get_path: sym!("dbus_message_get_path", FnMsgGetPath),
                msg_new_return: sym!("dbus_message_new_method_return", FnMsgNewReturn),
                msg_new_signal: sym!("dbus_message_new_signal", FnMsgNewSignal),
                msg_unref: sym!("dbus_message_unref", FnMsgUnref),
                iter_init: sym!("dbus_message_iter_init", FnIterInit),
                iter_init_append: sym!("dbus_message_iter_init_append", FnIterInitAppend),
                iter_get_arg_type: sym!("dbus_message_iter_get_arg_type", FnIterGetArgType),
                iter_get_basic: sym!("dbus_message_iter_get_basic", FnIterGetBasic),
                iter_next: sym!("dbus_message_iter_next", FnIterNext),
                iter_recurse: sym!("dbus_message_iter_recurse", FnIterRecurse),
                iter_open_container: sym!("dbus_message_iter_open_container", FnIterOpenContainer),
                iter_close_container: sym!("dbus_message_iter_close_container", FnIterCloseContainer),
                iter_append_basic: sym!("dbus_message_iter_append_basic", FnIterAppendBasic),
                _lib: lib,
            })
        }
    }
}

#[derive(Debug, Clone)]
pub enum MprisCmd {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekOffsetUs(i64),
    SetPositionUs(i64),
    SetVolume(f64),
    SetRate(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MprisState {
    pub playback_status: String,
    pub title: String,
    pub album: String,
    pub art_url: String,
    pub length_us: i64,
    pub position_us: i64,
    pub volume: f64,
    pub rate: f64,
    pub can_next: bool,
    pub can_prev: bool,
}

impl Default for MprisState {
    fn default() -> Self {
        Self {
            playback_status: "Stopped".to_string(),
            title: String::new(),
            album: "AniPlayer".to_string(),
            art_url: String::new(),
            length_us: 0,
            position_us: 0,
            volume: 1.0,
            rate: 1.0,
            can_next: false,
            can_prev: false,
        }
    }
}

pub struct MprisServer {
    state: Arc<Mutex<MprisState>>,
    stop: Arc<AtomicBool>,
}

impl MprisServer {
    pub fn start(cmd_tx: mpsc::UnboundedSender<MprisCmd>, ctx: egui::Context) -> Option<Self> {
        let api = DBusApi::load().ok()?;
        let state = Arc::new(Mutex::new(MprisState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let st_c = Arc::clone(&state);
        let stop_c = Arc::clone(&stop);

        thread::spawn(move || run_mpris_loop(api, st_c, stop_c, cmd_tx, ctx));
        Some(Self { state, stop })
    }

    pub fn update(&self, new_state: MprisState) {
        if let Ok(mut s) = self.state.lock() {
            *s = new_state;
        }
    }
}

impl Drop for MprisServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

unsafe fn cstr_opt(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

unsafe fn append_string(api: &DBusApi, iter: *mut RawDBusIter, val: &str) {
    let c = CString::new(val).unwrap_or_else(|_| CString::new("").unwrap());
    let p = c.as_ptr();
    (api.iter_append_basic)(iter, DBUS_TYPE_STRING, &p as *const *const c_char as *const c_void);
}

unsafe fn append_obj_path(api: &DBusApi, iter: *mut RawDBusIter, val: &str) {
    let c = CString::new(val).unwrap_or_else(|_| CString::new("/").unwrap());
    let p = c.as_ptr();
    (api.iter_append_basic)(
        iter,
        DBUS_TYPE_OBJECT_PATH,
        &p as *const *const c_char as *const c_void,
    );
}

unsafe fn append_bool(api: &DBusApi, iter: *mut RawDBusIter, val: bool) {
    let b: u32 = if val { 1 } else { 0 };
    (api.iter_append_basic)(iter, DBUS_TYPE_BOOLEAN, &b as *const u32 as *const c_void);
}

unsafe fn append_i64(api: &DBusApi, iter: *mut RawDBusIter, val: i64) {
    (api.iter_append_basic)(iter, DBUS_TYPE_INT64, &val as *const i64 as *const c_void);
}

unsafe fn append_f64(api: &DBusApi, iter: *mut RawDBusIter, val: f64) {
    (api.iter_append_basic)(iter, DBUS_TYPE_DOUBLE, &val as *const f64 as *const c_void);
}

unsafe fn append_variant_string(api: &DBusApi, iter: *mut RawDBusIter, val: &str) {
    let sig = CString::new("s").unwrap();
    let mut sub = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, sig.as_ptr(), &mut sub);
    append_string(api, &mut sub, val);
    (api.iter_close_container)(iter, &mut sub);
}

unsafe fn append_variant_bool(api: &DBusApi, iter: *mut RawDBusIter, val: bool) {
    let sig = CString::new("b").unwrap();
    let mut sub = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, sig.as_ptr(), &mut sub);
    append_bool(api, &mut sub, val);
    (api.iter_close_container)(iter, &mut sub);
}

unsafe fn append_variant_i64(api: &DBusApi, iter: *mut RawDBusIter, val: i64) {
    let sig = CString::new("x").unwrap();
    let mut sub = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, sig.as_ptr(), &mut sub);
    append_i64(api, &mut sub, val);
    (api.iter_close_container)(iter, &mut sub);
}

unsafe fn append_variant_f64(api: &DBusApi, iter: *mut RawDBusIter, val: f64) {
    let sig = CString::new("d").unwrap();
    let mut sub = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, sig.as_ptr(), &mut sub);
    append_f64(api, &mut sub, val);
    (api.iter_close_container)(iter, &mut sub);
}

unsafe fn append_variant_empty_str_array(api: &DBusApi, iter: *mut RawDBusIter) {
    let vsig = CString::new("as").unwrap();
    let asig = CString::new("s").unwrap();
    let mut vsub = RawDBusIter::new();
    let mut asub = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, vsig.as_ptr(), &mut vsub);
    (api.iter_open_container)(&mut vsub, DBUS_TYPE_ARRAY, asig.as_ptr(), &mut asub);
    (api.iter_close_container)(&mut vsub, &mut asub);
    (api.iter_close_container)(iter, &mut vsub);
}

unsafe fn append_dict_entry_start(
    api: &DBusApi,
    dict: *mut RawDBusIter,
    key: &str,
) -> RawDBusIter {
    let mut entry = RawDBusIter::new();
    (api.iter_open_container)(dict, DBUS_TYPE_DICT_ENTRY, ptr::null(), &mut entry);
    append_string(api, &mut entry, key);
    entry
}

unsafe fn append_metadata_dict(api: &DBusApi, parent: *mut RawDBusIter, st: &MprisState) {
    let dsig = CString::new("{sv}").unwrap();
    let mut dict = RawDBusIter::new();
    (api.iter_open_container)(parent, DBUS_TYPE_ARRAY, dsig.as_ptr(), &mut dict);

    let mut e = append_dict_entry_start(api, &mut dict, "mpris:trackid");
    let vsig = CString::new("o").unwrap();
    let mut v = RawDBusIter::new();
    (api.iter_open_container)(&mut e, DBUS_TYPE_VARIANT, vsig.as_ptr(), &mut v);
    append_obj_path(api, &mut v, "/org/mpris/MediaPlayer2/Track/1");
    (api.iter_close_container)(&mut e, &mut v);
    (api.iter_close_container)(&mut dict, &mut e);

    if st.length_us > 0 {
        let mut e = append_dict_entry_start(api, &mut dict, "mpris:length");
        append_variant_i64(api, &mut e, st.length_us);
        (api.iter_close_container)(&mut dict, &mut e);
    }
    if !st.title.is_empty() {
        let mut e = append_dict_entry_start(api, &mut dict, "xesam:title");
        append_variant_string(api, &mut e, &st.title);
        (api.iter_close_container)(&mut dict, &mut e);
    }
    if !st.album.is_empty() {
        let mut e = append_dict_entry_start(api, &mut dict, "xesam:album");
        append_variant_string(api, &mut e, &st.album);
        (api.iter_close_container)(&mut dict, &mut e);
    }
    if !st.art_url.is_empty() {
        let mut e = append_dict_entry_start(api, &mut dict, "mpris:artUrl");
        append_variant_string(api, &mut e, &st.art_url);
        (api.iter_close_container)(&mut dict, &mut e);
    }

    (api.iter_close_container)(parent, &mut dict);
}

unsafe fn append_variant_metadata(api: &DBusApi, iter: *mut RawDBusIter, st: &MprisState) {
    let vsig = CString::new("a{sv}").unwrap();
    let mut v = RawDBusIter::new();
    (api.iter_open_container)(iter, DBUS_TYPE_VARIANT, vsig.as_ptr(), &mut v);
    append_metadata_dict(api, &mut v, st);
    (api.iter_close_container)(iter, &mut v);
}

unsafe fn append_property_value(
    api: &DBusApi,
    iter: *mut RawDBusIter,
    iface: &str,
    prop: &str,
    st: &MprisState,
) -> bool {
    if iface == IFACE_ROOT {
        match prop {
            "CanQuit" | "CanRaise" => append_variant_bool(api, iter, false),
            "HasTrackList" => append_variant_bool(api, iter, false),
            "Identity" => append_variant_string(api, iter, "AniPlayer"),
            "DesktopEntry" => append_variant_string(api, iter, "aniplayer"),
            "SupportedUriSchemes" | "SupportedMimeTypes" => {
                append_variant_empty_str_array(api, iter)
            }
            _ => return false,
        }
        return true;
    }
    if iface == IFACE_PLAYER {
        match prop {
            "PlaybackStatus" => append_variant_string(api, iter, &st.playback_status),
            "Rate" => append_variant_f64(api, iter, st.rate),
            "MinimumRate" => append_variant_f64(api, iter, 0.25),
            "MaximumRate" => append_variant_f64(api, iter, 4.0),
            "Volume" => append_variant_f64(api, iter, st.volume.clamp(0.0, 2.0)),
            "Position" => append_variant_i64(api, iter, st.position_us.max(0)),
            "Metadata" => append_variant_metadata(api, iter, st),
            "CanGoNext" => append_variant_bool(api, iter, st.can_next),
            "CanGoPrevious" => append_variant_bool(api, iter, st.can_prev),
            "CanPlay" | "CanPause" | "CanSeek" | "CanControl" => {
                append_variant_bool(api, iter, true)
            }
            _ => return false,
        }
        return true;
    }
    false
}

unsafe fn emit_properties_changed(api: &DBusApi, conn: *mut c_void, st: &MprisState) {
    let path = CString::new(MPRIS_PATH).unwrap();
    let iface = CString::new(IFACE_PROPS).unwrap();
    let member = CString::new("PropertiesChanged").unwrap();
    let sig = (api.msg_new_signal)(path.as_ptr(), iface.as_ptr(), member.as_ptr());
    if sig.is_null() {
        return;
    }
    let mut iter = RawDBusIter::new();
    (api.iter_init_append)(sig, &mut iter);
    append_string(api, &mut iter, IFACE_PLAYER);

    let dsig = CString::new("{sv}").unwrap();
    let mut dict = RawDBusIter::new();
    (api.iter_open_container)(&mut iter, DBUS_TYPE_ARRAY, dsig.as_ptr(), &mut dict);

    let mut e1 = append_dict_entry_start(api, &mut dict, "PlaybackStatus");
    append_variant_string(api, &mut e1, &st.playback_status);
    (api.iter_close_container)(&mut dict, &mut e1);

    let mut e2 = append_dict_entry_start(api, &mut dict, "Metadata");
    append_variant_metadata(api, &mut e2, st);
    (api.iter_close_container)(&mut dict, &mut e2);

    let mut e3 = append_dict_entry_start(api, &mut dict, "CanGoNext");
    append_variant_bool(api, &mut e3, st.can_next);
    (api.iter_close_container)(&mut dict, &mut e3);

    let mut e4 = append_dict_entry_start(api, &mut dict, "CanGoPrevious");
    append_variant_bool(api, &mut e4, st.can_prev);
    (api.iter_close_container)(&mut dict, &mut e4);

    (api.iter_close_container)(&mut iter, &mut dict);

    let asig = CString::new("s").unwrap();
    let mut inv = RawDBusIter::new();
    (api.iter_open_container)(&mut iter, DBUS_TYPE_ARRAY, asig.as_ptr(), &mut inv);
    (api.iter_close_container)(&mut iter, &mut inv);

    (api.conn_send)(conn, sig, ptr::null_mut());
    (api.conn_flush)(conn);
    (api.msg_unref)(sig);
}

fn run_mpris_loop(
    api: DBusApi,
    state: Arc<Mutex<MprisState>>,
    stop: Arc<AtomicBool>,
    cmd_tx: mpsc::UnboundedSender<MprisCmd>,
    ctx: egui::Context,
) {
    unsafe {
        let mut err = RawDBusError::new();
        (api.error_init)(&mut err);
        let conn = (api.bus_get)(DBUS_BUS_SESSION, &mut err);
        if conn.is_null() || (api.error_is_set)(&err) != 0 {
            (api.error_free)(&mut err);
            return;
        }
        let bname = CString::new(BUS_NAME).unwrap();
        let _ = (api.bus_request_name)(
            conn,
            bname.as_ptr(),
            DBUS_REQUEST_NAME_FLAG_REPLACE_EXISTING,
            &mut err,
        );
        if (api.error_is_set)(&err) != 0 {
            (api.error_free)(&mut err);
        }

        let mut last_status = String::new();
        let mut last_title = String::new();
        let mut last_can_next = false;
        let mut last_can_prev = false;

        while !stop.load(Ordering::Relaxed) {
            let cur = state.lock().map(|s| s.clone()).unwrap_or_default();
            if cur.playback_status != last_status
                || cur.title != last_title
                || cur.can_next != last_can_next
                || cur.can_prev != last_can_prev
            {
                last_status = cur.playback_status.clone();
                last_title = cur.title.clone();
                last_can_next = cur.can_next;
                last_can_prev = cur.can_prev;
                emit_properties_changed(&api, conn, &cur);
            }

            let _ = (api.conn_read_write)(conn, 100);
            loop {
                let msg = (api.conn_pop_message)(conn);
                if msg.is_null() {
                    break;
                }
                let path = cstr_opt((api.msg_get_path)(msg));
                let iface = cstr_opt((api.msg_get_interface)(msg));
                let member = cstr_opt((api.msg_get_member)(msg));

                if path == MPRIS_PATH {
                    let cur = state.lock().map(|s| s.clone()).unwrap_or_default();
                    let reply = (api.msg_new_return)(msg);
                    if !reply.is_null() {
                        let mut should_send_reply = false;
                        let mut out_iter = RawDBusIter::new();
                        (api.iter_init_append)(reply, &mut out_iter);

                        if iface == IFACE_INTROSPECT && member == "Introspect" {
                            append_string(&api, &mut out_iter, INTROSPECT_XML);
                            should_send_reply = true;
                        } else if iface == IFACE_PROPS && member == "Get" {
                            let mut in_iter = RawDBusIter::new();
                            if (api.iter_init)(msg, &mut in_iter) != 0
                                && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_STRING
                            {
                                let mut p_iface: *const c_char = ptr::null();
                                (api.iter_get_basic)(
                                    &mut in_iter,
                                    &mut p_iface as *mut *const c_char as *mut c_void,
                                );
                                let q_iface = cstr_opt(p_iface);
                                if (api.iter_next)(&mut in_iter) != 0
                                    && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_STRING
                                {
                                    let mut p_prop: *const c_char = ptr::null();
                                    (api.iter_get_basic)(
                                        &mut in_iter,
                                        &mut p_prop as *mut *const c_char as *mut c_void,
                                    );
                                    let q_prop = cstr_opt(p_prop);
                                    should_send_reply = append_property_value(
                                        &api,
                                        &mut out_iter,
                                        &q_iface,
                                        &q_prop,
                                        &cur,
                                    );
                                }
                            }
                        } else if iface == IFACE_PROPS && member == "GetAll" {
                            let mut in_iter = RawDBusIter::new();
                            let mut q_iface = String::new();
                            if (api.iter_init)(msg, &mut in_iter) != 0
                                && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_STRING
                            {
                                let mut p_iface: *const c_char = ptr::null();
                                (api.iter_get_basic)(
                                    &mut in_iter,
                                    &mut p_iface as *mut *const c_char as *mut c_void,
                                );
                                q_iface = cstr_opt(p_iface);
                            }
                            let dsig = CString::new("{sv}").unwrap();
                            let mut dict = RawDBusIter::new();
                            (api.iter_open_container)(
                                &mut out_iter,
                                DBUS_TYPE_ARRAY,
                                dsig.as_ptr(),
                                &mut dict,
                            );
                            let props: &[&str] = if q_iface == IFACE_ROOT {
                                &[
                                    "CanQuit",
                                    "CanRaise",
                                    "HasTrackList",
                                    "Identity",
                                    "DesktopEntry",
                                    "SupportedUriSchemes",
                                    "SupportedMimeTypes",
                                ]
                            } else if q_iface == IFACE_PLAYER {
                                &[
                                    "PlaybackStatus",
                                    "Rate",
                                    "MinimumRate",
                                    "MaximumRate",
                                    "Volume",
                                    "Position",
                                    "Metadata",
                                    "CanGoNext",
                                    "CanGoPrevious",
                                    "CanPlay",
                                    "CanPause",
                                    "CanSeek",
                                    "CanControl",
                                ]
                            } else {
                                &[]
                            };
                            for prop in props {
                                let mut e = append_dict_entry_start(&api, &mut dict, prop);
                                append_property_value(&api, &mut e, &q_iface, prop, &cur);
                                (api.iter_close_container)(&mut dict, &mut e);
                            }
                            (api.iter_close_container)(&mut out_iter, &mut dict);
                            should_send_reply = true;
                        } else if iface == IFACE_PROPS && member == "Set" {
                            let mut in_iter = RawDBusIter::new();
                            if (api.iter_init)(msg, &mut in_iter) != 0
                                && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_STRING
                            {
                                let _ = (api.iter_next)(&mut in_iter);
                                if (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_STRING {
                                    let mut p_prop: *const c_char = ptr::null();
                                    (api.iter_get_basic)(
                                        &mut in_iter,
                                        &mut p_prop as *mut *const c_char as *mut c_void,
                                    );
                                    let prop = cstr_opt(p_prop);
                                    if (api.iter_next)(&mut in_iter) != 0
                                        && (api.iter_get_arg_type)(&mut in_iter)
                                            == DBUS_TYPE_VARIANT
                                    {
                                        let mut v_iter = RawDBusIter::new();
                                        (api.iter_recurse)(&mut in_iter, &mut v_iter);
                                        if (api.iter_get_arg_type)(&mut v_iter) == DBUS_TYPE_DOUBLE
                                        {
                                            let mut val: c_double = 0.0;
                                            (api.iter_get_basic)(
                                                &mut v_iter,
                                                &mut val as *mut c_double as *mut c_void,
                                            );
                                            if prop == "Volume" {
                                                let _ = cmd_tx.send(MprisCmd::SetVolume(val));
                                                ctx.request_repaint();
                                            } else if prop == "Rate" {
                                                let _ = cmd_tx.send(MprisCmd::SetRate(val));
                                                ctx.request_repaint();
                                            }
                                        }
                                    }
                                }
                            }
                            should_send_reply = true;
                        } else if iface == IFACE_PLAYER {
                            let maybe_cmd = match member.as_str() {
                                "Play" => Some(MprisCmd::Play),
                                "Pause" => Some(MprisCmd::Pause),
                                "PlayPause" => Some(MprisCmd::PlayPause),
                                "Stop" => Some(MprisCmd::Stop),
                                "Next" => Some(MprisCmd::Next),
                                "Previous" => Some(MprisCmd::Previous),
                                "Seek" => {
                                    let mut in_iter = RawDBusIter::new();
                                    if (api.iter_init)(msg, &mut in_iter) != 0
                                        && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_INT64
                                    {
                                        let mut off: i64 = 0;
                                        (api.iter_get_basic)(
                                            &mut in_iter,
                                            &mut off as *mut i64 as *mut c_void,
                                        );
                                        Some(MprisCmd::SeekOffsetUs(off))
                                    } else {
                                        None
                                    }
                                }
                                "SetPosition" => {
                                    let mut in_iter = RawDBusIter::new();
                                    if (api.iter_init)(msg, &mut in_iter) != 0
                                        && (api.iter_next)(&mut in_iter) != 0
                                        && (api.iter_get_arg_type)(&mut in_iter) == DBUS_TYPE_INT64
                                    {
                                        let mut pos: i64 = 0;
                                        (api.iter_get_basic)(
                                            &mut in_iter,
                                            &mut pos as *mut i64 as *mut c_void,
                                        );
                                        Some(MprisCmd::SetPositionUs(pos))
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            };
                            if let Some(cmd) = maybe_cmd {
                                let _ = cmd_tx.send(cmd);
                                ctx.request_repaint();
                            }
                            should_send_reply = true;
                        } else if iface == IFACE_ROOT {
                            should_send_reply = true;
                        }

                        if should_send_reply {
                            (api.conn_send)(conn, reply, ptr::null_mut());
                            (api.conn_flush)(conn);
                        }
                        (api.msg_unref)(reply);
                    }
                }
                (api.msg_unref)(msg);
            }
        }
    }
}
