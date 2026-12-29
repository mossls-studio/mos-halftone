// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft API 2 manifest and flat parameter parsing for `mos_半调网点` (`mos.halftone`).

use crate::engine::{self, ColorMode, DotShape, Params, SamplingMode};
use serde_json::{json, Value};

// Flat parameter indices (28 f64 values total)
pub const I_COLOR_MODE: usize = 0;

pub const I_DOT_SHAPE: usize = 1;
pub const I_FREQUENCY: usize = 2;
pub const I_SOFTNESS: usize = 3;
pub const I_DOT_GAIN: usize = 4;
pub const I_SAMPLING_MODE: usize = 5;
pub const I_OFFSET_X: usize = 6;
pub const I_OFFSET_Y: usize = 7;

pub const I_BRIGHTNESS: usize = 8;
pub const I_CONTRAST: usize = 9;
pub const I_INVERT: usize = 10;

pub const I_ANGLE: usize = 11;
pub const I_C_ANGLE: usize = 12;
pub const I_M_ANGLE: usize = 13;
pub const I_Y_ANGLE: usize = 14;
pub const I_K_ANGLE: usize = 15;
pub const I_BLACK_GEN: usize = 16;

pub const I_FG_COLOR_R: usize = 17;
pub const I_FG_COLOR_G: usize = 18;
pub const I_FG_COLOR_B: usize = 19;
#[allow(dead_code)]
pub const I_FG_COLOR_A: usize = 20;

pub const I_BG_COLOR_R: usize = 21;
pub const I_BG_COLOR_G: usize = 22;
pub const I_BG_COLOR_B: usize = 23;
#[allow(dead_code)]
pub const I_BG_COLOR_A: usize = 24;

pub const I_RGB_DARK_BASE: usize = 25;
pub const I_PRESERVE_ALPHA: usize = 26;
pub const I_MIX: usize = 27;

