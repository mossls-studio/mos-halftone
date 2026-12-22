// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust halftone screen rendering engine for `mos_半调网点` (`mos.halftone`).
//!
//! Strictly decoupled from EffectCraft protocol, `serde_json`, `std::io`, and i18n
//! so it can migrate cleanly to WebAssembly/native plug-in crates later.

use std::f32::consts::{FRAC_1_PI, FRAC_1_SQRT_2, FRAC_PI_4, PI, SQRT_2};
use std::thread;

/// Unified color separation modes (`S_HalfTone` + `S_HalfToneColor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// Monochrome luminance halftone mapping `fg_color` dots onto `bg_color`.
    Monochrome = 0,
    /// Rotated 4-plate CMYK separation with subtractive ink overprint on `bg_color`.
    Cmyk = 1,
    /// Rotated 3-plate additive RGB dots over dark base (`bg_color` or black).
    Rgb = 2,
    /// Pop-art colored dots sized by luminance, preserving local cell color on `bg_color`.
    OriginalColor = 3,
}

impl ColorMode {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Cmyk,
            2 => Self::Rgb,
            3 => Self::OriginalColor,
            _ => Self::Monochrome,
        }
    }
}

/// Equal-area halftone spot shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotShape {
    Circle = 0,
    Diamond = 1,
    Line = 2,
    Cross = 3,
    Square = 4,
}

impl DotShape {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Diamond,
            2 => Self::Line,
            3 => Self::Cross,
            4 => Self::Square,
            _ => Self::Circle,
        }
    }
}

/// Source tone sampling strategy per dot cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplingMode {
    /// Area-averaged cell color using a double separable box filter (matches cell variance).
    CellAverage = 0,
    /// Continuous per-pixel lookup (dots contour smoothly around edges, Sapphire style).
    Continuous = 1,
    /// Fast point sample at each cell center.
    CellCenter = 2,
}

impl SamplingMode {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Continuous,
            2 => Self::CellCenter,
            _ => Self::CellAverage,
        }
    }
}

/// Strongly typed render parameters in layer/buffer units.
#[derive(Clone, Debug)]
pub struct Params {
    pub color_mode: ColorMode,
    pub dot_shape: DotShape,
    /// Cells across the longer layer dimension (resolution-independent).
    pub frequency: f32,
    /// Master screen angle offset in degrees.
    pub angle_deg: f32,
    /// Edge transition softness in `[0.0, 1.0]`.
    pub softness: f32,
    pub sampling_mode: SamplingMode,
    /// Print dot gain in `[-0.5, 0.5]`.
    pub dot_gain: f32,
    /// Grid phase offset X as fraction of a cell `[-1.0, 1.0]`.
    pub offset_x: f32,
    /// Grid phase offset Y as fraction of a cell `[-1.0, 1.0]`.
    pub offset_y: f32,
    /// Tone brightness offset in `[-1.0, 1.0]`.
    pub brightness: f32,
    /// Tone contrast in `[-1.0, 1.0]`.
    pub contrast: f32,
    pub invert: bool,
    /// Screen angles in degrees (CMYK plates; C/M/Y reused for R/G/B in RGB mode).
    pub c_angle_deg: f32,
    pub m_angle_deg: f32,
    pub y_angle_deg: f32,
    pub k_angle_deg: f32,
    /// Black plate (GCR) generation amount in `[0.0, 1.0]`.
    pub black_gen: f32,
    /// Foreground ink color (straight RGB `[0, 1]`).
    pub fg_color: [f32; 3],
    /// Paper / background color (straight RGB `[0, 1]`).
    pub bg_color: [f32; 3],
    /// When true, RGB Separation renders additive dots on pure black instead of `bg_color`.
    pub rgb_dark_base: bool,
    pub preserve_alpha: bool,
    /// Blend factor between original frame and halftone result in `[0.0, 1.0]`.
    pub mix: f32,
    /// Buffer position of layer pixel `(0, 0)`.
    pub origin: [f32; 2],
    /// Layer dimensions in layer pixels.
    pub layer_size: [f32; 2],
}

impl Default for Params {
    fn default() -> Self {
        Self {
            color_mode: ColorMode::Monochrome,
            dot_shape: DotShape::Circle,
            frequency: 80.0,
            angle_deg: 0.0,
            softness: 0.10,
            sampling_mode: SamplingMode::CellAverage,
            dot_gain: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            invert: false,
            c_angle_deg: 15.0,
            m_angle_deg: 75.0,
            y_angle_deg: 0.0,
            k_angle_deg: 45.0,
            black_gen: 1.0,
            fg_color: [0.04, 0.04, 0.05],
            bg_color: [0.98, 0.97, 0.95],
            rgb_dark_base: true,
            preserve_alpha: true,
            mix: 1.0,
            origin: [0.0, 0.0],
            layer_size: [1920.0, 1080.0],
        }
    }
}

