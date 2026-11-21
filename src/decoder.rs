#![allow(unexpected_cfgs, non_snake_case, dead_code)]
//! Decoder video native (NDK AMediaExtractor + AMediaCodec), tanpa JNI.
//!
//! Satu thread engine memegang beberapa decoder (satu per clip yang aktif). Thread UI hanya
//! meminta "clip X di waktu t" dan mengambil frame RGBA terbaru yang waktunya <= t.
//! Frame didecode berurutan (bukan satu-satu seperti MediaMetadataRetriever), jadi mulus.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// FFI: libmediandk di Android, stub di platform lain (supaya bisa diuji di desktop)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct AMediaExtractor {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AMediaCodec {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AMediaFormat {
    _p: [u8; 0],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct BufInfo {
    pub offset: i32,
    pub size: i32,
    pub presentation_time_us: i64,
    pub flags: u32,
}

#[cfg(any(target_os = "android", cf_ndk))]
mod ffi {
    use super::*;
    #[cfg_attr(target_os = "android", link(name = "mediandk"))]
    extern "C" {
        pub fn AMediaExtractor_new() -> *mut AMediaExtractor;
        pub fn AMediaExtractor_delete(e: *mut AMediaExtractor) -> i32;
        pub fn AMediaExtractor_setDataSourceFd(e: *mut AMediaExtractor, fd: c_int, offset: i64, length: i64) -> i32;
        pub fn AMediaExtractor_getTrackCount(e: *mut AMediaExtractor) -> usize;
        pub fn AMediaExtractor_getTrackFormat(e: *mut AMediaExtractor, idx: usize) -> *mut AMediaFormat;
        pub fn AMediaExtractor_selectTrack(e: *mut AMediaExtractor, idx: usize) -> i32;
        pub fn AMediaExtractor_seekTo(e: *mut AMediaExtractor, pos_us: i64, mode: c_int) -> i32;
        pub fn AMediaExtractor_readSampleData(e: *mut AMediaExtractor, buf: *mut u8, cap: usize) -> isize;
        pub fn AMediaExtractor_getSampleTime(e: *mut AMediaExtractor) -> i64;
        pub fn AMediaExtractor_advance(e: *mut AMediaExtractor) -> bool;

        pub fn AMediaFormat_delete(f: *mut AMediaFormat) -> i32;
        pub fn AMediaFormat_getInt32(f: *mut AMediaFormat, name: *const c_char, out: *mut i32) -> bool;
        pub fn AMediaFormat_getInt64(f: *mut AMediaFormat, name: *const c_char, out: *mut i64) -> bool;
        pub fn AMediaFormat_getString(f: *mut AMediaFormat, name: *const c_char, out: *mut *const c_char) -> bool;
        pub fn AMediaFormat_setInt32(f: *mut AMediaFormat, name: *const c_char, value: i32);

        pub fn AMediaCodec_createDecoderByType(mime: *const c_char) -> *mut AMediaCodec;
        pub fn AMediaCodec_configure(
            c: *mut AMediaCodec,
            fmt: *const AMediaFormat,
            surface: *mut c_void,
            crypto: *mut c_void,
            flags: u32,
        ) -> i32;
        pub fn AMediaCodec_start(c: *mut AMediaCodec) -> i32;
        pub fn AMediaCodec_stop(c: *mut AMediaCodec) -> i32;
        pub fn AMediaCodec_flush(c: *mut AMediaCodec) -> i32;
        pub fn AMediaCodec_delete(c: *mut AMediaCodec) -> i32;
        pub fn AMediaCodec_dequeueInputBuffer(c: *mut AMediaCodec, timeout_us: i64) -> isize;
        pub fn AMediaCodec_getInputBuffer(c: *mut AMediaCodec, idx: usize, out_size: *mut usize) -> *mut u8;
        pub fn AMediaCodec_queueInputBuffer(
            c: *mut AMediaCodec,
            idx: usize,
            offset: isize,
            size: usize,
            time: u64,
            flags: u32,
        ) -> i32;
        pub fn AMediaCodec_dequeueOutputBuffer(c: *mut AMediaCodec, info: *mut BufInfo, timeout_us: i64) -> isize;
        pub fn AMediaCodec_getOutputBuffer(c: *mut AMediaCodec, idx: usize, out_size: *mut usize) -> *mut u8;
        pub fn AMediaCodec_getOutputFormat(c: *mut AMediaCodec) -> *mut AMediaFormat;
        pub fn AMediaCodec_releaseOutputBuffer(c: *mut AMediaCodec, idx: usize, render: bool) -> i32;
    }
}

