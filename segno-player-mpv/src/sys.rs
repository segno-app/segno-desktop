//! The part of libmpv's C interface that is used here (client.h and stream_cb.h).

use std::ffi::{c_char, c_double, c_int, c_void};

pub type Handle = *mut c_void;

pub const FORMAT_DOUBLE: c_int = 5;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_INT64: c_int = 4;

pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_START_FILE: c_int = 6;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_PLAYBACK_RESTART: c_int = 21;

pub const END_EOF: c_int = 0;
pub const END_ERROR: c_int = 4;

pub const ERROR_OPTION_NOT_FOUND: c_int = -5;
pub const ERROR_LOADING_FAILED: c_int = -13;
pub const ERROR_AO_INIT_FAILED: c_int = -14;
pub const ERROR_GENERIC: c_int = -20;

#[repr(C)]
pub struct Event {
    pub id: c_int,
    pub error: c_int,
    pub userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct StartFile {
    pub entry: i64,
}

#[repr(C)]
pub struct EndFile {
    pub reason: c_int,
    pub error: c_int,
    pub entry: i64,
    pub insert_id: i64,
    pub insert_entries: c_int,
}

#[repr(C)]
pub struct StreamInfo {
    pub cookie: *mut c_void,
    pub read: Option<extern "C" fn(*mut c_void, *mut c_char, u64) -> i64>,
    pub seek: Option<extern "C" fn(*mut c_void, i64) -> i64>,
    pub size: Option<extern "C" fn(*mut c_void) -> i64>,
    pub close: Option<extern "C" fn(*mut c_void)>,
    pub cancel: Option<extern "C" fn(*mut c_void)>,
}

pub type OpenStream = extern "C" fn(*mut c_void, *mut c_char, *mut StreamInfo) -> c_int;

#[cfg_attr(windows, link(name = "libmpv-2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "mpv"))]
unsafe extern "C" {
    pub fn mpv_create() -> Handle;
    pub fn mpv_initialize(mpv: Handle) -> c_int;
    pub fn mpv_terminate_destroy(mpv: Handle);
    pub fn mpv_set_option_string(mpv: Handle, name: *const c_char, value: *const c_char) -> c_int;
    pub fn mpv_get_property(mpv: Handle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    pub fn mpv_free(data: *mut c_void);
    pub fn mpv_command(mpv: Handle, arguments: *const *const c_char) -> c_int;
    pub fn mpv_wait_event(mpv: Handle, timeout: c_double) -> *mut Event;
    pub fn mpv_wakeup(mpv: Handle);
    pub fn mpv_stream_cb_add_ro(
        mpv: Handle,
        protocol: *const c_char,
        userdata: *mut c_void,
        open: OpenStream,
    ) -> c_int;
}
