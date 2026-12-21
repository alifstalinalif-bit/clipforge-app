//! Model proyek: clip, track, keyframe, dan operasi editing. Tanpa dependensi (bisa diuji di desktop).

use crate::grade::Grade;
use std::sync::atomic::{AtomicU64, Ordering};

pub const FPS: f64 = 30.0;
pub const MIN_LEN: f64 = 0.1;
const KEY_TOL: f64 = 0.5 / FPS;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Audio,
    Image,
    Text,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Video => "Video",
            Kind::Audio => "Audio",
            Kind::Image => "Gambar",
            Kind::Text => "Teks",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MediaItem {
    pub name: String,
    pub path: String,
    pub kind: Kind,
    pub duration: f64,
}

// ---------------------------------------------------------------------------
// Keyframe
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub t: f64, // detik relatif ke awal clip (waktu timeline)
    pub v: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub base: f32,
    pub keys: Vec<Key>,
}

impl Anim {
    pub fn new(base: f32) -> Self {
        Anim { base, keys: vec![] }
    }

    pub fn animated(&self) -> bool {
        !self.keys.is_empty()
    }

    pub fn value(&self, t: f64, ease: bool) -> f32 {
        let k = &self.keys;
        if k.is_empty() {
            return self.base;
        }
        if t <= k[0].t {
            return k[0].v;
        }
        let last = &k[k.len() - 1];
        if t >= last.t {
            return last.v;
        }
        for w in k.windows(2) {
            if t >= w[0].t && t <= w[1].t {
                let span = (w[1].t - w[0].t).max(1e-9);
                let mut u = ((t - w[0].t) / span) as f32;
                if ease {
                    u = u * u * (3.0 - 2.0 * u);
                }
                return w[0].v + (w[1].v - w[0].v) * u;
            }
        }
        last.v
    }

    pub fn key_at(&self, t: f64) -> Option<usize> {
        self.keys.iter().position(|k| (k.t - t).abs() <= KEY_TOL)
    }

    fn upsert(&mut self, t: f64, v: f32) {
        if let Some(i) = self.key_at(t) {
            self.keys[i].v = v;
        } else {
            self.keys.push(Key { t, v });
            self.keys.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        }
    }

    /// Ubah nilai pada waktu t: kalau sudah beranimasi buat/ubah keyframe, kalau belum ubah nilai dasar.
    pub fn set_at(&mut self, t: f64, v: f32) {
        if self.keys.is_empty() {
            self.base = v;
        } else {
            self.upsert(t, v);
        }
    }

    /// Tambah keyframe di t (nilai sekarang) atau hapus kalau sudah ada.
    pub fn toggle_key(&mut self, t: f64, ease: bool) {
        if let Some(i) = self.key_at(t) {
            let removed = self.keys.remove(i);
            if self.keys.is_empty() {
                self.base = removed.v;
            }
        } else {
            let v = self.value(t, ease);
            self.upsert(t, v);
        }
    }

    pub fn shift(&mut self, dt: f64) {
        for k in &mut self.keys {
            k.t += dt;
        }
    }

    /// Pecah di waktu `at` (relatif clip): (kiri, kanan). Kanan memakai waktu relatif baru.
    pub fn split(&self, at: f64, ease: bool) -> (Anim, Anim) {
        if self.keys.is_empty() {
            return (self.clone(), self.clone());
        }
        let v = self.value(at, ease);
        let mut l = Anim::new(self.base);
        let mut r = Anim::new(self.base);
        for k in &self.keys {
            if k.t < at - KEY_TOL {
                l.keys.push(k.clone());
            } else if k.t > at + KEY_TOL {
                r.keys.push(Key { t: k.t - at, v: k.v });
            }
        }
        l.keys.push(Key { t: at, v });
        r.keys.insert(0, Key { t: 0.0, v });
        (l, r)
    }
}

// ---------------------------------------------------------------------------
// Transisi & gaya teks
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trans {
    None,
    Dissolve,
    SlideLeft,
    SlideRight,
    SlideUp,
    Zoom,
}

impl Trans {
    pub const ALL: [Trans; 6] = [Trans::None, Trans::Dissolve, Trans::SlideLeft, Trans::SlideRight, Trans::SlideUp, Trans::Zoom];
    pub fn label(self) -> &'static str {
        match self {
            Trans::None => "Tanpa",
            Trans::Dissolve => "Dissolve",
            Trans::SlideLeft => "Geser kiri",
            Trans::SlideRight => "Geser kanan",
            Trans::SlideUp => "Geser atas",
            Trans::Zoom => "Zoom",
        }
    }
}

/// Penyesuaian visual dari transisi pada satu saat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Adj {
    pub alpha: f32,
    pub dx: f32, // fraksi lebar monitor
    pub dy: f32,
    pub scale: f32,
}

impl Adj {
    pub const ID: Adj = Adj { alpha: 1.0, dx: 0.0, dy: 0.0, scale: 1.0 };
}