#[cfg(not(any(target_os = "android", cf_ndk)))]
mod ffi {
    //! Stub desktop: semua gagal. Hanya agar crate tetap ter-link dan konversi piksel bisa diuji.
    use super::*;
    use std::ptr::null_mut;
    pub unsafe fn AMediaExtractor_new() -> *mut AMediaExtractor { null_mut() }
    pub unsafe fn AMediaExtractor_delete(_: *mut AMediaExtractor) -> i32 { -1 }
    pub unsafe fn AMediaExtractor_setDataSourceFd(_: *mut AMediaExtractor, _: c_int, _: i64, _: i64) -> i32 { -1 }
    pub unsafe fn AMediaExtractor_getTrackCount(_: *mut AMediaExtractor) -> usize { 0 }
    pub unsafe fn AMediaExtractor_getTrackFormat(_: *mut AMediaExtractor, _: usize) -> *mut AMediaFormat { null_mut() }
    pub unsafe fn AMediaExtractor_selectTrack(_: *mut AMediaExtractor, _: usize) -> i32 { -1 }
    pub unsafe fn AMediaExtractor_seekTo(_: *mut AMediaExtractor, _: i64, _: c_int) -> i32 { -1 }
    pub unsafe fn AMediaExtractor_readSampleData(_: *mut AMediaExtractor, _: *mut u8, _: usize) -> isize { -1 }
    pub unsafe fn AMediaExtractor_getSampleTime(_: *mut AMediaExtractor) -> i64 { -1 }
    pub unsafe fn AMediaExtractor_advance(_: *mut AMediaExtractor) -> bool { false }
    pub unsafe fn AMediaFormat_delete(_: *mut AMediaFormat) -> i32 { -1 }
    pub unsafe fn AMediaFormat_getInt32(_: *mut AMediaFormat, _: *const c_char, _: *mut i32) -> bool { false }
    pub unsafe fn AMediaFormat_getInt64(_: *mut AMediaFormat, _: *const c_char, _: *mut i64) -> bool { false }
    pub unsafe fn AMediaFormat_getString(_: *mut AMediaFormat, _: *const c_char, _: *mut *const c_char) -> bool { false }
    pub unsafe fn AMediaFormat_setInt32(_: *mut AMediaFormat, _: *const c_char, _: i32) {}
    pub unsafe fn AMediaCodec_createDecoderByType(_: *const c_char) -> *mut AMediaCodec { null_mut() }
    pub unsafe fn AMediaCodec_configure(_: *mut AMediaCodec, _: *const AMediaFormat, _: *mut c_void, _: *mut c_void, _: u32) -> i32 { -1 }
    pub unsafe fn AMediaCodec_start(_: *mut AMediaCodec) -> i32 { -1 }
    pub unsafe fn AMediaCodec_stop(_: *mut AMediaCodec) -> i32 { -1 }
    pub unsafe fn AMediaCodec_flush(_: *mut AMediaCodec) -> i32 { -1 }
    pub unsafe fn AMediaCodec_delete(_: *mut AMediaCodec) -> i32 { -1 }
    pub unsafe fn AMediaCodec_dequeueInputBuffer(_: *mut AMediaCodec, _: i64) -> isize { -1 }
    pub unsafe fn AMediaCodec_getInputBuffer(_: *mut AMediaCodec, _: usize, _: *mut usize) -> *mut u8 { null_mut() }
    pub unsafe fn AMediaCodec_queueInputBuffer(_: *mut AMediaCodec, _: usize, _: isize, _: usize, _: u64, _: u32) -> i32 { -1 }
    pub unsafe fn AMediaCodec_dequeueOutputBuffer(_: *mut AMediaCodec, _: *mut BufInfo, _: i64) -> isize { -1 }
    pub unsafe fn AMediaCodec_getOutputBuffer(_: *mut AMediaCodec, _: usize, _: *mut usize) -> *mut u8 { null_mut() }
    pub unsafe fn AMediaCodec_getOutputFormat(_: *mut AMediaCodec) -> *mut AMediaFormat { null_mut() }
    pub unsafe fn AMediaCodec_releaseOutputBuffer(_: *mut AMediaCodec, _: usize, _: bool) -> i32 { -1 }
}

use ffi::*;