pub fn manifest() -> Value {
    json!({
        "api": 2,
        "id": "mos.halftone",
        "name": "mos_半调网点",
        "category": "MOS 风格化",
        "version": "1.0.0",
        "author": "MOSSLS",
        "description": "统一半调网点插件（融合 S_HalfTone 与 S_HalfToneColor）：支持黑白单色、CMYK 减法分色套印、RGB 加法分色及波普原色网点；提供圆点、菱形、线网、十字、方形 5 种等面积网点与单元格抗锯齿平均采样。",
        "params": [
            // Main controls
            {
                "id": "color_mode",
                "name": "色彩模式",
                "type": "popup",
                "options": ["黑白单色", "CMYK 分色", "RGB 分色", "原色网点"],
                "default": 0
            },

            // Grid & Sampling
            {
                "id": "dot_shape",
                "name": "网点形状",
                "type": "popup",
                "options": ["圆点", "菱形", "线网", "十字", "方形"],
                "default": 0,
                "group": "网点与采样"
            },
            {
                "id": "frequency",
                "name": "网点频密",
                "type": "slider",
                "default": 80.0,
                "min": 4.0,
                "max": 400.0,
                "sliderMin": 10.0,
                "sliderMax": 200.0,
                "decimals": 1,
                "group": "网点与采样"
            },
            {
                "id": "softness",
                "name": "边缘柔化 %",
                "type": "slider",
                "default": 10.0,
                "min": 0.0,
                "max": 100.0,
                "decimals": 1,
                "group": "网点与采样"
            },
            {
                "id": "dot_gain",
                "name": "网点扩大 %",
                "type": "slider",
                "default": 0.0,
                "min": -50.0,
                "max": 50.0,
                "decimals": 1,
                "group": "网点与采样"
            },
            {
                "id": "sampling_mode",
                "name": "采样方式",
                "type": "popup",
                "options": ["单元格平均 (抗锯齿)", "连续过渡", "单元格中心"],
                "default": 0,
                "group": "网点与采样"
            },
            {
                "id": "offset_x",
                "name": "网格偏移 X %",
                "type": "slider",
                "default": 0.0,
                "min": -100.0,
                "max": 100.0,
                "decimals": 1,
                "group": "网点与采样"
            },
            {
                "id": "offset_y",
                "name": "网格偏移 Y %",
                "type": "slider",
                "default": 0.0,
                "min": -100.0,
                "max": 100.0,
                "decimals": 1,
                "group": "网点与采样"
            },

            // Tone Adjustment
            {
                "id": "brightness",
                "name": "亮度 %",
                "type": "slider",
                "default": 0.0,
                "min": -100.0,
                "max": 100.0,
                "decimals": 1,
                "group": "色调调整"
            },
            {
                "id": "contrast",
                "name": "对比度 %",
                "type": "slider",
                "default": 0.0,
                "min": -100.0,
                "max": 100.0,
                "decimals": 1,
                "group": "色调调整"
            },
            {
                "id": "invert",
                "name": "反转网点",
                "type": "checkbox",
                "default": false,
                "group": "色调调整"
            },

            // Screen Angles (CMYK & RGB)
            {
                "id": "angle",
                "name": "主角度",
                "type": "angle",
                "default": 0.0,
                "group": "分色角度"
            },
            {
                "id": "c_angle",
                "name": "青 / 红角度 (C/R)",
                "type": "angle",
                "default": 15.0,
                "group": "分色角度"
            },
            {
                "id": "m_angle",
                "name": "品红 / 绿角度 (M/G)",
                "type": "angle",
                "default": 75.0,
                "group": "分色角度"
            },
            {
                "id": "y_angle",
                "name": "黄 / 蓝角度 (Y/B)",
                "type": "angle",
                "default": 0.0,
                "group": "分色角度"
            },
            {
                "id": "k_angle",
                "name": "黑版角度 (K)",
                "type": "angle",
                "default": 45.0,
                "group": "分色角度"
            },
            {
                "id": "black_gen",
                "name": "黑版生成 (GCR) %",
                "type": "slider",
                "default": 100.0,
                "min": 0.0,
                "max": 100.0,
                "decimals": 1,
                "group": "分色角度"
            },

            // Colors
            {
                "id": "fg_color",
                "name": "油墨 / 前景色",
                "type": "color",
                "default": [0.04, 0.04, 0.05, 1.0],
                "group": "颜色"
            },
            {
                "id": "bg_color",
                "name": "纸张 / 背景色",
                "type": "color",
                "default": [0.98, 0.97, 0.95, 1.0],
                "group": "颜色"
            },
            {
                "id": "rgb_dark_base",
                "name": "RGB 分色强制黑底",
                "type": "checkbox",
                "default": true,
                "group": "颜色"
            },

            // Output
            {
                "id": "preserve_alpha",
                "name": "保留透明通道",
                "type": "checkbox",
                "default": true,
                "group": "输出"
            },
            {
                "id": "mix",
                "name": "总体混合 %",
                "type": "slider",
                "default": 100.0,
                "min": 0.0,
                "max": 100.0,
                "decimals": 1,
                "group": "输出"
            }
        ]
    })
}

#[inline]
fn get_f(flat: &[f64], idx: usize, default: f32) -> f32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(default)
}

#[inline]
fn get_i(flat: &[f64], idx: usize, default: i32) -> i32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v.round() as i32)
        .unwrap_or(default)
}

#[inline]
fn get_b(flat: &[f64], idx: usize, default: bool) -> bool {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v >= 0.5)
        .unwrap_or(default)
}

