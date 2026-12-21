//! Scopes video: histogram RGB/luma dan waveform luma. Tanpa dependensi.

pub const BINS: usize = 64;

#[derive(Clone, Debug)]
pub struct Hist {
    pub r: [u32; BINS],
    pub g: [u32; BINS],
    pub b: [u32; BINS],
    pub l: [u32; BINS],
    pub max: u32,
}

pub fn histogram(rgba: &[u8]) -> Hist {
    let mut h = Hist { r: [0; BINS], g: [0; BINS], b: [0; BINS], l: [0; BINS], max: 1 };
    for p in rgba.chunks_exact(4).step_by(3) {
        let (r, g, b) = (p[0] as usize, p[1] as usize, p[2] as usize);
        let l = (r * 77 + g * 150 + b * 29) >> 8;
        h.r[r * BINS / 256] += 1;
        h.g[g * BINS / 256] += 1;
        h.b[b * BINS / 256] += 1;
        h.l[l * BINS / 256] += 1;
    }
    // abaikan bin ujung saat mencari maksimum supaya hitam/putih murni tidak mendominasi skala
    let mut m = 1;
    for i in 1..BINS - 1 {
        m = m.max(h.r[i]).max(h.g[i]).max(h.b[i]).max(h.l[i]);
    }
    h.max = m;
    h
}

/// Waveform luma: grid `cols` x `rows`, nilai = jumlah piksel; baris 0 = paling terang. Mengembalikan (grid, nilai maks).
pub fn waveform(rgba: &[u8], w: usize, h: usize, cols: usize, rows: usize) -> (Vec<u32>, u32) {
    let mut grid = vec![0u32; cols * rows];
    if w == 0 || h == 0 || cols == 0 || rows == 0 || rgba.len() < w * h * 4 {
        return (grid, 1);
    }
    let ystep = (h / 96).max(1);
    for y in (0..h).step_by(ystep) {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let l = (rgba[o] as usize * 77 + rgba[o + 1] as usize * 150 + rgba[o + 2] as usize * 29) >> 8;
            let c = x * cols / w;
            let r = (rows - 1) - l * rows / 256;
            grid[r * cols + c] += 1;
        }
    }
    let m = grid.iter().copied().max().unwrap_or(1).max(1);
    (grid, m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(n: usize, v: u8) -> Vec<u8> {
        let mut b = vec![255u8; n * 4];
        for p in b.chunks_exact_mut(4) {
            p[0] = v;
            p[1] = v;
            p[2] = v;
        }
        b
    }

    #[test]
    fn histogram_putih_di_bin_terakhir() {
        let h = histogram(&solid(300, 255));
        assert!(h.l[BINS - 1] > 0);
        assert_eq!(h.l[0], 0);
        assert!(h.max >= 1);
    }

    #[test]
    fn histogram_abu_di_tengah() {
        let h = histogram(&solid(300, 128));
        assert!(h.l[BINS / 2] > 0);
        assert_eq!(h.l[BINS - 1], 0);
    }

    #[test]
    fn waveform_putih_di_baris_atas() {
        let (g, m) = waveform(&solid(64 * 32, 255), 64, 32, 16, 8);
        assert_eq!(g[0..16].iter().sum::<u32>() > 0, true);
        assert_eq!(g[7 * 16..].iter().sum::<u32>(), 0);
        assert!(m >= 1);
    }

    #[test]
    fn waveform_hitam_di_baris_bawah_dan_aman_kosong() {
        let (g, _) = waveform(&solid(64 * 32, 0), 64, 32, 16, 8);
        assert!(g[7 * 16..].iter().sum::<u32>() > 0);
        let (e, m) = waveform(&[], 0, 0, 16, 8);
        assert_eq!(e.iter().sum::<u32>(), 0);
        assert_eq!(m, 1);
    }
}