/// Halftone operates strictly in-place without expanding layer bounds.
#[inline]
pub fn padding(_params: &Params, _scale: f64) -> u32 {
    0
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn clamp01(v: f32) -> f32 {
    sanitize(v).clamp(0.0, 1.0)
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-8 {
        return if x >= edge0 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn luma(rgb: [f32; 3]) -> f32 {
    (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]).clamp(0.0, 1.0)
}

#[inline]
fn unpremul(p: [f32; 4]) -> [f32; 3] {
    let a = clamp01(p[3]);
    if a > 1e-6 {
        [
            clamp01(p[0] / a),
            clamp01(p[1] / a),
            clamp01(p[2] / a),
        ]
    } else {
        [0.0, 0.0, 0.0]
    }
}

#[inline]
fn apply_tone_channel(v: f32, brightness: f32, contrast_slope: f32) -> f32 {
    (((v - 0.5) * contrast_slope + 0.5) + brightness).clamp(0.0, 1.0)
}

#[inline]
fn apply_tone_rgb(rgb: [f32; 3], brightness: f32, contrast_slope: f32, invert: bool) -> [f32; 3] {
    let mut r = apply_tone_channel(rgb[0], brightness, contrast_slope);
    let mut g = apply_tone_channel(rgb[1], brightness, contrast_slope);
    let mut b = apply_tone_channel(rgb[2], brightness, contrast_slope);
    if invert {
        r = 1.0 - r;
        g = 1.0 - g;
        b = 1.0 - b;
    }
    [r, g, b]
}

/// Strictly monotonic parabolic dot-gain transfer preserving 0.0 and 1.0.
#[inline]
fn apply_dot_gain(ink: f32, gain: f32) -> f32 {
    let x = ink.clamp(0.0, 1.0);
    let g = (gain * 1.9).clamp(-0.95, 0.95);
    (x + g * x * (1.0 - x)).clamp(0.0, 1.0)
}

/// Exact area of a centered circle of radius `r` (`0.5 <= r <= 1/sqrt(2)`) inside `[-0.5, 0.5]^2`.
#[inline]
fn circle_square_area(r: f32) -> f32 {
    let r2 = r * r;
    let cos_arg = (0.5 / r).clamp(-1.0, 1.0);
    let root = (r2 - 0.25).max(0.0).sqrt();
    PI * r2 - 4.0 * (r2 * cos_arg.acos() - 0.5 * root)
}

/// Equal-area circle radius for ink coverage `area in [0, 1]`.
#[inline]
fn circle_radius_for_area(area: f32) -> f32 {
    let a = area.clamp(0.0, 1.0);
    if a <= 0.0 {
        return 0.0;
    }
    if a >= 1.0 {
        return FRAC_1_SQRT_2;
    }
    if a <= FRAC_PI_4 {
        return (a * FRAC_1_PI).sqrt();
    }
    // 10-step bisection on [0.5, 1/sqrt(2)] (< 2e-4 radius error).
    let mut lo = 0.5_f32;
    let mut hi = FRAC_1_SQRT_2;
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        if circle_square_area(mid) < a {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Evaluates anti-aliased equal-area dot coverage at local cell offset `(u, v) in [-0.5, 0.5]^2`.
#[inline]
fn shape_coverage(
    u: f32,
    v: f32,
    ink_raw: f32,
    shape: DotShape,
    cell_buf_px: f32,
    softness: f32,
    dot_gain: f32,
) -> f32 {
    let ink = apply_dot_gain(ink_raw, dot_gain);
    if ink <= 0.0 {
        return 0.0;
    }
    if ink >= 1.0 {
        return 1.0;
    }

    let nyquist = smoothstep(1.2, 2.5, cell_buf_px);
    if nyquist <= 0.0 {
        return ink;
    }

    let (d, r, d_max, grad_scale) = match shape {
        DotShape::Circle => (
            (u * u + v * v).sqrt(),
            circle_radius_for_area(ink),
            FRAC_1_SQRT_2,
            1.0,
        ),
        DotShape::Diamond => {
            let r = if ink <= 0.5 {
                (ink * 0.5).sqrt()
            } else {
                1.0 - ((1.0 - ink) * 0.5).sqrt()
            };
            (u.abs() + v.abs(), r, 1.0, SQRT_2)
        }
        DotShape::Line => (2.0 * v.abs(), ink, 1.0, 2.0),
        DotShape::Cross => (
            (2.0 * u.abs()).min(2.0 * v.abs()),
            1.0 - (1.0 - ink).sqrt(),
            1.0,
            2.0,
        ),
        DotShape::Square => ((2.0 * u.abs()).max(2.0 * v.abs()), ink.sqrt(), 1.0, 2.0),
    };

    let aa_base = 1.0 / cell_buf_px.max(1.0);
    let aa = (aa_base * grad_scale * 0.75 + softness * d_max * 0.40)
        .clamp(1e-4, d_max * 0.48);

    let mut cov = smoothstep(r + aa, r - aa, d);
    if r < aa {
        cov *= (r / aa).clamp(0.0, 1.0);
    }
    let rem = d_max - r;
    if rem < aa {
        let fill = 1.0 - (rem / aa).clamp(0.0, 1.0);
        cov += (1.0 - cov) * fill;
    }
    cov = cov.clamp(0.0, 1.0);

    ink + (cov - ink) * nyquist
}

#[derive(Clone, Copy)]
struct ScreenTransform {
    cos_a: f32,
    sin_a: f32,
    cell_layer_px: f32,
    cell_buf_px: f32,
    half_lw: f32,
    half_lh: f32,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
    offset_x: f32,
    offset_y: f32,
}

impl ScreenTransform {
    fn new(angle_deg: f32, cell_layer_px: f32, scale: f32, params: &Params) -> Self {
        let rad = sanitize(angle_deg).to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        Self {
            cos_a,
            sin_a,
            cell_layer_px,
            cell_buf_px: cell_layer_px * scale,
            half_lw: params.layer_size[0] * 0.5,
            half_lh: params.layer_size[1] * 0.5,
            origin_x: params.origin[0],
            origin_y: params.origin[1],
            scale,
            offset_x: params.offset_x,
            offset_y: params.offset_y,
        }
    }

    /// Returns `(u, v, center_buf_x, center_buf_y)` for buffer pixel `(bx, by)`.
    #[inline]
    fn eval(&self, bx: usize, by: usize) -> (f32, f32, f32, f32) {
        let lx = (bx as f32 + 0.5 - self.origin_x) / self.scale - self.half_lw;
        let ly = (by as f32 + 0.5 - self.origin_y) / self.scale - self.half_lh;

        let gx = lx * self.cos_a + ly * self.sin_a;
        let gy = -lx * self.sin_a + ly * self.cos_a;

        let sx = gx / self.cell_layer_px - self.offset_x;
        let sy = gy / self.cell_layer_px - self.offset_y;

        let ci = sx.floor();
        let cj = sy.floor();

        let u = (sx - ci).clamp(0.0, 1.0) - 0.5;
        let v = (sy - cj).clamp(0.0, 1.0) - 0.5;

        let cx_g = (ci + 0.5 + self.offset_x) * self.cell_layer_px;
        let cy_g = (cj + 0.5 + self.offset_y) * self.cell_layer_px;

        let cx_l = cx_g * self.cos_a - cy_g * self.sin_a + self.half_lw;
        let cy_l = cx_g * self.sin_a + cy_g * self.cos_a + self.half_lh;

        let cx_b = cx_l * self.scale + self.origin_x - 0.5;
        let cy_b = cy_l * self.scale + self.origin_y - 0.5;

        (u, v, cx_b, cy_b)
    }

    /// Returns only local cell offset `(u, v)` when sampling continuously per pixel.
    #[inline]
    fn eval_uv(&self, bx: usize, by: usize) -> (f32, f32) {
        let lx = (bx as f32 + 0.5 - self.origin_x) / self.scale - self.half_lw;
        let ly = (by as f32 + 0.5 - self.origin_y) / self.scale - self.half_lh;

        let gx = lx * self.cos_a + ly * self.sin_a;
        let gy = -lx * self.sin_a + ly * self.cos_a;

        let sx = gx / self.cell_layer_px - self.offset_x;
        let sy = gy / self.cell_layer_px - self.offset_y;

        let u = (sx - sx.floor()).clamp(0.0, 1.0) - 0.5;
        let v = (sy - sy.floor()).clamp(0.0, 1.0) - 0.5;
        (u, v)
    }
}

#[inline]
fn sample_bilinear(buf: &[f32], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
    let max_x = (w.saturating_sub(1)) as f32;
    let max_y = (h.saturating_sub(1)) as f32;
    let cx = sanitize(x).clamp(0.0, max_x);
    let cy = sanitize(y).clamp(0.0, max_y);

    let x0 = cx.floor() as usize;
    let y0 = cy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);

    let fx = cx - x0 as f32;
    let fy = cy - y0 as f32;

    let i00 = (y0 * w + x0) * 4;
    let i10 = (y0 * w + x1) * 4;
    let i01 = (y1 * w + x0) * 4;
    let i11 = (y1 * w + x1) * 4;

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    [
        buf[i00] * w00 + buf[i10] * w10 + buf[i01] * w01 + buf[i11] * w11,
        buf[i00 + 1] * w00 + buf[i10 + 1] * w10 + buf[i01 + 1] * w01 + buf[i11 + 1] * w11,
        buf[i00 + 2] * w00 + buf[i10 + 2] * w10 + buf[i01 + 2] * w01 + buf[i11 + 2] * w11,
        buf[i00 + 3] * w00 + buf[i10 + 3] * w10 + buf[i01 + 3] * w01 + buf[i11 + 3] * w11,
    ]
}

fn worker_count(w: usize, h: usize) -> usize {
    if h < 64 || w * h < 16_384 {
        return 1;
    }
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 16)
}

/// Sanitizes a premultiplied RGBA buffer into `[0.0, 1.0]` range for stable tone & blur math.
fn build_sanitized_premul(src: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0_f32; src.len()];
    for (dst, sp) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a = clamp01(sp[3]);
        dst[0] = clamp01(sp[0]).min(a.max(0.0));
        dst[1] = clamp01(sp[1]).min(a.max(0.0));
        dst[2] = clamp01(sp[2]).min(a.max(0.0));
        dst[3] = a;
    }
    out
}