pub fn parse_params(
    flat: &[f64],
    _texts: &[String],
    origin: [f64; 2],
    layer_size: [f64; 2],
    _scale: f64,
) -> Params {
    let d = Params::default();
    Params {
        color_mode: ColorMode::from_index(get_i(flat, I_COLOR_MODE, 0)),
        dot_shape: DotShape::from_index(get_i(flat, I_DOT_SHAPE, 0)),
        frequency: get_f(flat, I_FREQUENCY, d.frequency),
        angle_deg: get_f(flat, I_ANGLE, d.angle_deg),
        softness: (get_f(flat, I_SOFTNESS, d.softness * 100.0) / 100.0).clamp(0.0, 1.0),
        sampling_mode: SamplingMode::from_index(get_i(flat, I_SAMPLING_MODE, 0)),
        dot_gain: (get_f(flat, I_DOT_GAIN, d.dot_gain * 100.0) / 100.0).clamp(-0.5, 0.5),
        offset_x: (get_f(flat, I_OFFSET_X, d.offset_x * 100.0) / 100.0).clamp(-1.0, 1.0),
        offset_y: (get_f(flat, I_OFFSET_Y, d.offset_y * 100.0) / 100.0).clamp(-1.0, 1.0),
        brightness: (get_f(flat, I_BRIGHTNESS, d.brightness * 100.0) / 100.0).clamp(-1.0, 1.0),
        contrast: (get_f(flat, I_CONTRAST, d.contrast * 100.0) / 100.0).clamp(-1.0, 1.0),
        invert: get_b(flat, I_INVERT, d.invert),
        c_angle_deg: get_f(flat, I_C_ANGLE, d.c_angle_deg),
        m_angle_deg: get_f(flat, I_M_ANGLE, d.m_angle_deg),
        y_angle_deg: get_f(flat, I_Y_ANGLE, d.y_angle_deg),
        k_angle_deg: get_f(flat, I_K_ANGLE, d.k_angle_deg),
        black_gen: (get_f(flat, I_BLACK_GEN, d.black_gen * 100.0) / 100.0).clamp(0.0, 1.0),
        fg_color: [
            get_f(flat, I_FG_COLOR_R, d.fg_color[0]),
            get_f(flat, I_FG_COLOR_G, d.fg_color[1]),
            get_f(flat, I_FG_COLOR_B, d.fg_color[2]),
        ],
        bg_color: [
            get_f(flat, I_BG_COLOR_R, d.bg_color[0]),
            get_f(flat, I_BG_COLOR_G, d.bg_color[1]),
            get_f(flat, I_BG_COLOR_B, d.bg_color[2]),
        ],
        rgb_dark_base: get_b(flat, I_RGB_DARK_BASE, d.rgb_dark_base),
        preserve_alpha: get_b(flat, I_PRESERVE_ALPHA, d.preserve_alpha),
        mix: (get_f(flat, I_MIX, d.mix * 100.0) / 100.0).clamp(0.0, 1.0),
        origin: [origin[0] as f32, origin[1] as f32],
        layer_size: [layer_size[0] as f32, layer_size[1] as f32],
    }
}

#[allow(dead_code)]
pub fn padding_from_flat(flat: &[f64], scale: f64) -> u32 {
    let params = parse_params(flat, &[], [0.0, 0.0], [1920.0, 1080.0], scale);
    engine::padding(&params, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_flat_layout_and_bounds_valid() {
        let m = manifest();
        assert_eq!(m["api"], 2);
        assert_eq!(m["id"], "mos.halftone");
        let params = m["params"].as_array().unwrap();
        let mut slots = 0usize;
        for p in params {
            match p["type"].as_str().unwrap() {
                "slider" => {
                    let lo = p["min"].as_f64().unwrap();
                    let hi = p["max"].as_f64().unwrap();
                    let def = p["default"].as_f64().unwrap();
                    assert!(lo <= def && def <= hi, "slider bounds bad: {p}");
                    if let (Some(slo), Some(shi)) =
                        (p.get("sliderMin").and_then(|v| v.as_f64()), p.get("sliderMax").and_then(|v| v.as_f64()))
                    {
                        assert!(slo <= shi && lo <= slo && shi <= hi, "sliderMin/Max bad: {p}");
                    }
                    slots += 1;
                }
                "angle" | "checkbox" => slots += 1,
                "popup" => {
                    let opts = p["options"].as_array().unwrap();
                    let def = p["default"].as_i64().unwrap();
                    assert!(def >= 0 && (def as usize) < opts.len(), "popup bad: {p}");
                    slots += 1;
                }
                "color" => {
                    assert_eq!(p["default"].as_array().unwrap().len(), 4);
                    slots += 4;
                }
                "point" => slots += 2,
                "point3" => slots += 3,
                "layer" => slots += 1,
                "text" | "hidden" => {}
                other => panic!("unexpected type: {other}"),
            }
        }
        assert_eq!(slots, 28);
    }
}