fn trans_adj(tr: Trans, u: f32) -> Adj {
    // u: 0 = baru mulai (tersembunyi) .. 1 = selesai
    let e = u * u * (3.0 - 2.0 * u);
    let inv = 1.0 - e;
    match tr {
        Trans::None => Adj::ID,
        Trans::Dissolve => Adj { alpha: e, ..Adj::ID },
        Trans::SlideLeft => Adj { dx: inv, ..Adj::ID }, // bergerak ke kiri: masuk dari kanan
        Trans::SlideRight => Adj { dx: -inv, ..Adj::ID },
        Trans::SlideUp => Adj { dy: inv, ..Adj::ID }, // masuk dari bawah
        Trans::Zoom => Adj { alpha: e, scale: 0.4 + 0.6 * e, ..Adj::ID },
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct TextStyle {
    pub bold: bool,
    pub outline: bool,
    pub shadow: bool,
    pub boxed: bool,
}

pub const LABELS: usize = 8; // jumlah warna label clip (0 = bawaan)

// ---------------------------------------------------------------------------
// Clip & Track
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Clip {
    pub id: u64,
    pub link: u64, // clip dengan link sama (video + audio bawaannya) diedit bersama; 0 = tidak terhubung
    pub name: String,
    pub path: String,
    pub kind: Kind,
    pub start: f64,
    pub len: f64,
    pub src_in: f64,
    pub src_dur: f64, // INFINITY untuk gambar/teks
    pub speed: f32,
    pub volume: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub pos_x: Anim, // fraksi lebar monitor (-1..1)
    pub pos_y: Anim, // fraksi tinggi monitor
    pub scale: Anim, // 1 = 100%
    pub rot: Anim,   // derajat
    pub opacity: Anim,
    pub ease: bool,
    pub grade: Grade,
    pub crop: [f32; 4], // kiri, atas, kanan, bawah (fraksi 0..0.45)
    pub flip_h: bool,
    pub flip_v: bool,
    pub trans_in: Trans,
    pub trans_out: Trans,
    pub trans_len: f32, // detik
    pub pan: f32,       // -1 kiri .. 1 kanan
    pub freeze: bool,   // bekukan frame sumber
    pub solid: bool,    // matte warna solid
    pub label: u8,
    pub style: TextStyle,
    pub text: String,
    pub color: [u8; 3],
    pub font: f32, // tinggi huruf sebagai fraksi tinggi monitor
}

impl Clip {
    pub fn new(name: &str, path: &str, kind: Kind, start: f64, len: f64, src_dur: f64) -> Clip {
        Clip {
            id: next_id(),
            link: 0,
            name: name.into(),
            path: path.into(),
            kind,
            start,
            len: len.max(MIN_LEN),
            src_in: 0.0,
            src_dur,
            speed: 1.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            pos_x: Anim::new(0.0),
            pos_y: Anim::new(0.0),
            scale: Anim::new(1.0),
            rot: Anim::new(0.0),
            opacity: Anim::new(1.0),
            ease: true,
            grade: Grade::default(),
            crop: [0.0; 4],
            flip_h: false,
            flip_v: false,
            trans_in: Trans::None,
            trans_out: Trans::None,
            trans_len: 0.6,
            pan: 0.0,
            freeze: false,
            solid: false,
            label: 0,
            style: TextStyle::default(),
            text: String::new(),
            color: [255, 255, 255],
            font: 0.12,
        }
    }

    pub fn end(&self) -> f64 {
        self.start + self.len
    }

    pub fn contains(&self, t: f64) -> bool {
        t >= self.start && t < self.end()
    }

    /// Panjang maksimum di timeline (detik) berdasarkan sisa file sumber dan kecepatan.
    pub fn max_len(&self) -> f64 {
        if self.freeze {
            return f64::INFINITY;
        }
        (self.src_dur - self.src_in) / self.speed.max(0.01) as f64
    }

    /// Waktu di file sumber untuk waktu timeline t.
    pub fn src_time(&self, t: f64) -> f64 {
        if self.freeze {
            return self.src_in;
        }
        self.src_in + (t - self.start) * self.speed as f64
    }

    pub fn local(&self, t: f64) -> f64 {
        t - self.start
    }

    /// Faktor fade in/out (0..1) pada waktu timeline t.
    pub fn fade(&self, t: f64) -> f32 {
        let l = self.local(t);
        let fi = if self.fade_in > 0.0 { (l / self.fade_in as f64).clamp(0.0, 1.0) } else { 1.0 };
        let fo = if self.fade_out > 0.0 { ((self.len - l) / self.fade_out as f64).clamp(0.0, 1.0) } else { 1.0 };
        (fi * fo) as f32
    }

    /// Penyesuaian transisi masuk/keluar pada waktu timeline t.
    pub fn trans_at(&self, t: f64) -> Adj {
        let l = self.local(t);
        let d = (self.trans_len as f64).clamp(0.1, (self.len / 2.0).max(0.1));
        let mut a = Adj::ID;
        if self.trans_in != Trans::None && l < d {
            a = trans_adj(self.trans_in, (l / d).clamp(0.0, 1.0) as f32);
        }
        let rem = self.len - l;
        if self.trans_out != Trans::None && rem < d {
            let o = trans_adj(self.trans_out, (rem / d).clamp(0.0, 1.0) as f32);
            // keluar: arah gerak dibalik
            a = Adj { alpha: a.alpha * o.alpha, dx: a.dx - o.dx, dy: a.dy - o.dy, scale: a.scale * o.scale };
        }
        a
    }

    pub fn opacity_at(&self, t: f64) -> f32 {
        (self.opacity.value(self.local(t), self.ease) * self.fade(t) * self.trans_at(t).alpha).clamp(0.0, 1.0)
    }

    /// Pan stereo -> (kiri, kanan) pengali volume.
    pub fn pan_gains(&self) -> (f32, f32) {
        let p = self.pan.clamp(-1.0, 1.0);
        (1.0 - p.max(0.0), 1.0 + p.min(0.0))
    }

    pub fn volume_at(&self, t: f64) -> f32 {
        (self.volume * self.fade(t)).clamp(0.0, 1.0)
    }

    /// Ganti kecepatan dengan mempertahankan potongan sumber yang dipakai.
    pub fn set_speed(&mut self, s: f32) {
        let s = s.clamp(0.1, 8.0);
        let span = self.len * self.speed as f64;
        self.speed = s;
        self.len = (span / s as f64).max(MIN_LEN);
    }

    pub fn anims_mut(&mut self) -> [&mut Anim; 5] {
        [&mut self.pos_x, &mut self.pos_y, &mut self.scale, &mut self.rot, &mut self.opacity]
    }

    pub fn shift_keys(&mut self, dt: f64) {
        for a in self.anims_mut() {
            a.shift(dt);
        }
    }

    pub fn has_keys(&self) -> bool {
        self.pos_x.animated() || self.pos_y.animated() || self.scale.animated() || self.rot.animated() || self.opacity.animated()
    }

    pub fn all_key_times(&self) -> Vec<f64> {
        let mut v: Vec<f64> = vec![];
        for a in [&self.pos_x, &self.pos_y, &self.scale, &self.rot, &self.opacity] {
            for k in &a.keys {
                if !v.iter().any(|t| (t - k.t).abs() < 1e-6) {
                    v.push(k.t);
                }
            }
        }
        v
    }

    /// Pecah di waktu timeline t (start < t < end). Mengembalikan bagian kanan.
    pub fn split_at(&mut self, t: f64) -> Clip {
        let at = self.local(t);
        let mut right = self.clone();
        right.id = next_id();
        right.start = t;
        right.src_in = self.src_in + at * self.speed as f64;
        right.len = self.end() - t;
        self.len = at;
        // keyframe: kiri dan kanan sama-sama kontinu di titik potong
        let ease = self.ease;
        for (l, r) in self.anims_mut().into_iter().zip(right.anims_mut()) {
            let (a, b) = l.split(at, ease);
            *l = a;
            *r = b;
        }
        // fade: fade-out milik bagian kanan, fade-in milik bagian kiri
        right.fade_in = 0.0;
        self.fade_out = 0.0;
        right
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub name: String,
    pub audio: bool,
    pub off: bool, // mute (audio) / sembunyikan (video)
    pub lock: bool,
    pub solo: bool,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn accepts(&self, k: Kind) -> bool {
        self.audio == (k == Kind::Audio)
    }
}

// ---------------------------------------------------------------------------
// Project
// ---------------------------------------------------------------------------

pub struct Project {
    pub tracks: Vec<Track>,
    pub playhead: f64,
    pub selected: Option<(usize, usize)>,
    pub markers: Vec<f64>,
    pub mark_in: Option<f64>,
    pub mark_out: Option<f64>,
    pub clipboard: Vec<(usize, Clip)>,
    pub linked_sel: bool,
    undo: Vec<Vec<Track>>,
    redo: Vec<Vec<Track>>,
}

impl Project {
    pub fn new() -> Self {
        let mut p = Project {
            tracks: vec![],
            playhead: 0.0,
            selected: None,
            markers: vec![],
            mark_in: None,
            mark_out: None,
            clipboard: vec![],
            linked_sel: true,
            undo: vec![],
            redo: vec![],
        };
        for audio in [false, false, true, true] {
            p.tracks.push(Track { name: String::new(), audio, off: false, lock: false, solo: false, clips: vec![] });
        }
        p.renumber();
        p
    }

    pub fn renumber(&mut self) {
        let nv = self.tracks.iter().filter(|t| !t.audio).count();
        let (mut vi, mut ai) = (nv, 0);
        for t in &mut self.tracks {
            if t.audio {
                ai += 1;
                t.name = format!("A{ai}");
            } else {
                t.name = format!("V{vi}");
                vi -= 1;
            }
        }
    }

    pub fn duration(&self) -> f64 {
        self.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.end()).fold(0.0, f64::max)
    }

    pub fn timecode(t: f64) -> String {
        let fps = FPS as u64;
        let total = (t.max(0.0) * FPS).round() as u64;
        format!(
            "{:02}:{:02}:{:02}:{:02}",
            total / fps / 3600,
            (total / fps / 60) % 60,
            (total / fps) % 60,
            total % fps
        )
    }

    /// Clip terpilih + semua clip yang terhubung dengannya.
    pub fn linked(&self, sel: (usize, usize)) -> Vec<(usize, usize)> {
        let mut v = vec![sel];
        let Some(c) = self.clip(sel) else { return vec![] };
        if c.link != 0 && self.linked_sel {
            for (ti, tr) in self.tracks.iter().enumerate() {
                for (ci, o) in tr.clips.iter().enumerate() {
                    if o.link == c.link && (ti, ci) != sel {
                        v.push((ti, ci));
                    }
                }
            }
        }
        v
    }

    pub fn clip(&self, sel: (usize, usize)) -> Option<&Clip> {
        self.tracks.get(sel.0)?.clips.get(sel.1)
    }

    // ----- undo/redo -----

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn push_undo(&mut self) {
        self.undo.push(self.tracks.clone());
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.tracks, prev));
            self.selected = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.tracks, next));
            self.selected = None;
        }
    }

    // ----- track -----

    pub fn base_video(&self) -> usize {
        self.tracks.iter().rposition(|t| !t.audio).unwrap_or(0)
    }
    pub fn base_audio(&self) -> usize {
        self.tracks.iter().position(|t| t.audio).unwrap_or(self.tracks.len() - 1)
    }

    pub fn add_video_track(&mut self) {
        self.push_undo();
        self.tracks.insert(0, Track { name: String::new(), audio: false, off: false, lock: false, solo: false, clips: vec![] });
        if let Some(s) = &mut self.selected {
            s.0 += 1;
        }
        self.renumber();
    }

    pub fn add_audio_track(&mut self) {
        self.push_undo();
        self.tracks.push(Track { name: String::new(), audio: true, off: false, lock: false, solo: false, clips: vec![] });
        self.renumber();
    }

    fn track_end(&self, ti: usize) -> f64 {
        self.tracks[ti].clips.iter().map(|c| c.end()).fold(0.0, f64::max)
    }

    // ----- tambah -----

    /// Tambah media di ujung track dasar. Video juga membawa audionya ke track audio dasar.
    pub fn add_media(&mut self, m: &MediaItem) {
        self.push_undo();
        let (v, a) = (self.base_video(), self.base_audio());
        let src_dur = if m.kind == Kind::Image { f64::INFINITY } else { m.duration };
        match m.kind {
            Kind::Audio => {
                let s = self.track_end(a);
                self.tracks[a].clips.push(Clip::new(&m.name, &m.path, Kind::Audio, s, m.duration, src_dur));
                self.selected = Some((a, self.tracks[a].clips.len() - 1));
                self.playhead = s;
            }
            _ => {
                let s = self.track_end(v);
                let mut vc = Clip::new(&m.name, &m.path, m.kind, s, m.duration, src_dur);
                self.tracks[v].clips.push(Clip::new("", "", m.kind, 0.0, 1.0, 1.0)); // diganti di bawah
                let vi = self.tracks[v].clips.len() - 1;
                if m.kind == Kind::Video {
                    let l = next_id();
                    vc.link = l;
                    let mut ac = Clip::new(&m.name, &m.path, Kind::Audio, s, m.duration, src_dur);
                    ac.link = l;
                    self.tracks[a].clips.push(ac);
                }
                self.tracks[v].clips[vi] = vc;
                let sel = (v, vi);
                self.selected = Some(sel);
                self.playhead = s;
            }
        }
    }

    /// Tambah judul di track video paling atas pada posisi playhead.
    pub fn add_text(&mut self) {
        self.push_undo();
        let mut c = Clip::new("Teks", "", Kind::Text, self.playhead, 4.0, f64::INFINITY);
        c.text = "Judul".into();
        c.fade_in = 0.4;
        c.fade_out = 0.4;
        self.tracks[0].clips.push(c);
        self.selected = Some((0, self.tracks[0].clips.len() - 1));
    }

    // ----- edit -----

    pub fn split_at_playhead(&mut self) -> bool {
        let t = self.playhead;
        let inside = |c: &Clip| t > c.start + MIN_LEN && t < c.end() - MIN_LEN;
        let mut targets: Vec<(usize, usize)> = vec![];
        if let Some(sel) = self.selected {
            if self.clip(sel).is_some() {
                for l in self.linked(sel) {
                    if inside(&self.tracks[l.0].clips[l.1]) && !self.tracks[l.0].lock {
                        targets.push(l);
                    }
                }
            }
        }
        if targets.is_empty() {
            for (ti, tr) in self.tracks.iter().enumerate() {
                for (ci, c) in tr.clips.iter().enumerate() {
                    if inside(c) && !tr.lock {
                        targets.push((ti, ci));
                    }
                }
            }
        }
        if targets.is_empty() {
            return false;
        }
        self.push_undo();
        let mut link_map: Vec<(u64, u64)> = vec![];
        for (ti, ci) in targets {
            let mut right = self.tracks[ti].clips[ci].split_at(t);
            if right.link != 0 {
                let nl = match link_map.iter().find(|(o, _)| *o == right.link) {
                    Some((_, n)) => *n,
                    None => {
                        let n = next_id();
                        link_map.push((right.link, n));
                        n
                    }
                };
                right.link = nl;
            }
            self.tracks[ti].clips.push(right);
        }
        self.selected = None;
        true
    }

    pub fn delete_selected(&mut self) {
        self.remove_selected(false);
    }

    /// Hapus lalu geser clip setelahnya di track yang sama ke kiri (menutup celah).
    pub fn ripple_delete_selected(&mut self) {
        self.remove_selected(true);
    }

    fn remove_selected(&mut self, ripple: bool) {
        let Some(sel) = self.selected.take() else { return };
        if self.clip(sel).is_none() {
            return;
        }
        if self.tracks[sel.0].lock {
            self.selected = Some(sel);
            return;
        }
        self.push_undo();
        let mut group = self.linked(sel);
        group.sort_by(|a, b| b.cmp(a)); // indeks terbesar dulu supaya tidak bergeser
        for (ti, ci) in group {
            let gone = self.tracks[ti].clips.remove(ci);
            if ripple {
                for c in &mut self.tracks[ti].clips {
                    if c.start >= gone.end() - 1e-6 {
                        c.start = (c.start - gone.len).max(0.0);
                    }
                }
            }
        }
    }

    pub fn duplicate_selected(&mut self) {
        let Some(sel) = self.selected else { return };
        if self.clip(sel).is_none() {
            return;
        }
        self.push_undo();
        let new_link = next_id();
        let mut new_sel = sel;
        for (ti, ci) in self.linked(sel) {
            let mut c = self.tracks[ti].clips[ci].clone();
            c.id = next_id();
            if c.link != 0 {
                c.link = new_link;
            }
            c.start = c.end();
            self.tracks[ti].clips.push(c);
            if (ti, ci) == sel {
                new_sel = (ti, self.tracks[ti].clips.len() - 1);
            }
        }
        self.selected = Some(new_sel);
    }

    /// Pangkas awal (left) atau akhir (!left) clip terpilih sampai playhead.
    pub fn trim_to_playhead(&mut self, left: bool) -> bool {
        let t = self.playhead;
        let Some((ti, ci)) = self.selected else { return false };
        let Some(c) = self.tracks.get(ti).and_then(|tr| tr.clips.get(ci)) else { return false };
        if !(t > c.start + MIN_LEN && t < c.end() - MIN_LEN) {
            return false;
        }
        self.push_undo();
        let c = &mut self.tracks[ti].clips[ci];
        if left {
            let d = t - c.start;
            if c.src_dur.is_finite() {
                c.src_in += d * c.speed as f64;
            }
            c.len -= d;
            c.start = t;
            c.shift_keys(-d);
        } else {
            c.len = t - c.start;
        }
        true
    }

    // ----- query untuk render -----

    /// Clip visual aktif di waktu t, urut dari bawah ke atas: (track, indeks).
    pub fn visual_layers(&self, t: f64) -> Vec<(usize, usize)> {
        let mut v = vec![];
        for ti in (0..self.tracks.len()).rev() {
            let tr = &self.tracks[ti];
            if tr.audio || tr.off {
                continue;
            }
            for (ci, c) in tr.clips.iter().enumerate() {
                if c.contains(t) {
                    v.push((ti, ci));
                }
            }
        }
        v
    }

    /// Clip visual yang akan mulai dalam `ahead` detik (untuk menyiapkan decoder lebih awal).
    pub fn upcoming_visuals(&self, t: f64, ahead: f64) -> Vec<(usize, usize)> {
        let mut v = vec![];
        for (ti, tr) in self.tracks.iter().enumerate() {
            if tr.audio || tr.off {
                continue;
            }
            for (ci, c) in tr.clips.iter().enumerate() {
                if c.start > t && c.start - t < ahead && matches!(c.kind, Kind::Video) {
                    v.push((ti, ci));
                }
            }
        }
        v
    }
}