/// Separable box blur pass (horizontal) with clamped edges and `f64` sliding sums.
fn box_blur_h(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize, threads: usize) {
    let inv = 1.0 / (2 * radius + 1) as f64;
    let r = radius as isize;
    let wi = w as isize;

    let run_rows = |y_start: usize, dst_chunk: &mut [f32]| {
        let rows = dst_chunk.len() / (w * 4);
        for ry in 0..rows {
            let y = y_start + ry;
            let srow = &src[y * w * 4..(y + 1) * w * 4];
            let drow = &mut dst_chunk[ry * w * 4..(ry + 1) * w * 4];

            let mut sum = [0.0_f64; 4];
            for k in -r..=r {
                let cx = k.clamp(0, wi - 1) as usize * 4;
                sum[0] += srow[cx] as f64;
                sum[1] += srow[cx + 1] as f64;
                sum[2] += srow[cx + 2] as f64;
                sum[3] += srow[cx + 3] as f64;
            }

            for x in 0..w {
                let di = x * 4;
                drow[di] = (sum[0] * inv) as f32;
                drow[di + 1] = (sum[1] * inv) as f32;
                drow[di + 2] = (sum[2] * inv) as f32;
                drow[di + 3] = (sum[3] * inv) as f32;

                let rm = (x as isize - r).clamp(0, wi - 1) as usize * 4;
                let ad = (x as isize + r + 1).clamp(0, wi - 1) as usize * 4;
                sum[0] += srow[ad] as f64 - srow[rm] as f64;
                sum[1] += srow[ad + 1] as f64 - srow[rm + 1] as f64;
                sum[2] += srow[ad + 2] as f64 - srow[rm + 2] as f64;
                sum[3] += srow[ad + 3] as f64 - srow[rm + 3] as f64;
            }
        }
    };

    if threads <= 1 {
        run_rows(0, dst);
    } else {
        let rows_per = (h + threads - 1) / threads;
        let chunk_len = rows_per * w * 4;
        thread::scope(|s| {
            for (ti, chunk) in dst.chunks_mut(chunk_len).enumerate() {
                let y0 = ti * rows_per;
                s.spawn(move || run_rows(y0, chunk));
            }
        });
    }
}

