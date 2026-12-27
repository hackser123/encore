//! Finds things on screen: either a picture the user boxed, or a colour.
//!
//! Pictures are matched with zero-mean normalised cross-correlation. The search
//! keeps the template at a small fixed size and shrinks the *screen* by a
//! different amount per scale, then refines the best spots against the
//! full-resolution pixels.

use rayon::prelude::*;

/// A captured picture, 4 bytes per pixel in B, G, R, x order.
#[derive(Clone, Default)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![0; w * h * 4] }
    }

    pub fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 4;
        [self.px[i + 2], self.px[i + 1], self.px[i]]
    }

    pub fn crop(&self, r: Rect) -> Frame {
        let r = r.clamp_to(self.w as i32, self.h as i32);
        let mut out = Frame::new(r.w as usize, r.h as usize);
        for y in 0..out.h {
            let s = ((y + r.y as usize) * self.w + r.x as usize) * 4;
            let d = y * out.w * 4;
            out.px[d..d + out.w * 4].copy_from_slice(&self.px[s..s + out.w * 4]);
        }
        out
    }

    pub fn from_image(img: &image::DynamicImage) -> Frame {
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let mut px = rgba.into_raw();
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        Frame { w, h, px }
    }

    pub fn to_rgba(&self) -> Vec<u8> {
        let mut v = self.px.clone();
        v.chunks_exact_mut(4).for_each(|p| {
            p.swap(0, 2);
            p[3] = 255;
        });
        v
    }

    pub fn to_png(&self) -> Vec<u8> {
        let img = image::RgbaImage::from_raw(self.w as u32, self.h as u32, self.to_rgba()).expect("frame size");
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = img.write_to(&mut out, image::ImageFormat::Png);
        out.into_inner()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = (self.x + self.w).min(o.x + o.w);
        let b = (self.y + self.h).min(o.y + o.h);
        Rect::new(x, y, (r - x).max(0), (b - y).max(0))
    }
    pub fn clamp_to(&self, w: i32, h: i32) -> Rect {
        self.intersect(&Rect::new(0, 0, w, h))
    }
    /// Grows the rectangle by `f` of its size on every side.
    pub fn grow(&self, f: f32) -> Rect {
        let dx = (self.w as f32 * f) as i32;
        let dy = (self.h as f32 * f) as i32;
        Rect::new(self.x - dx, self.y - dy, self.w + 2 * dx, self.h + 2 * dy)
    }
    fn overlaps(&self, o: &Rect) -> bool {
        let i = self.intersect(o);
        let inter = (i.w * i.h) as f32;
        inter > 0.35 * ((self.w * self.h).min(o.w * o.h)) as f32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    /// 0 to 1
    pub score: f32,
    /// Where to click, in the same coordinates as `rect`.
    pub point: (i32, i32),
}

/// Three planes of floats.
struct Planes {
    w: usize,
    h: usize,
    c: [Vec<f32>; 3],
}

/// Weights for shrinking `src` samples starting at `from` to `n` output samples.
fn axis(from: f32, len: f32, n: usize, src: usize) -> Vec<(usize, Vec<f32>)> {
    let step = len / n as f32;
    (0..n)
        .map(|i| {
            let a = from + i as f32 * step;
            // When enlarging, sample at least one source pixel wide.
            let (a, b) = if step >= 1.0 { (a, a + step) } else { (a + step / 2.0 - 0.5, a + step / 2.0 + 0.5) };
            let first = (a.floor().max(0.0) as usize).min(src - 1);
            let last = ((b.ceil() as i64 - 1).max(first as i64) as usize).min(src - 1);
            let mut w: Vec<f32> =
                (first..=last).map(|p| (b.min(p as f32 + 1.0) - a.max(p as f32)).max(0.0)).collect();
            let sum: f32 = w.iter().sum();
            if sum <= 1e-6 {
                w = vec![0.0; w.len()];
                w[0] = 1.0;
            } else {
                w.iter_mut().for_each(|v| *v /= sum);
            }
            (first, w)
        })
        .collect()
}

