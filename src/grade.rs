//! Color grading ala DaVinci/Premiere: Lift/Gamma/Gain, eksposur, suhu/tint, kurva, look,
//! plus efek spasial (blur, sharpen, vignette). Tanpa dependensi (bisa diuji di desktop).

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wheel {
    pub x: f32, // posisi puck roda warna, -1..1
    pub y: f32,
    pub l: f32, // slider master (luma), -1..1
}

impl Default for Wheel {
    fn default() -> Self {
        Wheel { x: 0.0, y: 0.0, l: 0.0 }
    }
}

impl Wheel {
    /// Offset per kanal R,G,B dari posisi puck (jumlahnya 0). R di 0°, G di 120°, B di 240°.
    pub fn rgb(&self) -> [f32; 3] {
        let dirs = [(1.0f32, 0.0f32), (-0.5, 0.866), (-0.5, -0.866)];
        let mut o = [0.0; 3];
        for (i, d) in dirs.iter().enumerate() {
            o[i] = (self.x * d.0 + self.y * d.1) * (2.0 / 3.0);
        }
        o
    }
    pub fn is_zero(&self) -> bool {
        self.x.abs() < 1e-4 && self.y.abs() < 1e-4 && self.l.abs() < 1e-4
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    None,
    Warm,
    Cool,
    TealOrange,
    Mono,
    Vintage,
    Cinema,
}

impl Look {
    pub const ALL: [Look; 7] = [Look::None, Look::Warm, Look::Cool, Look::TealOrange, Look::Mono, Look::Vintage, Look::Cinema];

    pub fn label(self) -> &'static str {
        match self {
            Look::None => "Asli",
            Look::Warm => "Hangat",
            Look::Cool => "Dingin",
            Look::TealOrange => "Teal & Orange",
            Look::Mono => "Hitam Putih",
            Look::Vintage => "Vintage",
            Look::Cinema => "Sinema",
        }
    }