/// Vertical sliding-sum blur over a single disjoint column range `[x0, x1)`.
///
/// # Safety
/// Caller must ensure no other thread concurrently accesses columns `x0..x1` of `dst_base`.
unsafe fn blur_v_strip(
    src: &[f32],
    dst_base: *mut f32,
    w: usize,
    h: usize,
    radius: usize,
    x0: usize,
    x1: usize,
) {
    let inv = 1.0 / (2 * radius + 1) as f64;
    let r = radius as isize;
    let hi = h as isize;
    let row_stride = w * 4;
    let count = x1 - x0;
    let mut sums = [[0.0_f64; 4]; 32];

    for k in -r..=r {
        let cy = k.clamp(0, hi - 1) as usize;
        let row = &src[cy * row_stride + x0 * 4..cy * row_stride + x1 * 4];
        for i in 0..count {
            let o = i * 4;
            sums[i][0] += row[o] as f64;
            sums[i][1] += row[o + 1] as f64;
            sums[i][2] += row[o + 2] as f64;
            sums[i][3] += row[o + 3] as f64;
        }
    }

    for y in 0..h {
        let dy_off = y * row_stride + x0 * 4;
        for i in 0..count {
            let p = dst_base.add(dy_off + i * 4);
            *p = (sums[i][0] * inv) as f32;
            *p.add(1) = (sums[i][1] * inv) as f32;
            *p.add(2) = (sums[i][2] * inv) as f32;
            *p.add(3) = (sums[i][3] * inv) as f32;
        }

        let rm_y = (y as isize - r).clamp(0, hi - 1) as usize;
        let ad_y = (y as isize + r + 1).clamp(0, hi - 1) as usize;
        let rm_row = &src[rm_y * row_stride + x0 * 4..rm_y * row_stride + x1 * 4];
        let ad_row = &src[ad_y * row_stride + x0 * 4..ad_y * row_stride + x1 * 4];
        for i in 0..count {
            let o = i * 4;
            sums[i][0] += ad_row[o] as f64 - rm_row[o] as f64;
            sums[i][1] += ad_row[o + 1] as f64 - rm_row[o + 1] as f64;
            sums[i][2] += ad_row[o + 2] as f64 - rm_row[o + 2] as f64;
            sums[i][3] += ad_row[o + 3] as f64 - rm_row[o + 3] as f64;
        }
    }
}

/// Separable box blur pass (vertical) streaming cache-friendly 32-pixel column strips.
fn box_blur_v(src: &[f32], dst: &mut [f32], w: usize, h: usize, radius: usize, threads: usize) {
    const STRIP: usize = 32;
    let n_strips = (w + STRIP - 1) / STRIP;
    let dst_mut = dst.as_mut_ptr();

    if threads <= 1 || n_strips < 2 {
        for s_idx in 0..n_strips {
            let x0 = s_idx * STRIP;
            let x1 = (x0 + STRIP).min(w);
            unsafe {
                blur_v_strip(src, dst_mut, w, h, radius, x0, x1);
            }
        }
    } else {
        let dst_addr = dst_mut as usize;
        let strips_per = (n_strips + threads - 1) / threads;
        thread::scope(|s| {
            for t in 0..threads {
                let s0 = t * strips_per;
                if s0 >= n_strips {
                    break;
                }
                let s1 = (s0 + strips_per).min(n_strips);
                s.spawn(move || {
                    let base_ptr = dst_addr as *mut f32;
                    for s_idx in s0..s1 {
                        let x0 = s_idx * STRIP;
                        let x1 = (x0 + STRIP).min(w);
                        unsafe {
                            blur_v_strip(src, base_ptr, w, h, radius, x0, x1);
                        }
                    }
                });
            }
        });
    }
}

/// Two-pass separable box blur matching the variance of a cell footprint (`sigma ≈ 0.289 * cell_px`).
fn build_cell_average_buffer(sanitized: &[f32], w: usize, h: usize, radius: usize, threads: usize) -> Vec<f32> {
    let mut tmp = vec![0.0_f32; sanitized.len()];
    let mut out = vec![0.0_f32; sanitized.len()];
    box_blur_h(sanitized, &mut tmp, w, h, radius, threads);
    box_blur_v(&tmp, &mut out, w, h, radius, threads);
    // Second tent pass removes square box ringing and approaches an isotropic Gaussian footprint.
    box_blur_h(&out, &mut tmp, w, h, radius, threads);
    box_blur_v(&tmp, &mut out, w, h, radius, threads);
    out
}