/// Area-averaged resize of part of a frame.
fn resample(f: &Frame, x: f32, y: f32, w: f32, h: f32, nw: usize, nh: usize, parallel: bool) -> Planes {
    let ax = axis(x, w, nw, f.w);
    let ay = axis(y, h, nh, f.h);
    let x0 = ax[0].0;
    let x1 = ax.last().map(|(s, v)| s + v.len()).unwrap_or(f.w).min(f.w);
    let row = |oy: usize| -> Vec<[f32; 3]> {
        let (sy, wy) = &ay[oy];
        let mut acc = vec![0f32; (x1 - x0) * 4];
        for (k, &wt) in wy.iter().enumerate() {
            let s = ((sy + k) * f.w + x0) * 4;
            for (a, &p) in acc.iter_mut().zip(&f.px[s..s + (x1 - x0) * 4]) {
                *a += p as f32 * wt;
            }
        }
        ax.iter()
            .map(|(sx, wx)| {
                let mut o = [0f32; 3];
                for (k, &wt) in wx.iter().enumerate() {
                    let i = (sx - x0 + k) * 4;
                    o[0] += acc[i + 2] * wt;
                    o[1] += acc[i + 1] * wt;
                    o[2] += acc[i] * wt;
                }
                o
            })
            .collect()
    };
    let rows: Vec<Vec<[f32; 3]>> =
        if parallel { (0..nh).into_par_iter().map(row).collect() } else { (0..nh).map(row).collect() };
    let mut c = [Vec::with_capacity(nw * nh), Vec::with_capacity(nw * nh), Vec::with_capacity(nw * nh)];
    for r in &rows {
        for p in r {
            for k in 0..3 {
                c[k].push(p[k]);
            }
        }
    }
    Planes { w: nw, h: nh, c }
}

/// Blends "same shape" with "same colours in the same places".
fn blend(shape: f32, joint: f32) -> f32 {
    0.5 * shape + 0.5 * joint
}

/// Stretches a raw correlation to the percentage people see: unrelated
/// scenery lands well under 70, another copy of the object above 80.
fn to_similarity(raw: f32) -> f32 {
    let r = raw.clamp(0.0, 1.0);
    r.powf(0.45)
}

/// The template at the size used for the first pass.
struct Coarse {
    w: usize,
    h: usize,
    zero_mean: [Vec<f32>; 3],
    /// Sum of squares about each channel's own mean.
    var: f32,
    mean: [f32; 3],
}

const COARSE_SIDE: f32 = 13.0;
const FINE_SIDE: f32 = 26.0;

pub struct Template {
    pub w: usize,
    pub h: usize,
    coarse: Coarse,
    fine: Planes,
    weight: Vec<f32>,
    flat: bool,
}

fn fit(w: usize, h: usize, side: f32) -> (usize, usize, f32) {
    let k = (side / w.min(h) as f32).min(1.0);
    // Long thin boxes would otherwise become expensive.
    let k = k.min(side * 3.0 / w.max(h) as f32);
    (((w as f32 * k).round() as usize).max(3), ((h as f32 * k).round() as usize).max(3), k)
}

impl Template {
    pub fn new(f: &Frame) -> Option<Template> {
        if f.w < 4 || f.h < 4 {
            return None;
        }
        let (cw, ch, _) = fit(f.w, f.h, COARSE_SIDE);
        let c = resample(f, 0.0, 0.0, f.w as f32, f.h as f32, cw, ch, false);
        let n = (cw * ch) as f32;
        let mean = [0, 1, 2].map(|k| c.c[k].iter().sum::<f32>() / n);
        let zero_mean = [0, 1, 2].map(|k| c.c[k].iter().map(|v| v - mean[k]).collect::<Vec<f32>>());
        let var = zero_mean.iter().flatten().map(|v| v * v).sum::<f32>();
        let (fw, fh, _) = fit(f.w, f.h, FINE_SIDE);
        let fine = resample(f, 0.0, 0.0, f.w as f32, f.h as f32, fw, fh, false);
        // The middle of the box is the object, the corners are usually background.
        let mut weight = Vec::with_capacity(fw * fh);
        for y in 0..fh {
            for x in 0..fw {
                let dx = (x as f32 + 0.5) / fw as f32 * 2.0 - 1.0;
                let dy = (y as f32 + 0.5) / fh as f32 * 2.0 - 1.0;
                weight.push((-(dx * dx + dy * dy) * 0.9).exp());
            }
        }
        Some(Template {
            w: f.w,
            h: f.h,
            flat: var / (n * 3.0) < 9.0,
            coarse: Coarse { w: cw, h: ch, zero_mean, var, mean },
            fine,
            weight,
        })
    }