const INFO_TRY_AGAIN: isize = -1;
const INFO_FORMAT_CHANGED: isize = -2;
const BUFFER_FLAG_EOS: u32 = 4;
const SEEK_PREVIOUS_SYNC: c_int = 0;

/// Lebar maksimum frame preview (piksel). Video 1080p diperkecil 2x, 4K 4x.
const PREVIEW_W: usize = 960;

// ---------------------------------------------------------------------------
// Tipe publik
// ---------------------------------------------------------------------------

/// Koreksi warna (dipanggang ke piksel saat konversi).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fx {
    pub brightness: f32, // -1..1
    pub contrast: f32,   // 0..2 (1 = normal)
    pub saturation: f32, // 0..2 (1 = normal)
}

impl Default for Fx {
    fn default() -> Self {
        Fx { brightness: 0.0, contrast: 1.0, saturation: 1.0 }
    }
}

impl Fx {
    pub fn is_neutral(&self) -> bool {
        self.brightness.abs() < 1e-4 && (self.contrast - 1.0).abs() < 1e-4 && (self.saturation - 1.0).abs() < 1e-4
    }
}

static SERIAL: AtomicU64 = AtomicU64::new(1);

pub struct Frame {
    pub serial: u64,
    pub pts: f64,
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone)]
pub struct LayerReq {
    pub key: u64,
    pub path: String,
    pub t: f64,
    pub playing: bool,
    pub fx: Fx,
}

type Queue = Arc<Mutex<VecDeque<Arc<Frame>>>>;

struct Shared {
    reqs: Mutex<Vec<LayerReq>>,
    cv: Condvar,
    queues: Mutex<HashMap<u64, Queue>>,
    failed: Mutex<HashSet<u64>>,
}

#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
}

impl Engine {
    pub fn start() -> Engine {
        let shared = Arc::new(Shared {
            reqs: Mutex::new(vec![]),
            cv: Condvar::new(),
            queues: Mutex::new(HashMap::new()),
            failed: Mutex::new(HashSet::new()),
        });
        let s2 = shared.clone();
        std::thread::Builder::new()
            .name("clipforge-video".into())
            .spawn(move || run(s2))
            .ok();
        Engine { shared }
    }

    /// Set daftar layer yang dibutuhkan sekarang (menimpa yang lama).
    pub fn set_layers(&self, reqs: Vec<LayerReq>) {
        *self.shared.reqs.lock().unwrap() = reqs;
        self.shared.cv.notify_one();
    }

    /// Frame terbaru dengan pts <= t (+ toleransi). Frame yang lebih lama dibuang.
    pub fn frame_for(&self, key: u64, t: f64) -> Option<Arc<Frame>> {
        let q = self.shared.queues.lock().unwrap().get(&key)?.clone();
        let mut g = q.lock().unwrap();
        let mut idx = None;
        for (i, f) in g.iter().enumerate() {
            if f.pts <= t + 0.012 {
                idx = Some(i);
            } else {
                break;
            }
        }
        let i = idx?;
        for _ in 0..i {
            g.pop_front();
        }
        g.front().cloned()
    }

    pub fn failed(&self, key: u64) -> bool {
        self.shared.failed.lock().unwrap().contains(&key)
    }
}

// ---------------------------------------------------------------------------
// Konversi YUV -> RGBA (murni Rust, diuji di desktop)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    Nv12,   // Y + UV interleaved
    I420,   // Y + U + V
}

#[derive(Clone, Copy, Debug)]
pub struct Geom {
    pub layout: Layout,
    pub stride: usize,
    pub slice_h: usize,
    pub crop_l: usize,
    pub crop_t: usize,
    pub crop_w: usize,
    pub crop_h: usize,
    pub rot: i32,
}

