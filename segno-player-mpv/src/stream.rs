//! libmpv reads songs through these callbacks, so it needs no address, token or certificate.
#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_int, c_void},
    ptr, slice,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use segno_client::player::{Media, StartId, Stream};

use crate::sys;

pub const PROTOCOL: &CStr = c"segno";

/// The songs libmpv may open now, by the start id in their address.
#[derive(Default)]
pub struct Songs(Mutex<HashMap<StartId, Song>>);

struct Song {
    media: Arc<dyn Media>,
    broken: Arc<AtomicBool>,
}

impl Songs {
    pub fn add(&self, start: StartId, media: Arc<dyn Media>) {
        self.lock().insert(start, Song { media, broken: Arc::default() });
    }

    pub fn keep(&self, wanted: impl Fn(StartId) -> bool) {
        self.lock().retain(|start, _| wanted(*start));
    }

    /// Whether its stream ended with an error. libmpv takes such an end for the end of the song.
    pub fn is_broken(&self, start: StartId) -> bool {
        self.lock().get(&start).is_some_and(|song| song.broken.load(Ordering::SeqCst))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<StartId, Song>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn address(start: StartId) -> String {
    format!("{}://{}", PROTOCOL.to_string_lossy(), start.0)
}

struct Cookie {
    stream: Box<dyn Stream>,
    broken: Arc<AtomicBool>,
    cancel: Arc<dyn Fn() + Send + Sync>,
}

/// `songs` is the pointer to `Songs` given to `mpv_stream_cb_add_ro`.
pub extern "C" fn open(songs: *mut c_void, address: *mut c_char, info: *mut sys::StreamInfo) -> c_int {
    // SAFETY: `Songs` lives until libmpv is destroyed; libmpv gives a valid text and a valid place for the answer.
    let (songs, address) = unsafe { (&*songs.cast::<Songs>(), CStr::from_ptr(address)) };
    let start = address.to_str().ok().and_then(|address| address.rsplit('/').next()?.parse().ok());
    let song = start.and_then(|start| {
        let mut songs = songs.lock();
        let song = songs.get_mut(&StartId(start))?;
        // libmpv opens a song again when reading it ahead failed. Only the last stream counts.
        song.broken = Arc::default();
        Some((song.media.clone(), song.broken.clone()))
    });
    let Some((media, broken)) = song else { return sys::ERROR_LOADING_FAILED };
    let stream = media.open();
    let cancel = stream.canceller();
    let cookie = Box::into_raw(Box::new(Cookie { stream, broken, cancel }));
    // SAFETY: see above. `close` takes the cookie back.
    unsafe {
        ptr::write(
            info,
            sys::StreamInfo {
                cookie: cookie.cast(),
                read: Some(read),
                seek: Some(seek),
                size: Some(size),
                close: Some(close),
                cancel: Some(cancel_read),
            },
        );
    }
    0
}

// SAFETY of the functions below: libmpv calls `read`, `seek`, `size` and `close` one at a time with the cookie from
// `open`, and nothing after `close`. Only `cancel_read` may run beside them. It touches a field of its own.

extern "C" fn read(cookie: *mut c_void, buffer: *mut c_char, bytes: u64) -> i64 {
    if buffer.is_null() {
        return -1;
    }
    let cookie = cookie.cast::<Cookie>();
    let (stream, broken) = unsafe { (&mut (*cookie).stream, &(*cookie).broken) };
    let bytes = usize::try_from(bytes).unwrap_or(usize::MAX).min(isize::MAX as usize);
    let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast::<u8>(), bytes) };
    match stream.read(buffer) {
        Ok(read) => {
            // After a seek past the break it reads again. An end says nothing, for it may be only looked for.
            if read > 0 {
                broken.store(false, Ordering::SeqCst);
            }
            i64::try_from(read).unwrap_or(-1)
        }
        Err(_) => {
            broken.store(true, Ordering::SeqCst);
            -1
        }
    }
}

extern "C" fn seek(cookie: *mut c_void, to: i64) -> i64 {
    let stream = unsafe { &mut (*cookie.cast::<Cookie>()).stream };
    match u64::try_from(to).map(|place| stream.seek(place)) {
        Ok(Ok(())) => to,
        _ => i64::from(sys::ERROR_GENERIC),
    }
}

extern "C" fn size(cookie: *mut c_void) -> i64 {
    let stream = unsafe { &mut (*cookie.cast::<Cookie>()).stream };
    stream.size().and_then(|size| i64::try_from(size).ok()).unwrap_or(sys::ERROR_GENERIC.into())
}

extern "C" fn close(cookie: *mut c_void) {
    drop(unsafe { Box::from_raw(cookie.cast::<Cookie>()) });
}

extern "C" fn cancel_read(cookie: *mut c_void) {
    let cancel = unsafe { &(*cookie.cast::<Cookie>()).cancel };
    cancel();
}