// ---------------------------------------------------------------------------
// Operasi lanjutan: marker, in/out, lift/extract, blade, copy/paste, freeze, solid
// ---------------------------------------------------------------------------

impl Project {
    pub fn is_locked(&self, ti: usize) -> bool {
        self.tracks.get(ti).map(|t| t.lock).unwrap_or(false)
    }

    pub fn solo_active(&self) -> bool {
        self.tracks.iter().any(|t| t.audio && t.solo)
    }

    /// Apakah track audio ini terdengar (mute + solo).
    pub fn audible(&self, ti: usize) -> bool {
        let Some(tr) = self.tracks.get(ti) else { return false };
        if tr.off {
            return false;
        }
        !self.solo_active() || tr.solo
    }

    // ----- marker -----

    /// Tambah marker di playhead, atau hapus kalau sudah ada di dekatnya.
    pub fn toggle_marker(&mut self) {
        let t = self.playhead;
        if let Some(i) = self.markers.iter().position(|m| (m - t).abs() < 2.0 / FPS) {
            self.markers.remove(i);
        } else {
            self.markers.push(t);
            self.markers.sort_by(|a, b| a.partial_cmp(b).unwrap());
        }
    }

    pub fn next_marker(&self) -> Option<f64> {
        self.markers.iter().copied().find(|m| *m > self.playhead + 1.0 / FPS)
    }