/// Mengembalikan (lebar, tinggi, rgba) setelah diperkecil (step) dan diputar.
pub fn yuv_to_rgba(buf: &[u8], g: &Geom, fx: &Fx) -> Option<(usize, usize, Vec<u8>)> {
    let (stride, sh) = (g.stride, g.slice_h);
    if stride == 0 || sh == 0 || g.crop_w == 0 || g.crop_h == 0 {
        return None;
    }
    let y_len = stride * sh;
    let need = match g.layout {
        Layout::Nv12 => y_len + y_len / 2,
        Layout::I420 => y_len + 2 * ((stride / 2) * (sh / 2)),
    };
    if buf.len() < need || g.crop_l + g.crop_w > stride || g.crop_t + g.crop_h > sh {
        return None;
    }
    let step = ((g.crop_w + PREVIEW_W - 1) / PREVIEW_W).max(1);
    let sw = g.crop_w / step;
    let shh = g.crop_h / step;
    if sw == 0 || shh == 0 {
        return None;
    }
    let (ow, oh) = if g.rot == 90 || g.rot == 270 { (shh, sw) } else { (sw, shh) };

    // LUT kecerahan/kontras
    let mut lut = [0u8; 256];
    for (i, o) in lut.iter_mut().enumerate() {
        let v = (i as f32 / 255.0 - 0.5) * fx.contrast + 0.5 + fx.brightness;
        *o = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    let neutral = fx.is_neutral();
    let sat = (fx.saturation.clamp(0.0, 3.0) * 256.0) as i32;

    let u_off = y_len;
    let v_off = y_len + (stride / 2) * (sh / 2);
    let mut out = vec![255u8; ow * oh * 4];

    for yd in 0..oh {
        for xd in 0..ow {
            let (xs, ys) = match g.rot {
                90 => (yd, shh - 1 - xd),
                180 => (sw - 1 - xd, shh - 1 - yd),
                270 => (sw - 1 - yd, xd),
                _ => (xd, yd),
            };
            let sx = g.crop_l + xs * step;
            let sy = g.crop_t + ys * step;
            let y = buf[sy * stride + sx] as i32;
            let (u, v) = match g.layout {
                Layout::Nv12 => {
                    let i = u_off + (sy / 2) * stride + (sx & !1);
                    (buf[i] as i32, buf[i + 1] as i32)
                }
                Layout::I420 => {
                    let i = (sy / 2) * (stride / 2) + sx / 2;
                    (buf[u_off + i] as i32, buf[v_off + i] as i32)
                }
            };
            // BT.709, rentang terbatas
            let c = 298 * (y - 16).max(0);
            let d = u - 128;
            let e = v - 128;
            let mut r = ((c + 459 * e + 128) >> 8).clamp(0, 255);
            let mut gg = ((c - 55 * d - 136 * e + 128) >> 8).clamp(0, 255);
            let mut b = ((c + 541 * d + 128) >> 8).clamp(0, 255);
            if !neutral {
                r = lut[r as usize] as i32;
                gg = lut[gg as usize] as i32;
                b = lut[b as usize] as i32;
                let l = (r * 77 + gg * 150 + b * 29) >> 8;
                r = (l + (((r - l) * sat) >> 8)).clamp(0, 255);
                gg = (l + (((gg - l) * sat) >> 8)).clamp(0, 255);
                b = (l + (((b - l) * sat) >> 8)).clamp(0, 255);
            }
            let o = (yd * ow + xd) * 4;
            out[o] = r as u8;
            out[o + 1] = gg as u8;
            out[o + 2] = b as u8;
        }
    }
    Some((ow, oh, out))
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

struct Decoder {
    ex: *mut AMediaExtractor,
    codec: *mut AMediaCodec,
    _file: File,
    q: Queue,
    fps: f64,
    rot: i32,
    fmt_w: usize,
    fmt_h: usize,
    // dari format output codec
    color: i32,
    stride: usize,
    slice_h: usize,
    crop: (usize, usize, usize, usize), // l, t, w, h
    have_out_fmt: bool,
    // keadaan
    input_eos: bool,
    output_eos: bool,
    seeked: bool,
    seek_t: f64,
    pos: f64,
    fx: Fx,
    unsupported: bool,
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

unsafe fn fmt_i32(f: *mut AMediaFormat, key: &str) -> Option<i32> {
    let mut v = 0i32;
    let k = cstr(key);
    if AMediaFormat_getInt32(f, k.as_ptr(), &mut v) {
        Some(v)
    } else {
        None
    }
}

impl Decoder {
    fn open(path: &str, q: Queue) -> Result<Decoder, String> {
        unsafe {
            let file = File::open(path).map_err(|e| format!("buka file: {e}"))?;
            let len = file.metadata().map_err(|e| e.to_string())?.len() as i64;
            let ex = AMediaExtractor_new();
            if ex.is_null() {
                return Err("extractor null".into());
            }
            if AMediaExtractor_setDataSourceFd(ex, file.as_raw_fd(), 0, len) != 0 {
                AMediaExtractor_delete(ex);
                return Err("setDataSourceFd gagal".into());
            }
            let n = AMediaExtractor_getTrackCount(ex);
            let mut chosen: Option<(usize, *mut AMediaFormat, String)> = None;
            for i in 0..n {
                let f = AMediaExtractor_getTrackFormat(ex, i);
                if f.is_null() {
                    continue;
                }
                let mut mp: *const c_char = std::ptr::null();
                let k = cstr("mime");
                let mime = if AMediaFormat_getString(f, k.as_ptr(), &mut mp) && !mp.is_null() {
                    CStr::from_ptr(mp).to_string_lossy().to_string()
                } else {
                    String::new()
                };
                if mime.starts_with("video/") {
                    chosen = Some((i, f, mime));
                    break;
                }
                AMediaFormat_delete(f);
            }
            let Some((idx, fmt, mime)) = chosen else {
                AMediaExtractor_delete(ex);
                return Err("tidak ada track video".into());
            };
            AMediaExtractor_selectTrack(ex, idx);
            let w = fmt_i32(fmt, "width").unwrap_or(0).max(0) as usize;
            let h = fmt_i32(fmt, "height").unwrap_or(0).max(0) as usize;
            let rot = fmt_i32(fmt, "rotation-degrees").unwrap_or(0);
            let fps = fmt_i32(fmt, "frame-rate").filter(|f| *f > 0).unwrap_or(30) as f64;

            // minta keluaran NV12 (semi-planar), umum didukung decoder hardware
            let ck = cstr("color-format");
            AMediaFormat_setInt32(fmt, ck.as_ptr(), 21);

            let mimec = cstr(&mime);
            let codec = AMediaCodec_createDecoderByType(mimec.as_ptr());
            if codec.is_null() {
                AMediaFormat_delete(fmt);
                AMediaExtractor_delete(ex);
                return Err(format!("decoder {mime} tidak tersedia"));
            }
            if AMediaCodec_configure(codec, fmt, std::ptr::null_mut(), std::ptr::null_mut(), 0) != 0 {
                AMediaFormat_delete(fmt);
                AMediaCodec_delete(codec);
                AMediaExtractor_delete(ex);
                return Err("configure gagal".into());
            }
            AMediaFormat_delete(fmt);
            if AMediaCodec_start(codec) != 0 {
                AMediaCodec_delete(codec);
                AMediaExtractor_delete(ex);
                return Err("start gagal".into());
            }
            Ok(Decoder {
                ex,
                codec,
                _file: file,
                q,
                fps,
                rot,
                fmt_w: w,
                fmt_h: h,
                color: 21,
                stride: w,
                slice_h: h,
                crop: (0, 0, w, h),
                have_out_fmt: false,
                input_eos: false,
                output_eos: false,
                seeked: false,
                seek_t: 0.0,
                pos: 0.0,
                fx: Fx::default(),
                unsupported: false,
            })
        }
    }

    fn do_seek(&mut self, t: f64) {
        unsafe {
            AMediaExtractor_seekTo(self.ex, (t.max(0.0) * 1e6) as i64, SEEK_PREVIOUS_SYNC);
            AMediaCodec_flush(self.codec);
        }
        self.q.lock().unwrap().clear();
        self.input_eos = false;
        self.output_eos = false;
        self.seeked = true;
        self.seek_t = t;
        self.pos = t;
    }

    fn read_out_format(&mut self) {
        unsafe {
            let f = AMediaCodec_getOutputFormat(self.codec);
            if f.is_null() {
                return;
            }
            let w = fmt_i32(f, "width").unwrap_or(self.fmt_w as i32).max(1) as usize;
            let h = fmt_i32(f, "height").unwrap_or(self.fmt_h as i32).max(1) as usize;
            self.color = fmt_i32(f, "color-format").unwrap_or(21);
            self.stride = fmt_i32(f, "stride").filter(|s| *s > 0).unwrap_or(w as i32) as usize;
            self.slice_h = fmt_i32(f, "slice-height").filter(|s| *s > 0).unwrap_or(h as i32) as usize;
            let cl = fmt_i32(f, "crop-left");
            let ct = fmt_i32(f, "crop-top");
            let cr = fmt_i32(f, "crop-right");
            let cb = fmt_i32(f, "crop-bottom");
            self.crop = match (cl, ct, cr, cb) {
                (Some(l), Some(t), Some(r), Some(b)) if r >= l && b >= t => {
                    (l as usize, t as usize, (r - l + 1) as usize, (b - t + 1) as usize)
                }
                _ => (0, 0, w, h),
            };
            AMediaFormat_delete(f);
            self.have_out_fmt = true;
            // 21 = SemiPlanar, 0x7F420888 = Flexible (praktiknya NV12), 19 = Planar
            if !matches!(self.color, 21 | 19 | 0x7F42_0888) {
                self.unsupported = true;
            }
        }
    }

    fn step(&mut self, target: f64, playing: bool) -> bool {
        let mut progressed = false;
        unsafe {
            // 1) isi input
            let mut guard = 0;
            while !self.input_eos && guard < 8 {
                guard += 1;
                let idx = AMediaCodec_dequeueInputBuffer(self.codec, 0);
                if idx < 0 {
                    break;
                }
                let mut cap = 0usize;
                let p = AMediaCodec_getInputBuffer(self.codec, idx as usize, &mut cap);
                if p.is_null() {
                    break;
                }
                let n = AMediaExtractor_readSampleData(self.ex, p, cap);
                if n < 0 {
                    AMediaCodec_queueInputBuffer(self.codec, idx as usize, 0, 0, 0, BUFFER_FLAG_EOS);
                    self.input_eos = true;
                } else {
                    let t = AMediaExtractor_getSampleTime(self.ex).max(0);
                    AMediaCodec_queueInputBuffer(self.codec, idx as usize, 0, n as usize, t as u64, 0);
                    AMediaExtractor_advance(self.ex);
                }
                progressed = true;
            }

            // 2) jangan decode terlalu jauh di depan
            let max_q = if playing { 5 } else { 2 };
            {
                let q = self.q.lock().unwrap();
                if q.len() >= max_q && q.back().map_or(false, |f| f.pts > target) {
                    return progressed;
                }
            }

            // 3) ambil satu output
            let mut info = BufInfo::default();
            let idx = AMediaCodec_dequeueOutputBuffer(self.codec, &mut info, 3000);
            if idx >= 0 {
                progressed = true;
                let pts = info.presentation_time_us as f64 / 1e6;
                self.pos = pts;
                if info.flags & BUFFER_FLAG_EOS != 0 {
                    self.output_eos = true;
                }
                let convert = info.size > 0 && pts >= target - 1.5 / self.fps;
                if convert {
                    if !self.have_out_fmt {
                        self.read_out_format();
                    }
                    let mut cap = 0usize;
                    let p = AMediaCodec_getOutputBuffer(self.codec, idx as usize, &mut cap);
                    if !p.is_null() && !self.unsupported {
                        let buf = std::slice::from_raw_parts(p.add(info.offset.max(0) as usize), cap.saturating_sub(info.offset.max(0) as usize));
                        let g = Geom {
                            layout: if self.color == 19 { Layout::I420 } else { Layout::Nv12 },
                            stride: self.stride,
                            slice_h: self.slice_h,
                            crop_l: self.crop.0,
                            crop_t: self.crop.1,
                            crop_w: self.crop.2,
                            crop_h: self.crop.3,
                            rot: self.rot,
                        };
                        match yuv_to_rgba(buf, &g, &self.fx) {
                            Some((w, h, rgba)) => {
                                let fr = Arc::new(Frame { serial: SERIAL.fetch_add(1, Ordering::Relaxed), pts, w, h, rgba });
                                let mut q = self.q.lock().unwrap();
                                q.push_back(fr);
                                while q.len() >= 2 && q[1].pts <= target {
                                    q.pop_front();
                                }
                                while q.len() > 8 {
                                    q.pop_front();
                                }
                            }
                            None => self.unsupported = true,
                        }
                    }
                }
                AMediaCodec_releaseOutputBuffer(self.codec, idx as usize, false);
            } else if idx == INFO_FORMAT_CHANGED {
                self.read_out_format();
                progressed = true;
            } else if idx == INFO_TRY_AGAIN {
                // belum ada output
            }
        }
        progressed
    }

    /// Dipanggil terus-menerus oleh thread engine. Mengembalikan true kalau ada kemajuan.
    fn drive(&mut self, target: f64, playing: bool, fx: Fx) -> bool {
        let target = target.max(0.0);
        let need_seek = if !self.seeked || fx != self.fx {
            true
        } else {
            let floor = self.q.lock().unwrap().front().map(|f| f.pts).unwrap_or(self.seek_t);
            target < floor - 0.08 || (!self.output_eos && target > self.pos + 1.2)
        };
        if need_seek {
            self.fx = fx;
            self.do_seek(target);
        }
        let deadline = Instant::now() + Duration::from_millis(10);
        let mut worked = false;
        while Instant::now() < deadline && !self.unsupported {
            if !self.step(target, playing) {
                break;
            }
            worked = true;
        }
        worked
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            AMediaCodec_stop(self.codec);
            AMediaCodec_delete(self.codec);
            AMediaExtractor_delete(self.ex);
        }
    }
}

// ---------------------------------------------------------------------------
// Thread engine
// ---------------------------------------------------------------------------

fn run(shared: Arc<Shared>) {
    let mut decs: HashMap<u64, Decoder> = HashMap::new();
    loop {
        let reqs: Vec<LayerReq> = {
            let mut g = shared.reqs.lock().unwrap();
            if g.is_empty() {
                g = shared.cv.wait_timeout(g, Duration::from_millis(100)).unwrap().0;
            }
            g.clone()
        };

        let mut worked = false;
        for r in &reqs {
            if shared.failed.lock().unwrap().contains(&r.key) {
                continue;
            }
            if !decs.contains_key(&r.key) {
                let q: Queue = Arc::new(Mutex::new(VecDeque::new()));
                match catch_unwind(AssertUnwindSafe(|| Decoder::open(&r.path, q.clone()))) {
                    Ok(Ok(d)) => {
                        shared.queues.lock().unwrap().insert(r.key, q);
                        decs.insert(r.key, d);
                    }
                    _ => {
                        shared.failed.lock().unwrap().insert(r.key);
                        continue;
                    }
                }
            }
            let d = decs.get_mut(&r.key).unwrap();
            let res = catch_unwind(AssertUnwindSafe(|| d.drive(r.t, r.playing, r.fx)));
            match res {
                Ok(w) => worked |= w,
                Err(_) => {
                    shared.failed.lock().unwrap().insert(r.key);
                }
            }
            if d.unsupported {
                shared.failed.lock().unwrap().insert(r.key);
            }
        }

        // buang decoder yang tidak dipakai (sisakan satu cadangan)
        let live: HashSet<u64> = reqs.iter().map(|r| r.key).collect();
        let mut stale: Vec<u64> = decs.keys().filter(|k| !live.contains(k)).copied().collect();
        if decs.len() > live.len() + 1 || !shared.failed.lock().unwrap().is_empty() {
            stale.sort();
            let drop_n = stale.len().saturating_sub(1);
            let failed = shared.failed.lock().unwrap().clone();
            for k in stale.iter().take(drop_n).chain(failed.iter()) {
                decs.remove(k);
                shared.queues.lock().unwrap().remove(k);
            }
        }

        if !worked {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

// ---------------------------------------------------------------------------
// Tes (desktop): cargo test / rustc --test
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_nv12(w: usize, h: usize, y: u8, u: u8, v: u8) -> Vec<u8> {
        let mut b = vec![y; w * h];
        for _ in 0..(w / 2) * (h / 2) {
            b.push(u);
            b.push(v);
        }
        b
    }

    fn geom(w: usize, h: usize, rot: i32) -> Geom {
        Geom { layout: Layout::Nv12, stride: w, slice_h: h, crop_l: 0, crop_t: 0, crop_w: w, crop_h: h, rot }
    }

    #[test]
    fn red_is_red() {
        // BT.709 merah: Y~63, U~102, V~240 (rentang terbatas)
        let b = solid_nv12(64, 32, 63, 102, 240);
        let (w, h, px) = yuv_to_rgba(&b, &geom(64, 32, 0), &Fx::default()).unwrap();
        assert_eq!((w, h), (64, 32));
        assert!(px[0] > 230 && px[1] < 25 && px[2] < 25, "{:?}", &px[..4]);
        assert_eq!(px[3], 255);
    }

    #[test]
    fn white_and_black() {
        let (_, _, w) = yuv_to_rgba(&solid_nv12(16, 16, 235, 128, 128), &geom(16, 16, 0), &Fx::default()).unwrap();
        assert!(w[0] >= 253 && w[1] >= 253 && w[2] >= 253);
        let (_, _, k) = yuv_to_rgba(&solid_nv12(16, 16, 16, 128, 128), &geom(16, 16, 0), &Fx::default()).unwrap();
        assert!(k[0] <= 2 && k[1] <= 2 && k[2] <= 2);
    }

    #[test]
    fn rotation_swaps_dims() {
        let b = solid_nv12(64, 32, 100, 128, 128);
        let (w, h, _) = yuv_to_rgba(&b, &geom(64, 32, 90), &Fx::default()).unwrap();
        assert_eq!((w, h), (32, 64));
        let (w, h, _) = yuv_to_rgba(&b, &geom(64, 32, 270), &Fx::default()).unwrap();
        assert_eq!((w, h), (32, 64));
        let (w, h, _) = yuv_to_rgba(&b, &geom(64, 32, 180), &Fx::default()).unwrap();
        assert_eq!((w, h), (64, 32));
    }

    #[test]
    fn rotation_moves_pixels_correctly() {
        // Gambar 4x2: piksel kiri-atas terang (Y=235), sisanya gelap (Y=16).
        let (w, h) = (4usize, 2usize);
        let mut b = solid_nv12(w, h, 16, 128, 128);
        b[0] = 235;
        let px = |rot: i32| yuv_to_rgba(&b, &Geom { layout: Layout::Nv12, stride: w, slice_h: h, crop_l: 0, crop_t: 0, crop_w: w, crop_h: h, rot }, &Fx::default()).unwrap();
        let bright = |o: &(usize, usize, Vec<u8>), x: usize, y: usize| o.2[(y * o.0 + x) * 4] > 200;
        // 0: kiri-atas
        let o = px(0);
        assert!(bright(&o, 0, 0));
        // 90 searah jarum jam: kiri-atas -> kanan-atas (dimensi 2x4)
        let o = px(90);
        assert_eq!((o.0, o.1), (2, 4));
        assert!(bright(&o, 1, 0));
        // 180: kanan-bawah
        let o = px(180);
        assert!(bright(&o, 3, 1));
        // 270 (90 berlawanan): kiri-bawah
        let o = px(270);
        assert!(bright(&o, 0, 3));
    }

    #[test]
    fn downscale_big_frames() {
        let b = solid_nv12(1920, 1080, 100, 128, 128);
        let (w, h, _) = yuv_to_rgba(&b, &geom(1920, 1080, 0), &Fx::default()).unwrap();
        assert_eq!((w, h), (960, 540));
    }

    #[test]
    fn rejects_short_buffer_and_bad_crop() {
        let b = vec![0u8; 100];
        assert!(yuv_to_rgba(&b, &geom(64, 32, 0), &Fx::default()).is_none());
        let b = solid_nv12(64, 32, 100, 128, 128);
        let mut g = geom(64, 32, 0);
        g.crop_w = 80;
        assert!(yuv_to_rgba(&b, &g, &Fx::default()).is_none());
    }

    #[test]
    fn fx_brightness_contrast_saturation() {
        let b = solid_nv12(16, 16, 126, 128, 128); // abu-abu tengah
        let base = yuv_to_rgba(&b, &geom(16, 16, 0), &Fx::default()).unwrap().2[0] as i32;
        let bright = yuv_to_rgba(&b, &geom(16, 16, 0), &Fx { brightness: 0.2, ..Fx::default() }).unwrap().2[0] as i32;
        assert!(bright > base + 30);
        // saturasi 0 -> r=g=b
        let gray = yuv_to_rgba(&solid_nv12(16, 16, 63, 102, 240), &geom(16, 16, 0), &Fx { saturation: 0.0, ..Fx::default() }).unwrap().2;
        assert!((gray[0] as i32 - gray[1] as i32).abs() <= 2 && (gray[1] as i32 - gray[2] as i32).abs() <= 2);
    }

    #[test]
    fn i420_layout() {
        let (w, h) = (16usize, 16usize);
        let mut b = vec![100u8; w * h];
        b.extend(vec![102u8; (w / 2) * (h / 2)]); // U
        b.extend(vec![240u8; (w / 2) * (h / 2)]); // V
        let g = Geom { layout: Layout::I420, stride: w, slice_h: h, crop_l: 0, crop_t: 0, crop_w: w, crop_h: h, rot: 0 };
        let (_, _, px) = yuv_to_rgba(&b, &g, &Fx::default()).unwrap();
        assert!(px[0] > px[2] + 100, "harus kemerahan: {:?}", &px[..4]);
    }

    #[test]
    fn engine_fails_gracefully_without_ndk() {
        let e = Engine::start();
        e.set_layers(vec![LayerReq { key: 1, path: "/tidak/ada.mp4".into(), t: 0.0, playing: false, fx: Fx::default() }]);
        for _ in 0..50 {
            if e.failed(1) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(e.failed(1));
        assert!(e.frame_for(1, 0.0).is_none());
    }
}