    /// (pengali saturasi, tint bayangan RGB, tint highlight RGB) — tint dalam fraksi 0..1 dari 255.
    fn params(self) -> (f32, [f32; 3], [f32; 3]) {
        match self {
            Look::None => (1.0, [0.0; 3], [0.0; 3]),
            Look::Warm => (1.05, [0.02, 0.0, -0.03], [0.06, 0.02, -0.05]),
            Look::Cool => (1.0, [-0.03, 0.0, 0.05], [-0.04, 0.0, 0.07]),
            Look::TealOrange => (1.1, [-0.07, 0.02, 0.06], [0.09, 0.03, -0.07]),
            Look::Mono => (0.0, [0.0; 3], [0.0; 3]),
            Look::Vintage => (0.7, [0.06, 0.04, 0.02], [0.05, 0.03, -0.04]),
            Look::Cinema => (0.9, [-0.04, 0.0, 0.05], [0.05, 0.02, -0.04]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grade {
    pub bright: f32,   // -1..1
    pub contrast: f32, // 0..2
    pub sat: f32,      // 0..2
    pub exposure: f32, // stop, -2..2
    pub temp: f32,     // -1 dingin .. 1 hangat
    pub tint: f32,     // -1 hijau .. 1 magenta
    pub lift: Wheel,
    pub gamma: Wheel,
    pub gain: Wheel,
    pub curve: [f32; 3], // bayangan / tengah / highlight, -0.3..0.3
    pub look: Look,
    pub look_amt: f32, // 0..1
    pub blur: f32,     // 0..1
    pub sharpen: f32,  // 0..1
    pub vignette: f32, // 0..1
}

impl Default for Grade {
    fn default() -> Self {
        Grade {
            bright: 0.0,
            contrast: 1.0,
            sat: 1.0,
            exposure: 0.0,
            temp: 0.0,
            tint: 0.0,
            lift: Wheel::default(),
            gamma: Wheel::default(),
            gain: Wheel::default(),
            curve: [0.0; 3],
            look: Look::None,
            look_amt: 1.0,
            blur: 0.0,
            sharpen: 0.0,
            vignette: 0.0,
        }
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

impl Grade {
    /// Tidak ada koreksi warna sama sekali (efek spasial tidak dihitung).
    pub fn color_neutral(&self) -> bool {
        near(self.bright, 0.0)
            && near(self.contrast, 1.0)
            && near(self.sat, 1.0)
            && near(self.exposure, 0.0)
            && near(self.temp, 0.0)
            && near(self.tint, 0.0)
            && self.lift.is_zero()
            && self.gamma.is_zero()
            && self.gain.is_zero()
            && self.curve.iter().all(|c| near(*c, 0.0))
            && (self.look == Look::None || self.look_amt < 1e-3)
    }

    pub fn spatial_neutral(&self) -> bool {
        self.blur < 0.01 && self.sharpen < 0.01 && self.vignette < 0.01
    }

    pub fn is_neutral(&self) -> bool {
        self.color_neutral() && self.spatial_neutral()
    }
}

fn bump(x: f32, c: f32, w: f32) -> f32 {
    let d = (x - c) / w;
    (-d * d).exp()
}

/// LUT 1D per kanal (R,G,B): eksposur, suhu/tint, lift/gamma/gain, kontras, kecerahan, kurva.
pub fn build_lut(g: &Grade) -> [[u8; 256]; 3] {
    let mut lut = [[0u8; 256]; 3];
    let ex = 2f32.powf(g.exposure);
    let mul = [
        ex * (1.0 + 0.25 * g.temp + 0.075 * g.tint),
        ex * (1.0 - 0.15 * g.tint),
        ex * (1.0 - 0.25 * g.temp + 0.075 * g.tint),
    ];
    let (lr, gr, ar) = (g.lift.rgb(), g.gamma.rgb(), g.gain.rgb());
    for ch in 0..3 {
        let lift = lr[ch] * 0.5 + g.lift.l * 0.35;
        let gain = (1.0 + ar[ch] * 0.6 + g.gain.l * 0.6).max(0.05);
        let gam = (1.0 + gr[ch] * 0.8 + g.gamma.l * 0.8).max(0.2);
        let inv = 1.0 / gam;
        for i in 0..256 {
            let mut x = i as f32 / 255.0 * mul[ch];
            x = (x + lift * (1.0 - x.clamp(0.0, 1.0))).clamp(0.0, 1.0);
            x = (x * gain).clamp(0.0, 1.0);
            x = x.powf(inv);
            x = (x - 0.5) * g.contrast + 0.5 + g.bright;
            x += g.curve[0] * bump(x, 0.15, 0.2) + g.curve[1] * bump(x, 0.5, 0.2) + g.curve[2] * bump(x, 0.85, 0.2);
            lut[ch][i] = (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
    lut
}

fn color_pass(buf: &mut [u8], g: &Grade) {
    let lut = build_lut(g);
    let (lsat, sh, hi) = g.look.params();
    let amt = if g.look == Look::None { 0.0 } else { g.look_amt.clamp(0.0, 1.0) };
    let sat = ((g.sat.clamp(0.0, 3.0) * (1.0 + (lsat - 1.0) * amt)) * 256.0) as i32;
    let sh_i = [(sh[0] * 255.0 * amt) as i32, (sh[1] * 255.0 * amt) as i32, (sh[2] * 255.0 * amt) as i32];
    let hi_i = [(hi[0] * 255.0 * amt) as i32, (hi[1] * 255.0 * amt) as i32, (hi[2] * 255.0 * amt) as i32];
    let tinted = amt > 0.0;
    for px in buf.chunks_exact_mut(4) {
        let mut r = lut[0][px[0] as usize] as i32;
        let mut gg = lut[1][px[1] as usize] as i32;
        let mut b = lut[2][px[2] as usize] as i32;
        let l = (r * 77 + gg * 150 + b * 29) >> 8;
        r = l + (((r - l) * sat) >> 8);
        gg = l + (((gg - l) * sat) >> 8);
        b = l + (((b - l) * sat) >> 8);
        if tinted {
            let w = l;
            r += (sh_i[0] * (255 - w) + hi_i[0] * w) / 255;
            gg += (sh_i[1] * (255 - w) + hi_i[1] * w) / 255;
            b += (sh_i[2] * (255 - w) + hi_i[2] * w) / 255;
        }
        px[0] = r.clamp(0, 255) as u8;
        px[1] = gg.clamp(0, 255) as u8;
        px[2] = b.clamp(0, 255) as u8;
    }
}

fn vignette_pass(buf: &mut [u8], w: usize, h: usize, amt: f32) {
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let norm = 1.0 / (cx * cx + cy * cy).sqrt();
    for y in 0..h {
        let dy = y as f32 - cy;
        for x in 0..w {
            let dx = x as f32 - cx;
            let d = (dx * dx + dy * dy).sqrt() * norm; // 0 di tengah, 1 di sudut
            let t = ((d - 0.35) / 0.65).clamp(0.0, 1.0);
            let k = 1.0 - amt * t * t * (3.0 - 2.0 * t);
            let o = (y * w + x) * 4;
            for c in 0..3 {
                buf[o + c] = (buf[o + c] as f32 * k) as u8;
            }
        }
    }
}

/// Box blur terpisah (horizontal lalu vertikal), jari-jari r piksel.
fn box_blur(buf: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 || w < 2 || h < 2 {
        return;
    }
    let mut tmp = buf.to_vec();
    let win = (2 * r + 1) as u32;
    // horizontal: buf -> tmp
    for y in 0..h {
        for c in 0..3 {
            let at = |x: isize| -> u32 { buf[(y * w + x.clamp(0, w as isize - 1) as usize) * 4 + c] as u32 };
            let mut sum: u32 = 0;
            for k in -(r as isize)..=(r as isize) {
                sum += at(k);
            }
            for x in 0..w {
                tmp[(y * w + x) * 4 + c] = (sum / win) as u8;
                sum += at(x as isize + r as isize + 1);
                sum -= at(x as isize - r as isize);
            }
        }
    }
    // vertikal: tmp -> buf
    for x in 0..w {
        for c in 0..3 {
            let at = |y: isize| -> u32 { tmp[(y.clamp(0, h as isize - 1) as usize * w + x) * 4 + c] as u32 };
            let mut sum: u32 = 0;
            for k in -(r as isize)..=(r as isize) {
                sum += at(k);
            }
            for y in 0..h {
                buf[(y * w + x) * 4 + c] = (sum / win) as u8;
                sum += at(y as isize + r as isize + 1);
                sum -= at(y as isize - r as isize);
            }
        }
    }
}

fn sharpen_pass(buf: &mut [u8], w: usize, h: usize, amt: f32) {
    let mut soft = buf.to_vec();
    box_blur(&mut soft, w, h, 1);
    let k = amt * 1.5;
    for (p, s) in buf.chunks_exact_mut(4).zip(soft.chunks_exact(4)) {
        for c in 0..3 {
            let v = p[c] as f32 + k * (p[c] as f32 - s[c] as f32);
            p[c] = v.clamp(0.0, 255.0) as u8;
        }
    }
}

/// Terapkan seluruh grade ke buffer RGBA (w*h*4), langsung di tempat.
pub fn apply_rgba(buf: &mut [u8], w: usize, h: usize, g: &Grade) {
    if buf.len() < w * h * 4 || g.is_neutral() {
        return;
    }
    if !g.color_neutral() {
        color_pass(buf, g);
    }
    if g.blur >= 0.01 {
        box_blur(buf, w, h, ((g.blur * 8.0).round() as usize).max(1));
    }
    if g.sharpen >= 0.01 {
        sharpen_pass(buf, w, h, g.sharpen);
    }
    if g.vignette >= 0.01 {
        vignette_pass(buf, w, h, g.vignette.clamp(0.0, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 3]) -> Vec<u8> {
        let mut v = vec![255u8; w * h * 4];
        for p in v.chunks_exact_mut(4) {
            p[0] = c[0];
            p[1] = c[1];
            p[2] = c[2];
        }
        v
    }

    #[test]
    fn netral_tidak_mengubah() {
        let mut b = solid(8, 8, [120, 60, 200]);
        let o = b.clone();
        apply_rgba(&mut b, 8, 8, &Grade::default());
        assert_eq!(b, o);
    }

    #[test]
    fn roda_jumlah_nol() {
        let w = Wheel { x: 0.7, y: -0.3, l: 0.0 };
        let s: f32 = w.rgb().iter().sum();
        assert!(s.abs() < 1e-5);
        assert!(w.rgb()[0] > 0.0); // puck ke arah merah
    }

    #[test]
    fn kecerahan_dan_eksposur_menaikkan() {
        let base = build_lut(&Grade::default());
        let br = build_lut(&Grade { bright: 0.2, ..Grade::default() });
        let ex = build_lut(&Grade { exposure: 1.0, ..Grade::default() });
        assert!(br[0][100] > base[0][100]);
        assert!(ex[1][60] > base[1][60] + 30);
        assert_eq!(base[0][0], 0);
        assert_eq!(base[2][255], 255);
    }

    #[test]
    fn lift_merah_mengangkat_bayangan() {
        let g = Grade { lift: Wheel { x: 0.8, y: 0.0, l: 0.0 }, ..Grade::default() };
        let l = build_lut(&g);
        assert!(l[0][20] > l[1][20]);
        assert!(l[1][20] >= l[2][20] || l[1][20] + 3 >= l[2][20]);
        // highlight hampir tidak terpengaruh lift
        assert!((l[0][250] as i32 - 250).abs() < 12);
    }

    #[test]
    fn gain_biru_mempengaruhi_highlight() {
        let g = Grade { gain: Wheel { x: -0.4, y: -0.7, l: 0.0 }, ..Grade::default() };
        let l = build_lut(&g);
        assert!(l[2][200] > l[0][200]);
    }

    #[test]
    fn suhu_hangat_merah_lebih_tinggi() {
        let l = build_lut(&Grade { temp: 0.8, ..Grade::default() });
        assert!(l[0][128] > l[2][128]);
    }

    #[test]
    fn saturasi_nol_jadi_abu() {
        let mut b = solid(4, 4, [255, 0, 0]);
        apply_rgba(&mut b, 4, 4, &Grade { sat: 0.0, ..Grade::default() });
        assert!((b[0] as i32 - b[1] as i32).abs() <= 1 && (b[1] as i32 - b[2] as i32).abs() <= 1);
    }

    #[test]
    fn look_mono_abu_dan_hangat_beda() {
        let mut m = solid(4, 4, [200, 30, 30]);
        apply_rgba(&mut m, 4, 4, &Grade { look: Look::Mono, ..Grade::default() });
        assert!((m[0] as i32 - m[2] as i32).abs() <= 1);
        let mut w = solid(4, 4, [128, 128, 128]);
        apply_rgba(&mut w, 4, 4, &Grade { look: Look::Warm, ..Grade::default() });
        assert!(w[0] > w[2]);
        let mut t = solid(4, 4, [128, 128, 128]);
        apply_rgba(&mut t, 4, 4, &Grade { look: Look::Warm, look_amt: 0.0, ..Grade::default() });
        assert_eq!(t[0], 128);
    }

    #[test]
    fn kurva_mengangkat_bayangan() {
        let l = build_lut(&Grade { curve: [0.2, 0.0, 0.0], ..Grade::default() });
        let b = build_lut(&Grade::default());
        assert!(l[0][40] > b[0][40] + 10);
        assert!((l[0][250] as i32 - b[0][250] as i32).abs() < 6);
    }

    #[test]
    fn vignette_menggelapkan_sudut() {
        let mut b = solid(32, 32, [200, 200, 200]);
        apply_rgba(&mut b, 32, 32, &Grade { vignette: 1.0, ..Grade::default() });
        let center = b[(16 * 32 + 16) * 4];
        let corner = b[0];
        assert!(corner < center);
        assert_eq!(center, 200);
    }

    #[test]
    fn blur_meratakan_papan_catur() {
        let (w, h) = (16, 16);
        let mut b = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if (x + y) % 2 == 0 { 0 } else { 255 };
                let o = (y * w + x) * 4;
                b[o] = v;
                b[o + 1] = v;
                b[o + 2] = v;
            }
        }
        apply_rgba(&mut b, w, h, &Grade { blur: 0.5, ..Grade::default() });
        let mid = b[(8 * w + 8) * 4] as i32;
        assert!((mid - 127).abs() < 60, "mid={mid}");
        let nb = b[(8 * w + 9) * 4] as i32;
        assert!((mid - nb).abs() < 90);
    }

    #[test]
    fn sharpen_menambah_kontras_tepi() {
        let (w, h) = (16, 4);
        let mut b = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if x < 8 { 80 } else { 160 };
                let o = (y * w + x) * 4;
                b[o] = v;
                b[o + 1] = v;
                b[o + 2] = v;
            }
        }
        apply_rgba(&mut b, w, h, &Grade { sharpen: 1.0, ..Grade::default() });
        assert!(b[(1 * w + 7) * 4] < 80);
        assert!(b[(1 * w + 8) * 4] > 160);
        assert_eq!(b[(1 * w + 2) * 4], 80); // area datar tetap
    }

    #[test]
    fn buffer_terlalu_kecil_aman() {
        let mut b = vec![0u8; 8];
        apply_rgba(&mut b, 100, 100, &Grade { blur: 1.0, ..Grade::default() });
        assert_eq!(b, vec![0u8; 8]);
    }
}