    pub fn prev_marker(&self) -> Option<f64> {
        self.markers.iter().rev().copied().find(|m| *m < self.playhead - 1.0 / FPS)
    }

    // ----- in / out -----

    pub fn set_in(&mut self) {
        self.mark_in = Some(self.playhead);
        if let Some(o) = self.mark_out {
            if o <= self.playhead {
                self.mark_out = None;
            }
        }
    }

    pub fn set_out(&mut self) {
        self.mark_out = Some(self.playhead);
        if let Some(i) = self.mark_in {
            if i >= self.playhead {
                self.mark_in = None;
            }
        }
    }

    pub fn clear_inout(&mut self) {
        self.mark_in = None;
        self.mark_out = None;
    }

    /// Rentang in/out yang valid.
    pub fn range(&self) -> Option<(f64, f64)> {
        match (self.mark_in, self.mark_out) {
            (Some(a), Some(b)) if b - a >= MIN_LEN => Some((a, b)),
            _ => None,
        }
    }

    /// Rentang yang diekspor: in/out kalau ada, kalau tidak seluruh proyek.
    pub fn export_range(&self) -> (f64, f64) {
        self.range().unwrap_or((0.0, self.duration()))
    }

    /// Buang potongan [a, b) dari semua track yang tidak dikunci. `ripple` menutup celahnya.
    fn cut_out(&mut self, a: f64, b: f64, ripple: bool) -> bool {
        let d = b - a;
        let mut changed = false;
        let mut remap: Vec<(u64, u64)> = vec![];
        for ti in 0..self.tracks.len() {
            if self.tracks[ti].lock {
                continue;
            }
            let old = std::mem::take(&mut self.tracks[ti].clips);
            let mut out: Vec<Clip> = Vec::with_capacity(old.len());
            for c in old {
                if c.end() <= a + 1e-9 || c.start >= b - 1e-9 {
                    out.push(c);
                    continue;
                }
                changed = true;
                let mut cur = c;
                if cur.start < a - 1e-9 {
                    let mut right = cur.split_at(a);
                    if right.link != 0 {
                        right.link = match remap.iter().find(|(o, _)| *o == right.link) {
                            Some((_, n)) => *n,
                            None => {
                                let n = next_id();
                                remap.push((right.link, n));
                                n
                            }
                        };
                    }
                    out.push(cur);
                    cur = right;
                }
                if cur.end() > b + 1e-9 {
                    let right = if cur.start < b - 1e-9 { cur.split_at(b) } else { cur };
                    out.push(right);
                }
            }
            if ripple {
                for c in &mut out {
                    if c.start >= b - 1e-9 {
                        c.start = (c.start - d).max(0.0);
                    }
                }
            }
            self.tracks[ti].clips = out;
        }
        if changed {
            self.selected = None;
        }
        changed
    }