    /// Compares the template with the frame at one exact spot.
    fn score_at(&self, f: &Frame, x: f32, y: f32, s: f32) -> f32 {
        let (w, h) = (self.w as f32 * s, self.h as f32 * s);
        if x < -0.5 || y < -0.5 || x + w > f.w as f32 + 0.5 || y + h > f.h as f32 + 0.5 {
            return -1.0;
        }
        let p = resample(f, x, y, w, h, self.fine.w, self.fine.h, false);
        let sw: f32 = self.weight.iter().sum();
        let (mut mt, mut mi) = ([0f32; 3], [0f32; 3]);
        for k in 0..3 {
            for i in 0..self.weight.len() {
                mt[k] += self.weight[i] * self.fine.c[k][i];
                mi[k] += self.weight[i] * p.c[k][i];
            }
            mt[k] /= sw;
            mi[k] /= sw;
        }
        let (mut cov, mut vt, mut vi) = (0f32, 0f32, 0f32);
        for k in 0..3 {
            for i in 0..self.weight.len() {
                let a = self.fine.c[k][i] - mt[k];
                let b = p.c[k][i] - mi[k];
                cov += self.weight[i] * a * b;
                vt += self.weight[i] * a * a;
                vi += self.weight[i] * b * b;
            }
        }
        if self.flat {
            let d = (0..3).map(|k| (mt[k] - mi[k]).powi(2)).sum::<f32>().sqrt();
            let texture = (vi / (sw * 3.0)).sqrt();
            return (1.0 - (d + texture) / 60.0).max(0.0);
        }
        combine(cov, vt, vi, mt, mi, sw)
    }
}

/// `cov`, `vt`, `vi` are about each channel's own mean; adding the spread of the
/// channel means back in gives the version that also cares about hue.
fn combine(cov: f32, vt: f32, vi: f32, mt: [f32; 3], mi: [f32; 3], n: f32) -> f32 {
    let shape = cov / (vt * vi).sqrt().max(1e-3);
    let gt = (mt[0] + mt[1] + mt[2]) / 3.0;
    let gi = (mi[0] + mi[1] + mi[2]) / 3.0;
    let (mut c2, mut t2, mut i2) = (cov, vt, vi);
    for k in 0..3 {
        c2 += n * (mt[k] - gt) * (mi[k] - gi);
        t2 += n * (mt[k] - gt) * (mt[k] - gt);
        i2 += n * (mi[k] - gi) * (mi[k] - gi);
    }
    // Correlation ignores overall tint, contrast and brightness, so dull brown
    // wood can pass for bright gold. Mark those differences down; brightness the
    // least, because the same object can sit in shade.
    let tint: f32 = (0..3).map(|k| (mt[k] / gt.max(8.0) - mi[k] / gi.max(8.0)).powi(2)).sum();
    let contrast = 0.5 * ((vi + n) / (vt + n)).ln();
    let bright = ((gi + 8.0) / (gt + 8.0)).ln();
    let off = tint / 0.36 + (contrast / 0.7).powi(2) + (bright / 1.0).powi(2);
    blend(shape, c2 / (t2 * i2).sqrt().max(1e-3)) / (1.0 + off)
}