#[inline]
fn rgb_to_cmyk(rgb: [f32; 3], k_amount: f32) -> [f32; 4] {
    let k_raw = 1.0 - rgb[0].max(rgb[1]).max(rgb[2]);
    let k = (k_raw * k_amount).clamp(0.0, 1.0);
    let inv_k = 1.0 - k;
    if inv_k <= 1e-5 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let c = ((1.0 - rgb[0] - k) / inv_k).clamp(0.0, 1.0);
    let m = ((1.0 - rgb[1] - k) / inv_k).clamp(0.0, 1.0);
    let y = ((1.0 - rgb[2] - k) / inv_k).clamp(0.0, 1.0);
    [c, m, y, k]
}

/// Renders the halftone effect in-place on a premultiplied RGBA `f32` buffer.
pub fn render(
    pixels: &mut [f32],
    w: usize,
    h: usize,
    scale: f64,
    params: &Params,
) -> Result<(), String> {
    let expected = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "frame dimensions overflow".to_string())?;
    if pixels.len() < expected {
        return Err(format!(
            "pixel buffer too small: got {}, expected {expected}",
            pixels.len()
        ));
    }
    if w == 0 || h == 0 {
        return Ok(());
    }

    let mix_t = clamp01(params.mix);
    if mix_t <= 0.0 {
        // Exact bitwise identity at mix = 0 (preserves HDR values verbatim).
        return Ok(());
    }

    let buf = &mut pixels[..expected];
    let scale_f = if scale.is_finite() && scale > 1e-4 {
        scale as f32
    } else {
        1.0
    };

    let lw = if params.layer_size[0].is_finite() && params.layer_size[0] >= 1.0 {
        params.layer_size[0]
    } else {
        w as f32 / scale_f
    };
    let lh = if params.layer_size[1].is_finite() && params.layer_size[1] >= 1.0 {
        params.layer_size[1]
    } else {
        h as f32 / scale_f
    };

    let mut p = params.clone();
    p.layer_size = [lw, lh];
    p.origin = [sanitize(p.origin[0]), sanitize(p.origin[1])];
    p.frequency = sanitize(p.frequency).clamp(1.0, 1024.0);
    p.softness = clamp01(p.softness);
    p.dot_gain = sanitize(p.dot_gain).clamp(-0.5, 0.5);
    p.offset_x = sanitize(p.offset_x).clamp(-1.0, 1.0);
    p.offset_y = sanitize(p.offset_y).clamp(-1.0, 1.0);
    p.brightness = sanitize(p.brightness).clamp(-1.0, 1.0);
    p.contrast = sanitize(p.contrast).clamp(-1.0, 1.0);
    p.black_gen = clamp01(p.black_gen);
    p.fg_color = [
        clamp01(p.fg_color[0]),
        clamp01(p.fg_color[1]),
        clamp01(p.fg_color[2]),
    ];
    p.bg_color = [
        clamp01(p.bg_color[0]),
        clamp01(p.bg_color[1]),
        clamp01(p.bg_color[2]),
    ];

    let ref_dim = lw.max(lh).max(1.0);
    let cell_layer_px = (ref_dim / p.frequency).max(0.5);
    let cell_buf_px = cell_layer_px * scale_f;

    let contrast_norm = (1.0 + p.contrast).max(0.0);
    let contrast_slope = contrast_norm * contrast_norm; // -1 -> 0, 0 -> 1, +0.5 -> 2.25, +1 -> 4

    let threads = worker_count(w, h);
    let sanitized = build_sanitized_premul(buf);

    let blur_radius = if p.sampling_mode == SamplingMode::CellAverage && cell_buf_px >= 2.0 {
        ((cell_buf_px * 0.35).round() as usize).clamp(0, 160)
    } else {
        0
    };

    let filtered_opt = if blur_radius > 0 {
        Some(build_cell_average_buffer(
            &sanitized,
            w,
            h,
            blur_radius,
            threads,
        ))
    } else {
        None
    };
    let sample_src: &[f32] = filtered_opt.as_deref().unwrap_or(&sanitized);

    let st_mono = ScreenTransform::new(p.angle_deg, cell_layer_px, scale_f, &p);
    let st_c = ScreenTransform::new(p.angle_deg + p.c_angle_deg, cell_layer_px, scale_f, &p);
    let st_m = ScreenTransform::new(p.angle_deg + p.m_angle_deg, cell_layer_px, scale_f, &p);
    let st_y = ScreenTransform::new(p.angle_deg + p.y_angle_deg, cell_layer_px, scale_f, &p);
    let st_k = ScreenTransform::new(p.angle_deg + p.k_angle_deg, cell_layer_px, scale_f, &p);

    let rgb_base = if p.rgb_dark_base {
        [0.0, 0.0, 0.0]
    } else {
        p.bg_color
    };
    let continuous = p.sampling_mode == SamplingMode::Continuous;

    let eval_pixel = |x: usize, y: usize, orig_pr: f32, orig_pg: f32, orig_pb: f32, orig_pa: f32| -> [f32; 4] {
        let orig_a = clamp01(orig_pa);
        let row_idx = (y * w + x) * 4;

        let hr_rgb = match p.color_mode {
            ColorMode::Monochrome => {
                let (u, v, rgb_s) = if continuous {
                    let (u, v) = st_mono.eval_uv(x, y);
                    let sp = [
                        sample_src[row_idx],
                        sample_src[row_idx + 1],
                        sample_src[row_idx + 2],
                        sample_src[row_idx + 3],
                    ];
                    (u, v, unpremul(sp))
                } else {
                    let (u, v, cx, cy) = st_mono.eval(x, y);
                    (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                };
                let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                let ink = 1.0 - luma(adj);
                let cov = shape_coverage(
                    u,
                    v,
                    ink,
                    p.dot_shape,
                    st_mono.cell_buf_px,
                    p.softness,
                    p.dot_gain,
                );
                [
                    p.bg_color[0] + (p.fg_color[0] - p.bg_color[0]) * cov,
                    p.bg_color[1] + (p.fg_color[1] - p.bg_color[1]) * cov,
                    p.bg_color[2] + (p.fg_color[2] - p.bg_color[2]) * cov,
                ]
            }
            ColorMode::Cmyk => {
                let c_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_c.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_c.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    let cmyk = rgb_to_cmyk(adj, p.black_gen);
                    shape_coverage(u, v, cmyk[0], p.dot_shape, st_c.cell_buf_px, p.softness, p.dot_gain)
                };
                let m_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_m.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_m.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    let cmyk = rgb_to_cmyk(adj, p.black_gen);
                    shape_coverage(u, v, cmyk[1], p.dot_shape, st_m.cell_buf_px, p.softness, p.dot_gain)
                };
                let y_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_y.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_y.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    let cmyk = rgb_to_cmyk(adj, p.black_gen);
                    shape_coverage(u, v, cmyk[2], p.dot_shape, st_y.cell_buf_px, p.softness, p.dot_gain)
                };
                let k_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_k.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_k.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    let cmyk = rgb_to_cmyk(adj, p.black_gen);
                    shape_coverage(u, v, cmyk[3], p.dot_shape, st_k.cell_buf_px, p.softness, p.dot_gain)
                };

                let kt = 1.0 - k_cov;
                [
                    (p.bg_color[0] * (1.0 - c_cov) * kt).clamp(0.0, 1.0),
                    (p.bg_color[1] * (1.0 - m_cov) * kt).clamp(0.0, 1.0),
                    (p.bg_color[2] * (1.0 - y_cov) * kt).clamp(0.0, 1.0),
                ]
            }
            ColorMode::Rgb => {
                let r_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_c.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_c.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    shape_coverage(u, v, adj[0], p.dot_shape, st_c.cell_buf_px, p.softness, p.dot_gain)
                };
                let g_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_m.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_m.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    shape_coverage(u, v, adj[1], p.dot_shape, st_m.cell_buf_px, p.softness, p.dot_gain)
                };
                let b_cov = {
                    let (u, v, rgb_s) = if continuous {
                        let (u, v) = st_y.eval_uv(x, y);
                        let sp = [
                            sample_src[row_idx],
                            sample_src[row_idx + 1],
                            sample_src[row_idx + 2],
                            sample_src[row_idx + 3],
                        ];
                        (u, v, unpremul(sp))
                    } else {
                        let (u, v, cx, cy) = st_y.eval(x, y);
                        (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                    };
                    let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, p.invert);
                    shape_coverage(u, v, adj[2], p.dot_shape, st_y.cell_buf_px, p.softness, p.dot_gain)
                };
                [
                    (rgb_base[0] + r_cov).clamp(0.0, 1.0),
                    (rgb_base[1] + g_cov).clamp(0.0, 1.0),
                    (rgb_base[2] + b_cov).clamp(0.0, 1.0),
                ]
            }
            ColorMode::OriginalColor => {
                let (u, v, rgb_s) = if continuous {
                    let (u, v) = st_mono.eval_uv(x, y);
                    let sp = [
                        sample_src[row_idx],
                        sample_src[row_idx + 1],
                        sample_src[row_idx + 2],
                        sample_src[row_idx + 3],
                    ];
                    (u, v, unpremul(sp))
                } else {
                    let (u, v, cx, cy) = st_mono.eval(x, y);
                    (u, v, unpremul(sample_bilinear(sample_src, w, h, cx, cy)))
                };
                // Keep original hue for dot tint while brightness/contrast adjust dot size & color.
                let adj = apply_tone_rgb(rgb_s, p.brightness, contrast_slope, false);
                let lum = luma(adj);
                let ink = if p.invert { lum } else { 1.0 - lum };
                let cov = shape_coverage(
                    u,
                    v,
                    ink,
                    p.dot_shape,
                    st_mono.cell_buf_px,
                    p.softness,
                    p.dot_gain,
                );
                [
                    p.bg_color[0] + (adj[0] - p.bg_color[0]) * cov,
                    p.bg_color[1] + (adj[1] - p.bg_color[1]) * cov,
                    p.bg_color[2] + (adj[2] - p.bg_color[2]) * cov,
                ]
            }
        };

        let out_a = if p.preserve_alpha { orig_a } else { 1.0 };
        let out_pr = hr_rgb[0] * out_a;
        let out_pg = hr_rgb[1] * out_a;
        let out_pb = hr_rgb[2] * out_a;

        if mix_t >= 1.0 {
            [out_pr, out_pg, out_pb, out_a]
        } else {
            let sr = sanitize(orig_pr);
            let sg = sanitize(orig_pg);
            let sb = sanitize(orig_pb);
            let sa = sanitize(orig_pa);
            [
                sr + (out_pr - sr) * mix_t,
                sg + (out_pg - sg) * mix_t,
                sb + (out_pb - sb) * mix_t,
                sa + (out_a - sa) * mix_t,
            ]
        }
    };

    let row_len = w * 4;
    if threads <= 1 {
        for y in 0..h {
            let row = &mut buf[y * row_len..(y + 1) * row_len];
            for x in 0..w {
                let o = x * 4;
                let out = eval_pixel(x, y, row[o], row[o + 1], row[o + 2], row[o + 3]);
                row[o] = out[0];
                row[o + 1] = out[1];
                row[o + 2] = out[2];
                row[o + 3] = out[3];
            }
        }
    } else {
        let rows_per = (h + threads - 1) / threads;
        let chunk_len = rows_per * row_len;
        thread::scope(|s| {
            for (ti, chunk) in buf.chunks_mut(chunk_len).enumerate() {
                let y0 = ti * rows_per;
                s.spawn(move || {
                    let rows = chunk.len() / row_len;
                    for ry in 0..rows {
                        let y = y0 + ry;
                        let row = &mut chunk[ry * row_len..(ry + 1) * row_len];
                        for x in 0..w {
                            let o = x * 4;
                            let out = eval_pixel(x, y, row[o], row[o + 1], row[o + 2], row[o + 3]);
                            row[o] = out[0];
                            row[o + 1] = out[1];
                            row[o + 2] = out[2];
                            row[o + 3] = out[3];
                        }
                    }
                });
            }
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_buf(w: usize, h: usize, rgba: [f32; 4]) -> Vec<f32> {
        let mut buf = Vec::with_capacity(w * h * 4);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&rgba);
        }
        buf
    }

    fn avg_rgb(buf: &[f32]) -> [f32; 3] {
        let n = (buf.len() / 4) as f64;
        let mut s = [0.0_f64; 3];
        for p in buf.chunks_exact(4) {
            s[0] += p[0] as f64;
            s[1] += p[1] as f64;
            s[2] += p[2] as f64;
        }
        [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]
    }

    #[test]
    fn equal_area_all_shapes_preserve_midtone() {
        let shapes = [
            DotShape::Circle,
            DotShape::Diamond,
            DotShape::Line,
            DotShape::Cross,
            DotShape::Square,
        ];
        for shape in shapes {
            for &ink in &[0.15_f32, 0.35, 0.5, 0.72, 0.88] {
                let n = 128usize;
                let mut sum = 0.0_f64;
                for j in 0..n {
                    let v = (j as f32 + 0.5) / n as f32 - 0.5;
                    for i in 0..n {
                        let u = (i as f32 + 0.5) / n as f32 - 0.5;
                        sum += shape_coverage(u, v, ink, shape, 32.0, 0.0, 0.0) as f64;
                    }
                }
                let mean = (sum / (n * n) as f64) as f32;
                assert!(
                    (mean - ink).abs() < 0.025,
                    "shape {shape:?} ink={ink} mean={mean}"
                );
            }
        }
    }

    #[test]
    fn endpoints_exact_zero_and_one() {
        for shape in [
            DotShape::Circle,
            DotShape::Diamond,
            DotShape::Line,
            DotShape::Cross,
            DotShape::Square,
        ] {
            for j in 0..16 {
                for i in 0..16 {
                    let u = (i as f32 + 0.5) / 16.0 - 0.5;
                    let v = (j as f32 + 0.5) / 16.0 - 0.5;
                    assert_eq!(shape_coverage(u, v, 0.0, shape, 16.0, 0.5, 0.0), 0.0);
                    assert_eq!(shape_coverage(u, v, 1.0, shape, 16.0, 0.5, 0.0), 1.0);
                }
            }
        }
    }

    #[test]
    fn monochrome_white_black_and_mix_zero() {
        let w = 128;
        let h = 128;
        let p = Params {
            fg_color: [0.0, 0.0, 0.0],
            bg_color: [1.0, 1.0, 1.0],
            frequency: 16.0,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };

        let mut white = solid_buf(w, h, [1.0, 1.0, 1.0, 1.0]);
        render(&mut white, w, h, 1.0, &p).unwrap();
        let aw = avg_rgb(&white);
        assert!(aw[0] > 0.999 && aw[1] > 0.999 && aw[2] > 0.999);

        let mut black = solid_buf(w, h, [0.0, 0.0, 0.0, 1.0]);
        render(&mut black, w, h, 1.0, &p).unwrap();
        let ab = avg_rgb(&black);
        assert!(ab[0] < 0.001 && ab[1] < 0.001 && ab[2] < 0.001);

        let mut hdr = solid_buf(w, h, [2.5, 0.3, 1.2, 0.8]);
        let orig = hdr.clone();
        let mut p0 = p.clone();
        p0.mix = 0.0;
        render(&mut hdr, w, h, 1.0, &p0).unwrap();
        assert_eq!(hdr, orig);
    }

    #[test]
    fn cmyk_primaries_and_rosette_tone() {
        let w = 192;
        let h = 192;
        let p = Params {
            color_mode: ColorMode::Cmyk,
            bg_color: [1.0, 1.0, 1.0],
            frequency: 24.0,
            softness: 0.0,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };

        let mut red = solid_buf(w, h, [1.0, 0.0, 0.0, 1.0]);
        render(&mut red, w, h, 1.0, &p).unwrap();
        let ar = avg_rgb(&red);
        assert!(ar[0] > 0.99 && ar[1] < 0.01 && ar[2] < 0.01, "red={ar:?}");

        let mut gray = solid_buf(w, h, [0.5, 0.5, 0.5, 1.0]);
        render(&mut gray, w, h, 1.0, &p).unwrap();
        let ag = avg_rgb(&gray);
        assert!(
            (ag[0] - 0.5).abs() < 0.03 && (ag[1] - 0.5).abs() < 0.03 && (ag[2] - 0.5).abs() < 0.03,
            "gray={ag:?}"
        );
    }

    #[test]
    fn rgb_additive_and_original_color_modes() {
        let w = 160;
        let h = 160;
        let p_rgb = Params {
            color_mode: ColorMode::Rgb,
            frequency: 20.0,
            softness: 0.0,
            rgb_dark_base: true,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };
        let mut mid = solid_buf(w, h, [0.6, 0.3, 0.2, 1.0]);
        render(&mut mid, w, h, 1.0, &p_rgb).unwrap();
        let am = avg_rgb(&mid);
        assert!((am[0] - 0.6).abs() < 0.04, "r={}", am[0]);
        assert!((am[1] - 0.3).abs() < 0.04, "g={}", am[1]);
        assert!((am[2] - 0.2).abs() < 0.04, "b={}", am[2]);

        let p_orig = Params {
            color_mode: ColorMode::OriginalColor,
            frequency: 20.0,
            softness: 0.0,
            bg_color: [0.0, 0.0, 0.0],
            invert: true,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };
        let mut col = solid_buf(w, h, [0.9, 0.2, 0.1, 1.0]);
        render(&mut col, w, h, 1.0, &p_orig).unwrap();
        let ac = avg_rgb(&col);
        assert!(ac[0] > ac[1] && ac[1] > ac[2], "orig dots={ac:?}");
    }

    #[test]
    fn alpha_preservation_and_nan_safety() {
        let w = 64;
        let h = 64;
        let mut buf = solid_buf(w, h, [0.25, 0.25, 0.25, 0.5]);
        // Inject NaN / Inf values to verify sanitization.
        buf[0] = f32::NAN;
        buf[1] = f32::INFINITY;
        buf[2] = f32::NEG_INFINITY;
        buf[3] = 0.0;
        buf[4] = 0.0;
        buf[5] = 0.0;
        buf[6] = 0.0;
        buf[7] = 0.0;

        let p = Params {
            preserve_alpha: true,
            frequency: 12.0,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };
        render(&mut buf, w, h, 1.0, &p).unwrap();
        for &v in &buf {
            assert!(v.is_finite(), "non-finite output value: {v}");
        }
        assert_eq!(buf[3], 0.0);
        assert_eq!(buf[7], 0.0);
        assert!((buf[11] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn scale_invariance_matches_mean_and_structure() {
        let lw = 240;
        let lh = 180;
        let make_grad = |w: usize, h: usize| -> Vec<f32> {
            let mut b = vec![0.0_f32; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let t = x as f32 / (w - 1) as f32;
                    let o = (y * w + x) * 4;
                    b[o] = t;
                    b[o + 1] = t * 0.8;
                    b[o + 2] = 1.0 - t;
                    b[o + 3] = 1.0;
                }
            }
            b
        };
        let p = Params {
            color_mode: ColorMode::Cmyk,
            frequency: 20.0,
            layer_size: [lw as f32, lh as f32],
            ..Default::default()
        };
        let mut full = make_grad(lw, lh);
        let mut half = make_grad(lw / 2, lh / 2);
        render(&mut full, lw, lh, 1.0, &p).unwrap();
        render(&mut half, lw / 2, lh / 2, 0.5, &p).unwrap();
        let af = avg_rgb(&full);
        let ah = avg_rgb(&half);
        for c in 0..3 {
            assert!(
                (af[c] - ah[c]).abs() < 0.02,
                "scale mismatch ch={c}: full={} half={}",
                af[c],
                ah[c]
            );
        }
    }

    #[test]
    fn dot_gain_monotonic_and_padding_zero() {
        let w = 128;
        let h = 128;
        let mut neg = solid_buf(w, h, [0.5, 0.5, 0.5, 1.0]);
        let mut zero = neg.clone();
        let mut pos = neg.clone();
        let base = Params {
            fg_color: [0.0, 0.0, 0.0],
            bg_color: [1.0, 1.0, 1.0],
            frequency: 16.0,
            softness: 0.0,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };
        let mut pn = base.clone();
        pn.dot_gain = -0.35;
        let mut pp = base.clone();
        pp.dot_gain = 0.35;
        render(&mut neg, w, h, 1.0, &pn).unwrap();
        render(&mut zero, w, h, 1.0, &base).unwrap();
        render(&mut pos, w, h, 1.0, &pp).unwrap();
        // Positive dot gain deposits more black ink -> darker output.
        assert!(avg_rgb(&pos)[0] < avg_rgb(&zero)[0]);
        assert!(avg_rgb(&zero)[0] < avg_rgb(&neg)[0]);
        assert_eq!(padding(&base, 1.0), 0);
    }

    #[test]
    fn high_frequency_nyquist_and_continuous_modes_clean() {
        let w = 96;
        let h = 96;
        let p = Params {
            frequency: 400.0,
            sampling_mode: SamplingMode::Continuous,
            layer_size: [w as f32, h as f32],
            ..Default::default()
        };
        let mut buf = solid_buf(w, h, [0.3, 0.3, 0.3, 1.0]);
        render(&mut buf, w, h, 0.5, &p).unwrap();
        for &v in &buf {
            assert!(v.is_finite());
        }
        let a = avg_rgb(&buf);
        assert!(a[0] > 0.25 && a[0] < 0.35, "nyquist avg={a:?}");
    }
}