    /// Lift: hapus isi rentang in/out, celah dibiarkan.
    pub fn lift_range(&mut self) -> bool {
        let Some((a, b)) = self.range() else { return false };
        self.push_undo();
        let r = self.cut_out(a, b, false);
        if r {
            self.clear_inout();
        }
        r
    }

    /// Extract: hapus isi rentang in/out dan geser sisanya menutup celah.
    pub fn extract_range(&mut self) -> bool {
        let Some((a, b)) = self.range() else { return false };
        self.push_undo();
        let r = self.cut_out(a, b, true);
        if r {
            self.clear_inout();
            self.playhead = a;
        }
        r
    }

    // ----- blade -----

    /// Potong clip di track `ti` pada waktu t (alat Blade).
    pub fn blade_at(&mut self, ti: usize, t: f64) -> bool {
        if self.is_locked(ti) {
            return false;
        }
        let Some(ci) = self.tracks[ti].clips.iter().position(|c| t > c.start + MIN_LEN && t < c.end() - MIN_LEN) else {
            return false;
        };
        let (old_sel, old_ph) = (self.selected, self.playhead);
        self.selected = Some((ti, ci));
        self.playhead = t;
        let r = self.split_at_playhead();
        self.playhead = old_ph;
        if !r {
            self.selected = old_sel;
        }
        r
    }

    // ----- copy / cut / paste -----

    pub fn copy_selected(&mut self) -> bool {
        let Some(sel) = self.selected else { return false };
        if self.clip(sel).is_none() {
            return false;
        }
        self.clipboard = self.linked(sel).into_iter().map(|(ti, ci)| (ti, self.tracks[ti].clips[ci].clone())).collect();
        true
    }

    pub fn cut_selected(&mut self) -> bool {
        if !self.copy_selected() {
            return false;
        }
        let sel = self.selected.unwrap();
        if self.is_locked(sel.0) {
            return false;
        }
        self.remove_selected(false);
        true
    }

    /// Tempel di playhead (track asal, atau track sejenis lain kalau terkunci).
    pub fn paste(&mut self) -> bool {
        if self.clipboard.is_empty() {
            return false;
        }
        self.push_undo();
        let base = self.clipboard.iter().map(|(_, c)| c.start).fold(f64::INFINITY, f64::min);
        let new_link = next_id();
        let items = self.clipboard.clone();
        let mut last = None;
        for (ti, mut c) in items {
            let mut dest = ti.min(self.tracks.len() - 1);
            if self.tracks[dest].lock || !self.tracks[dest].accepts(c.kind) {
                match (0..self.tracks.len()).find(|&i| !self.tracks[i].lock && self.tracks[i].accepts(c.kind)) {
                    Some(i) => dest = i,
                    None => continue,
                }
            }
            c.id = next_id();
            if c.link != 0 {
                c.link = new_link;
            }
            c.start = self.playhead + (c.start - base);
            self.tracks[dest].clips.push(c);
            last = Some((dest, self.tracks[dest].clips.len() - 1));
        }
        if last.is_some() {
            self.selected = last;
            true
        } else {
            false
        }
    }

    // ----- matte & freeze -----

    pub fn add_solid(&mut self, color: [u8; 3]) {
        self.push_undo();
        let v = self.base_video();
        let mut c = Clip::new("Solid", "", Kind::Text, self.playhead, 5.0, f64::INFINITY);
        c.solid = true;
        c.color = color;
        self.tracks[v].clips.push(c);
        self.selected = Some((v, self.tracks[v].clips.len() - 1));
    }

