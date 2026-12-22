# mos_半调网点 / mos_halftone

EffectCraft 外部效果辅助程序（`mos.halftone`，分类 `MOS 风格化 / MOS Stylize`）。

- 对应 AE 原插件：`S_HalfTone` + `S_HalfToneColor`
- 状态：**v1.0.0 已实现（纯 Rust 渲染引擎 + API 2 外部 Helper + 全量自测与 EffectCraft CLI 端到端验证）**
- 特性概览：
  - **4 种色彩模式**：黑白单色（`B&W Monochrome`）、CMYK 减法分色套印（`CMYK Separation`，默认 15°/75°/0°/45° 玫瑰花结网角 + 可调 GCR 黑版生成）、RGB 加法分色（`RGB Separation`，可选强制黑底或自定义底色）、波普原色网点（`Original Color Dots`，保留单元格局部色相并按亮度缩放网点）。
  - **5 种等面积网点形状**：圆点（`Circle`）、菱形（`Diamond`）、线网（`Line Screen`）、十字（`Cross`）、方形（`Square`），在 `[0, 1]` 全程严格保持网点面积与色调线性关系，并带 Nyquist 高频自动过渡防摩尔纹爆炸。
  - **抗锯齿采样策略**：单元格平均（双通分离滑动盒滤波匹配单元格方差，防高频混叠）、连续过渡（网点随轮廓弯曲）、单元格中心（复古点采样）。
  - **完整参数控制**：网点频密（随图层尺寸与 `scale` 分辨率无关）、主角度、边缘柔化、网点扩大（Dot Gain）、网格 X/Y 相位偏移、亮度/对比度/反转、分色独立角度、前景/背景色、保留透明通道、总体混合（`mix=0` 保持 HDR 逐位恒等）。

## 目录结构

```text
mos_半调网点/
  helper/
    Cargo.toml          Rust crate 配置（Apache-2.0，零额外第三方依赖）
    Cargo.lock          锁定依赖版本支持 --offline 构建
    src/
      engine.rs         纯 Rust 渲染算法（无 serde_json/std::io/lang 依赖）+ 单元测试
      manifest.rs       EffectCraft API 2 参数清单与 flat 解析
      lang.rs           mos-suite.json 与环境变量双语本地化
      i18n.json         中英文词条（名称、分类、分组、参数、下拉选项）
      main.rs           Helper Protocol v1 壳（padding: false）
  tools/
    test_helper.py      双语协议校验、数值/边界测试、视觉样张与 EffectCraft CLI E2E
  tests/                测试输出目录（tests/out/ 不入库）
```

## 构建与测试

```bash
# 单元测试（离线）
cargo test --manifest-path helper/Cargo.toml --offline

# Release 构建（离线）并复制到 dist/
cargo build --release --manifest-path helper/Cargo.toml --offline
mkdir -p dist
cp helper/target/release/effectcraft-helper-mos-halftone dist/effectcraft-helper-mos-halftone
chmod +x dist/effectcraft-helper-mos-halftone

# 协议、数值、样张与 EffectCraft CLI 端到端测试
python3 tools/test_helper.py dist/effectcraft-helper-mos-halftone
```

## 参数总览（22 项参数 / 28 个 flat 槽位）

- **主控**：`color_mode`、`dot_shape`、`frequency`、`angle`、`softness`
- **网点与采样**：`sampling_mode`、`dot_gain`、`offset_x`、`offset_y`
- **色调调整**：`brightness`、`contrast`、`invert`
- **分色角度**：`c_angle`、`m_angle`、`y_angle`、`k_angle`、`black_gen`
- **颜色**：`fg_color`、`bg_color`、`rgb_dark_base`
- **输出**：`preserve_alpha`、`mix`

## 许可

Apache-2.0，见 `LICENSE`。