pub const ALL_SIZES: &[f32] = &[0.5, 0.57, 0.65, 0.74, 0.84, 0.92, 1.0, 1.09, 1.2, 1.36, 1.55, 1.77, 2.0];
pub const SAME_SIZE: &[f32] = &[1.0];
pub const NEAR_SIZES: &[f32] = &[0.86, 0.93, 1.0, 1.08, 1.17];

/// Finds every copy of `t`, best first. `min` is 0 to 1.
pub fn find_image(f: &Frame, t: &Template, scales: &[f32], min: f32, limit: usize) -> Vec<Hit> {
    let multi = scales.len() > 1;
    let mut spots: Vec<(f32, f32, f32, f32)> = scales.par_iter().flat_map_iter(|&s| coarse_pass(f, t, s)).collect();
    spots.sort_by(|a, b| b.3.total_cmp(&a.3));

    let to_rect = |x: f32, y: f32, s: f32| {
        Rect::new(x.round() as i32, y.round() as i32, (t.w as f32 * s).round() as i32, (t.h as f32 * s).round() as i32)
    };
    // Keep a few candidates per place: the best size is not certain yet.
    let mut keep: Vec<(f32, f32, f32, f32)> = Vec::new();
    for c in spots {
        let r = to_rect(c.0, c.1, c.2);
        let (cx, cy) = r.center();
        let near = keep
            .iter()
            .filter(|k| {
                let q = to_rect(k.0, k.1, k.2);
                let (qx, qy) = q.center();
                (qx - cx).abs() < q.w.min(r.w) / 3 && (qy - cy).abs() < q.h.min(r.h) / 3
            })
            .count();
        if near < 2 {
            keep.push(c);
        }
        if keep.len() >= 72 {
            break;
        }
    }

    let mut hits: Vec<Hit> = keep
        .par_iter()
        .filter_map(|&(x, y, s, _)| {
            let (mut x, mut y, mut s) = (x, y, s);
            let mut best = t.score_at(f, x, y, s);
            for step in [0.08f32, 0.04, 0.02] {
                for _ in 0..3 {
                    let before = best;
                    let (dx, dy) = ((t.w as f32 * s * step).max(0.5), (t.h as f32 * s * step).max(0.5));
                    let (ox, oy, os) = (x, y, s);
                    let mut tries = vec![(ox - dx, oy, os), (ox + dx, oy, os), (ox, oy - dy, os), (ox, oy + dy, os)];
                    if multi {
                        for ns in [os * (1.0 - step), os * (1.0 + step)] {
                            let (gx, gy) = (t.w as f32 * (os - ns) / 2.0, t.h as f32 * (os - ns) / 2.0);
                            tries.push((ox + gx, oy + gy, ns));
                        }
                    }
                    for (tx, ty, ts) in tries {
                        let v = t.score_at(f, tx, ty, ts);
                        if v > best {
                            (best, x, y, s) = (v, tx, ty, ts);
                        }
                    }
                    if best <= before + 1e-4 {
                        break;
                    }
                }
            }
            let score = if t.flat { best } else { to_similarity(best) };
            (score >= min).then(|| {
                let rect = to_rect(x, y, s);
                Hit { rect, score, point: rect.center() }
            })
        })
        .collect();
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut out: Vec<Hit> = Vec::new();
    for h in hits {
        if out.iter().all(|o| !o.rect.overlaps(&h.rect)) {
            out.push(h);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Scores every position for one size and returns the local peaks as
/// `(x, y, scale, score)` in frame pixels.
fn coarse_pass(f: &Frame, t: &Template, s: f32) -> Vec<(f32, f32, f32, f32)> {
    let c = &t.coarse;
    // How much the screen shrinks so that the object becomes coarse-template sized.
    let kx = c.w as f32 / (t.w as f32 * s);
    let ky = c.h as f32 / (t.h as f32 * s);
    let (nw, nh) = ((f.w as f32 * kx) as usize, (f.h as f32 * ky) as usize);
    if nw < c.w || nh < c.h {
        return Vec::new();
    }
    let img = resample(f, 0.0, 0.0, nw as f32 / kx, nh as f32 / ky, nw, nh, true);

    // Running sums give each window's mean and variance in constant time.
    let stride = nw + 1;
    let sums: Vec<(Vec<f64>, Vec<f64>)> = (0..3usize)
        .into_par_iter()
        .map(|k| {
            let (mut a, mut b) = (vec![0f64; stride * (nh + 1)], vec![0f64; stride * (nh + 1)]);
            for y in 0..nh {
                let (mut ra, mut rb) = (0f64, 0f64);
                for x in 0..nw {
                    let v = img.c[k][y * nw + x] as f64;
                    ra += v;
                    rb += v * v;
                    a[(y + 1) * stride + x + 1] = a[y * stride + x + 1] + ra;
                    b[(y + 1) * stride + x + 1] = b[y * stride + x + 1] + rb;
                }
            }
            (a, b)
        })
        .collect();
    let n = (c.w * c.h) as f32;
    let (pw, ph) = (nw - c.w + 1, nh - c.h + 1);
    let score: Vec<f32> = (0..ph)
        .into_par_iter()
        .flat_map_iter(|y| {
            let (img, sums) = (&img, &sums);
            (0..pw).map(move |x| {
                let win = |v: &Vec<f64>| {
                    (v[(y + c.h) * stride + x + c.w] - v[y * stride + x + c.w] - v[(y + c.h) * stride + x]
                        + v[y * stride + x]) as f32
                };
                let mut mi = [0f32; 3];
                let mut vi = 0f32;
                for k in 0..3 {
                    let m = win(&sums[k].0) / n;
                    vi += (win(&sums[k].1) - m * m * n).max(0.0);
                    mi[k] = m;
                }
                if t.flat {
                    let d = (0..3).map(|k| (c.mean[k] - mi[k]).powi(2)).sum::<f32>().sqrt();
                    return (1.0 - (d + (vi / (n * 3.0)).sqrt()) / 60.0).max(0.0);
                }
                if vi / (n * 3.0) < 4.0 {
                    return 0.0;
                }
                let mut cov = 0f32;
                for k in 0..3 {
                    for ty in 0..c.h {
                        let a = &c.zero_mean[k][ty * c.w..(ty + 1) * c.w];
                        let b = &img.c[k][(y + ty) * nw + x..(y + ty) * nw + x + c.w];
                        cov += dot(a, b);
                    }
                }
                combine(cov, c.var, vi, c.mean, mi, n)
            })
        })
        .collect();

    let mut peaks = Vec::new();
    for y in 0..ph {
        for x in 0..pw {
            let v = score[y * pw + x];
            if v < 0.3 {
                continue;
            }
            let top = (y.saturating_sub(1)..(y + 2).min(ph))
                .all(|yy| (x.saturating_sub(1)..(x + 2).min(pw)).all(|xx| score[yy * pw + xx] <= v));
            if top {
                peaks.push((x as f32 / kx, y as f32 / ky, s, v));
            }
        }
    }
    peaks.sort_by(|a, b| b.3.total_cmp(&a.3));
    peaks.truncate(60);
    peaks
}

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0f32; 8];
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let tail: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in ca.zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + tail
}

/// Finds patches of a colour, biggest first. `min` is 0 to 1, where 1 only
/// accepts the exact colour.
pub fn find_color(f: &Frame, rgb: [u8; 3], min: f32, min_size: i32, limit: usize) -> Vec<Hit> {
    if f.w == 0 || f.h == 0 {
        return Vec::new();
    }
    // Big searches look at every second pixel; small patches still show up.
    let step = if min_size >= 8 { 2 } else { 1 };
    let (gw, gh) = (f.w.div_ceil(step), f.h.div_ceil(step));
    let max_d = (1.0 - min) * 255.0;
    let near: Vec<f32> = (0..gh)
        .into_par_iter()
        .flat_map_iter(|gy| {
            (0..gw).map(move |gx| {
                let c = f.rgb(gx * step, gy * step);
                let d = (0..3).map(|k| (c[k] as f32 - rgb[k] as f32).powi(2)).sum::<f32>().sqrt() / 1.732;
                if d <= max_d { 1.0 - d / 255.0 } else { -1.0 }
            })
        })
        .collect();
    let mut seen = vec![false; gw * gh];
    let mut found: Vec<(usize, Hit)> = Vec::new();
    let mut stack = Vec::new();
    for start in 0..gw * gh {
        if seen[start] || near[start] < 0.0 {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (gw, gh, 0, 0);
        let (mut n, mut sum) = (0usize, 0f32);
        let mut cells = Vec::new();
        while let Some(i) = stack.pop() {
            let (x, y) = (i % gw, i / gw);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            n += 1;
            sum += near[i];
            cells.push(i);
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < gw && ny < gh {
                    let j = ny * gw + nx;
                    if !seen[j] && near[j] >= 0.0 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let rect = Rect::new(
            (x0 * step) as i32,
            (y0 * step) as i32,
            ((x1 - x0 + 1) * step) as i32,
            ((y1 - y0 + 1) * step) as i32,
        );
        if rect.w < min_size || rect.h < min_size || n * step * step < (min_size * min_size / 3) as usize {
            continue;
        }
        // Click a pixel that really has the colour, as close to the middle as possible.
        let (cx, cy) = rect.center();
        let point = cells
            .iter()
            .map(|&i| ((i % gw * step) as i32, (i / gw * step) as i32))
            .min_by_key(|(x, y)| (x - cx).pow(2) + (y - cy).pow(2))
            .unwrap_or((cx, cy));
        found.push((n, Hit { rect, score: sum / n as f32, point }));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().take(limit).map(|(_, h)| h).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noisy grey ground with coloured, shaded "rocks" of different sizes.
    fn scene(rocks: &[(i32, i32, i32)]) -> Frame {
        let mut f = Frame::new(640, 400);
        let mut seed = 7u32;
        for p in f.px.chunks_exact_mut(4) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let v = 90 + (seed >> 28) as u8;
            p.copy_from_slice(&[v, v, v + 8, 255]);
        }
        for &(cx, cy, r) in rocks {
            for y in -r..=r {
                for x in -r..=r {
                    let (u, v) = (x as f32 / r as f32, y as f32 / r as f32);
                    if u.abs() + v.abs() > 1.0 {
                        continue;
                    }
                    let c: [u8; 3] = if u + v * 0.4 < -0.1 { [20, 120, 220] } else if v < 0.1 { [40, 190, 250] } else { [10, 150, 235] };
                    let i = ((cy + y) as usize * f.w + (cx + x) as usize) * 4;
                    f.px[i..i + 3].copy_from_slice(&c);
                }
            }
        }
        f
    }

    #[test]
    fn finds_other_sizes() {
        let rocks = [(120, 100, 30), (320, 200, 42), (520, 90, 21), (150, 300, 50)];
        let f = scene(&rocks);
        let t = Template::new(&f.crop(Rect::new(90, 70, 60, 60))).unwrap();
        let hits = find_image(&f, &t, ALL_SIZES, 0.8, 20);
        assert_eq!(hits.len(), 4, "{hits:?}");
        for (x, y, _) in rocks {
            assert!(hits.iter().any(|h| (h.point.0 - x).abs() < 6 && (h.point.1 - y).abs() < 6), "missed {x},{y}: {hits:?}");
        }
    }

    #[test]
    fn nothing_when_absent() {
        let f = scene(&[(120, 100, 30)]);
        let t = Template::new(&f.crop(Rect::new(90, 70, 60, 60))).unwrap();
        assert!(find_image(&scene(&[]), &t, ALL_SIZES, 0.8, 20).is_empty());
    }

    #[test]
    fn colour_patches() {
        let f = scene(&[(120, 100, 30), (400, 200, 40)]);
        let hits = find_color(&f, [250, 190, 40], 0.92, 8, 10);
        assert_eq!(hits.len(), 2);
        assert!((hits[0].point.0 - 400).abs() < 25);
    }
}