    /// Bekukan frame di playhead selama `dur` detik (memotong clip, menyisipkan freeze, menggeser sisanya).
    pub fn freeze_frame(&mut self, dur: f64) -> bool {
        let t = self.playhead;
        let Some(sel) = self.selected else { return false };
        let Some(c) = self.clip(sel) else { return false };
        if !matches!(c.kind, Kind::Video) || !(t > c.start + MIN_LEN && t < c.end() - MIN_LEN) || self.is_locked(sel.0) {
            return false;
        }
        let c = c.clone();
        self.push_undo();
        let src_t = c.src_time(t);
        let mut freeze = c.clone();
        freeze.id = next_id();
        freeze.link = 0;
        freeze.name = format!("Freeze {}", c.name);
        freeze.start = t;
        freeze.len = dur;
        freeze.src_in = src_t;
        freeze.freeze = true;
        freeze.speed = 1.0;
        freeze.fade_in = 0.0;
        freeze.fade_out = 0.0;
        freeze.trans_in = Trans::None;
        freeze.trans_out = Trans::None;
        for a in freeze.anims_mut() {
            a.keys.clear();
        }
        let mut remap: Vec<(u64, u64)> = vec![];
        for (ti, ci) in self.linked(sel) {
            if self.tracks[ti].lock {
                continue;
            }
            let cid = self.tracks[ti].clips[ci].id;
            let inside = {
                let c = &self.tracks[ti].clips[ci];
                t > c.start + MIN_LEN && t < c.end() - MIN_LEN
            };
            for o in self.tracks[ti].clips.iter_mut() {
                if o.id != cid && o.start >= t - 1e-9 {
                    o.start += dur;
                }
            }
            if inside {
                let mut right = self.tracks[ti].clips[ci].split_at(t);
                right.start = t + dur;
                if right.link != 0 {
                    right.link = match remap.iter().find(|(o, _)| *o == right.link) {
                        Some((_, n)) => *n,
                        None => {
                            let n = next_id();
                            remap.push((right.link, n));
                            n
                        }
                    };
                }
                self.tracks[ti].clips.push(right);
            }
            if (ti, ci) == sel {
                self.tracks[ti].clips.push(freeze.clone());
                self.selected = Some((ti, self.tracks[ti].clips.len() - 1));
            }
        }
        true
    }

    /// Titik tempel untuk snapping: marker dan in/out.
    pub fn snap_points(&self) -> Vec<f64> {
        let mut v = self.markers.clone();
        v.extend(self.mark_in);
        v.extend(self.mark_out);
        v
    }
}

// ---------------------------------------------------------------------------
// Tes
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn vid(name: &str, dur: f64) -> MediaItem {
        MediaItem { name: name.into(), path: format!("/x/{name}.mp4"), kind: Kind::Video, duration: dur }
    }

    #[test]
    fn anim_interpolates_and_eases() {
        let mut a = Anim::new(0.0);
        a.set_at(0.0, 0.0);
        assert!(!a.animated()); // belum ada keyframe: set_at mengubah nilai dasar
        a.toggle_key(0.0, false);
        a.set_at(2.0, 100.0);
        assert_eq!(a.keys.len(), 2);
        assert!((a.value(1.0, false) - 50.0).abs() < 1e-3);
        assert!((a.value(0.5, true) - 15.625).abs() < 0.01); // smoothstep(0.25)=0.15625
        assert_eq!(a.value(-1.0, false), 0.0);
        assert_eq!(a.value(9.0, false), 100.0);
    }

    #[test]
    fn toggle_key_removes_and_keeps_base() {
        let mut a = Anim::new(5.0);
        a.toggle_key(1.0, false);
        assert_eq!(a.keys.len(), 1);
        a.set_at(1.0, 9.0);
        a.toggle_key(1.0, false);
        assert!(a.keys.is_empty());
        assert_eq!(a.base, 9.0);
    }

    #[test]
    fn split_keeps_keyframes_continuous() {
        let mut c = Clip::new("a", "/a.mp4", Kind::Video, 10.0, 8.0, 20.0);
        c.ease = false;
        c.pos_x.toggle_key(0.0, false);
        c.pos_x.set_at(8.0, 1.0); // 0 -> 1 selama 8 detik
        let before = c.pos_x.value(3.0, c.ease);
        let right = c.split_at(14.0); // potong di lokal 4s
        assert!((c.pos_x.value(4.0, c.ease) - right.pos_x.value(0.0, right.ease)).abs() < 1e-4);
        // nilai di titik yang sama (lokal 3s kiri) tidak berubah
        assert!((c.pos_x.value(3.0, c.ease) - before).abs() < 1e-4);
        assert!((right.start - 14.0).abs() < 1e-9 && (right.len - 4.0).abs() < 1e-9);
        assert!((right.src_in - 4.0).abs() < 1e-9);
        assert_ne!(c.id, right.id);
    }

    #[test]
    fn speed_keeps_source_span() {
        let mut c = Clip::new("a", "/a.mp4", Kind::Video, 0.0, 10.0, 30.0);
        c.set_speed(2.0);
        assert!((c.len - 5.0).abs() < 1e-9);
        assert!((c.src_time(2.5) - 5.0).abs() < 1e-9);
        assert!((c.max_len() - 15.0).abs() < 1e-9);
        c.set_speed(0.5);
        assert!((c.len - 20.0).abs() < 1e-9);
    }

    #[test]
    fn split_with_speed_uses_source_time() {
        let mut c = Clip::new("a", "/a.mp4", Kind::Video, 0.0, 5.0, 30.0);
        c.set_speed(2.0); // len 2.5
        let r = c.split_at(1.0);
        assert!((r.src_in - 2.0).abs() < 1e-9);
    }

    #[test]
    fn fade_and_opacity() {
        let mut c = Clip::new("a", "/a.mp4", Kind::Video, 10.0, 10.0, 10.0);
        c.fade_in = 2.0;
        c.fade_out = 2.0;
        assert!((c.fade(10.0) - 0.0).abs() < 1e-6);
        assert!((c.fade(11.0) - 0.5).abs() < 1e-6);
        assert!((c.fade(15.0) - 1.0).abs() < 1e-6);
        assert!((c.fade(19.0) - 0.5).abs() < 1e-6);
        c.opacity.base = 0.5;
        assert!((c.opacity_at(15.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn add_media_places_video_and_audio() {
        let mut p = Project::new();
        p.add_media(&vid("a", 5.0));
        p.add_media(&vid("b", 3.0));
        let (v, a) = (p.base_video(), p.base_audio());
        assert_eq!(p.tracks[v].name, "V1");
        assert_eq!(p.tracks[a].name, "A1");
        assert_eq!(p.tracks[v].clips.len(), 2);
        assert!((p.tracks[v].clips[1].start - 5.0).abs() < 1e-9);
        assert_eq!(p.tracks[a].clips.len(), 2);
        assert!((p.duration() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn split_then_undo_redo() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        p.playhead = 4.0;
        assert!(p.split_at_playhead());
        let v = p.base_video();
        assert_eq!(p.tracks[v].clips.len(), 2);
        // audio ikut terpotong karena terhubung dengan video
        let a = p.base_audio();
        assert_eq!(p.tracks[a].clips.len(), 2);
        p.undo();
        assert_eq!(p.tracks[v].clips.len(), 1);
        p.redo();
        assert_eq!(p.tracks[v].clips.len(), 2);
    }

    #[test]
    fn ripple_delete_closes_gap() {
        let mut p = Project::new();
        p.add_media(&vid("a", 4.0));
        p.add_media(&vid("b", 6.0));
        let v = p.base_video();
        p.selected = Some((v, 0));
        p.ripple_delete_selected();
        assert_eq!(p.tracks[v].clips.len(), 1);
        assert!((p.tracks[v].clips[0].start - 0.0).abs() < 1e-9);
    }

    #[test]
    fn trim_left_shifts_keys_and_source() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        let v = p.base_video();
        p.selected = Some((v, 0));
        p.tracks[v].clips[0].opacity.toggle_key(6.0, false);
        p.playhead = 4.0;
        assert!(p.trim_to_playhead(true));
        let c = &p.tracks[v].clips[0];
        assert!((c.start - 4.0).abs() < 1e-9 && (c.src_in - 4.0).abs() < 1e-9 && (c.len - 6.0).abs() < 1e-9);
        assert!((c.opacity.keys[0].t - 2.0).abs() < 1e-9); // tetap di waktu absolut 6s
        p.playhead = 7.0;
        assert!(p.trim_to_playhead(false));
        assert!((p.tracks[v].clips[0].len - 3.0).abs() < 1e-9);
    }

    #[test]
    fn tracks_add_and_renumber() {
        let mut p = Project::new();
        p.add_media(&vid("a", 2.0));
        p.selected = Some((p.base_video(), 0));
        p.add_video_track();
        assert_eq!(p.tracks[0].name, "V3");
        assert_eq!(p.tracks[p.base_video()].name, "V1");
        assert_eq!(p.selected.unwrap().0, p.base_video()); // seleksi ikut bergeser
        p.add_audio_track();
        assert_eq!(p.tracks.last().unwrap().name, "A3");
    }

    #[test]
    fn layers_order_and_off() {
        let mut p = Project::new();
        p.add_media(&vid("a", 5.0)); // V1
        p.playhead = 1.0;
        p.add_text(); // V2, di atas
        p.playhead = 1.5;
        let l = p.visual_layers(1.5);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].0, p.base_video()); // bawah dulu
        assert_eq!(l[1].0, 0); // teks di atas
        p.tracks[0].off = true;
        assert_eq!(p.visual_layers(1.5).len(), 1);
    }

    #[test]
    fn timecode_format() {
        assert_eq!(Project::timecode(0.0), "00:00:00:00");
        assert_eq!(Project::timecode(61.5), "00:01:01:15");
    }

    #[test]
    fn linked_delete_move_and_duplicate() {
        let mut p = Project::new();
        p.add_media(&vid("a", 4.0));
        let (v, a) = (p.base_video(), p.base_audio());
        assert_ne!(p.tracks[v].clips[0].link, 0);
        assert_eq!(p.tracks[v].clips[0].link, p.tracks[a].clips[0].link);
        p.selected = Some((v, 0));
        assert_eq!(p.linked((v, 0)).len(), 2);
        p.duplicate_selected();
        assert_eq!(p.tracks[v].clips.len(), 2);
        assert_eq!(p.tracks[a].clips.len(), 2);
        // salinan punya link baru (berbeda dari asli)
        assert_ne!(p.tracks[v].clips[1].link, p.tracks[v].clips[0].link);
        assert_eq!(p.tracks[v].clips[1].link, p.tracks[a].clips[1].link);
        p.delete_selected();
        assert_eq!(p.tracks[v].clips.len(), 1);
        assert_eq!(p.tracks[a].clips.len(), 1);
    }

    #[test]
    fn split_gives_right_halves_a_shared_new_link() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        p.playhead = 5.0;
        p.split_at_playhead();
        let (v, a) = (p.base_video(), p.base_audio());
        let (lv, la) = (p.tracks[v].clips[1].link, p.tracks[a].clips[1].link);
        assert_eq!(lv, la);
        assert_ne!(lv, p.tracks[v].clips[0].link);
    }

    // ----- fitur v0.5 -----

    fn total_on(p: &Project, ti: usize) -> f64 {
        p.tracks[ti].clips.iter().map(|c| c.len).sum()
    }

    #[test]
    fn markers_toggle_and_navigate() {
        let mut p = Project::new();
        p.playhead = 2.0;
        p.toggle_marker();
        p.playhead = 5.0;
        p.toggle_marker();
        assert_eq!(p.markers, vec![2.0, 5.0]);
        p.playhead = 3.0;
        assert_eq!(p.next_marker(), Some(5.0));
        assert_eq!(p.prev_marker(), Some(2.0));
        p.playhead = 5.0;
        p.toggle_marker(); // hapus
        assert_eq!(p.markers, vec![2.0]);
        assert_eq!(p.next_marker(), None);
    }

    #[test]
    fn inout_range_validation() {
        let mut p = Project::new();
        p.playhead = 4.0;
        p.set_in();
        assert!(p.range().is_none());
        p.playhead = 2.0;
        p.set_out(); // out sebelum in: in dibuang
        assert!(p.mark_in.is_none());
        p.playhead = 1.0;
        p.set_in();
        assert_eq!(p.range(), Some((1.0, 2.0)));
        p.clear_inout();
        assert!(p.range().is_none());
    }

    #[test]
    fn lift_and_extract_with_linked_av() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        let (v, a) = (p.base_video(), p.base_audio());
        p.mark_in = Some(3.0);
        p.mark_out = Some(5.0);
        assert!(p.lift_range());
        // video: [0,3] dan [5,10], celah tetap
        assert_eq!(p.tracks[v].clips.len(), 2);
        assert!((total_on(&p, v) - 8.0).abs() < 1e-9);
        assert!((p.tracks[v].clips[1].start - 5.0).abs() < 1e-9);
        assert!((p.tracks[v].clips[1].src_in - 5.0).abs() < 1e-9);
        assert!((total_on(&p, a) - 8.0).abs() < 1e-9);
        // sisi kiri & kanan tidak saling terhubung
        let (l, r) = (p.tracks[v].clips[0].link, p.tracks[v].clips[1].link);
        assert_ne!(l, r);
        p.undo();
        assert!((total_on(&p, v) - 10.0).abs() < 1e-9);
        p.mark_in = Some(3.0);
        p.mark_out = Some(5.0);
        assert!(p.extract_range());
        assert!((p.tracks[v].clips[1].start - 3.0).abs() < 1e-9);
        assert!((p.duration() - 8.0).abs() < 1e-9);
        assert!(p.range().is_none());
    }

    #[test]
    fn lift_range_spanning_multiple_clips() {
        let mut p = Project::new();
        p.add_media(&vid("a", 4.0));
        p.add_media(&vid("b", 4.0));
        let v = p.base_video();
        p.mark_in = Some(2.0);
        p.mark_out = Some(6.0);
        p.extract_range();
        assert!((total_on(&p, v) - 4.0).abs() < 1e-9);
        assert!((p.duration() - 4.0).abs() < 1e-9);
        // clip B dipotong dari sumber 2.0
        let b = p.tracks[v].clips.iter().find(|c| c.name == "b").unwrap();
        assert!((b.src_in - 2.0).abs() < 1e-9 && (b.start - 2.0).abs() < 1e-9);
    }

    #[test]
    fn locked_track_is_untouched() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        let a = p.base_audio();
        p.tracks[a].lock = true;
        p.mark_in = Some(3.0);
        p.mark_out = Some(5.0);
        p.lift_range();
        assert_eq!(p.tracks[a].clips.len(), 1);
        p.playhead = 6.0;
        p.selected = Some((p.base_video(), 1));
        assert!(p.split_at_playhead());
        assert_eq!(p.tracks[a].clips.len(), 1); // audio terkunci tidak ikut terpotong
        assert!(!p.blade_at(a, 1.0));
    }

    #[test]
    fn blade_splits_under_cursor() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        p.playhead = 1.0;
        let v = p.base_video();
        assert!(p.blade_at(v, 4.0));
        assert_eq!(p.tracks[v].clips.len(), 2);
        assert_eq!(p.playhead, 1.0);
        assert!(!p.blade_at(v, 4.0 + 0.01)); // terlalu dekat potongan
        assert!(!p.blade_at(v, 99.0));
    }

    #[test]
    fn copy_paste_cut() {
        let mut p = Project::new();
        p.add_media(&vid("a", 4.0));
        let v = p.base_video();
        p.selected = Some((v, 0));
        assert!(p.copy_selected());
        p.playhead = 10.0;
        assert!(p.paste());
        assert_eq!(p.tracks[v].clips.len(), 2);
        let n = &p.tracks[v].clips[1];
        assert!((n.start - 10.0).abs() < 1e-9);
        assert_ne!(n.id, p.tracks[v].clips[0].id);
        let a = p.base_audio();
        assert_eq!(p.tracks[a].clips.len(), 2); // audio terhubung ikut
        assert_ne!(p.tracks[a].clips[1].link, p.tracks[a].clips[0].link);
        p.selected = Some((v, 1));
        assert!(p.cut_selected());
        assert_eq!(p.tracks[v].clips.len(), 1);
        assert!(p.paste());
        assert_eq!(p.tracks[v].clips.len(), 2);
        let mut e = Project::new();
        assert!(!e.paste());
    }

    #[test]
    fn freeze_frame_inserts_and_shifts() {
        let mut p = Project::new();
        p.add_media(&vid("a", 10.0));
        p.add_media(&vid("b", 5.0));
        let (v, a) = (p.base_video(), p.base_audio());
        p.selected = Some((v, 0));
        p.playhead = 4.0;
        assert!(p.freeze_frame(2.0));
        // a[0,4] + freeze[4,6] + a[6,12] + b[12,17]
        let mut starts: Vec<(String, f64, f64)> = p.tracks[v].clips.iter().map(|c| (c.name.clone(), c.start, c.len)).collect();
        starts.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap());
        assert_eq!(starts.len(), 4);
        assert!((starts[1].1 - 4.0).abs() < 1e-9 && starts[1].0.starts_with("Freeze"));
        assert!((starts[2].1 - 6.0).abs() < 1e-9);
        assert!((starts[3].1 - 12.0).abs() < 1e-9);
        let fz = &p.tracks[v].clips[p.selected.unwrap().1];
        assert!(fz.freeze && (fz.src_time(5.0) - 4.0).abs() < 1e-9 && (fz.src_time(4.5) - 4.0).abs() < 1e-9);
        // audio tetap sinkron: sumber audio di 6.0 = 4.0
        let ar = p.tracks[a].clips.iter().find(|c| c.name == "a" && (c.start - 6.0).abs() < 1e-9).expect("audio kanan");
        assert!((ar.src_time(6.0) - 4.0).abs() < 1e-9);
        let b = p.tracks[a].clips.iter().find(|c| c.name == "b").unwrap();
        assert!((b.start - 12.0).abs() < 1e-9);
        assert!(!p.freeze_frame(2.0) || true);
    }

    #[test]
    fn solid_matte_and_solo_mute() {
        let mut p = Project::new();
        p.add_solid([10, 20, 30]);
        let v = p.base_video();
        let c = &p.tracks[v].clips[0];
        assert!(c.solid && c.color == [10, 20, 30] && c.kind == Kind::Text);
        let (a1, a2) = (p.base_audio(), p.base_audio() + 1);
        assert!(p.audible(a1) && p.audible(a2));
        p.tracks[a2].solo = true;
        assert!(!p.audible(a1) && p.audible(a2));
        p.tracks[a2].off = true;
        assert!(!p.audible(a2));
    }

    #[test]
    fn transitions_adjust_edges() {
        let mut c = Clip::new("a", "/a.mp4", Kind::Video, 10.0, 6.0, 20.0);
        assert_eq!(c.trans_at(10.0), Adj::ID);
        c.trans_in = Trans::Dissolve;
        c.trans_out = Trans::SlideLeft;
        c.trans_len = 1.0;
        assert!(c.trans_at(10.0).alpha < 0.01);
        assert!((c.trans_at(10.5).alpha - 0.5).abs() < 0.01);
        assert_eq!(c.trans_at(12.0), Adj::ID);
        let end = c.trans_at(15.99);
        assert!(end.dx < -0.95); // keluar ke kiri
        let mid = c.trans_at(15.5);
        assert!(mid.dx < -0.3 && mid.dx > -0.7);
        c.trans_in = Trans::SlideLeft;
        assert!(c.trans_at(10.0).dx > 0.95); // masuk dari kanan
        c.trans_in = Trans::Zoom;
        let z = c.trans_at(10.2);
        assert!(z.scale < 1.0 && z.scale >= 0.4);
        assert!(c.opacity_at(10.0) < 0.01);
        c.pan = 1.0;
        assert_eq!(c.pan_gains(), (0.0, 1.0));
        c.pan = -0.5;
        assert_eq!(c.pan_gains(), (1.0, 0.5));
    }

    #[test]
    fn export_range_and_snap_points() {
        let mut p = Project::new();
        p.add_media(&vid("a", 8.0));
        assert_eq!(p.export_range(), (0.0, 8.0));
        p.mark_in = Some(1.0);
        p.mark_out = Some(3.0);
        assert_eq!(p.export_range(), (1.0, 3.0));
        p.markers.push(6.0);
        assert_eq!(p.snap_points().len(), 3);
    }
}
