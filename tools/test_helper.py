#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 MOSSLS

"""mos_半调网点 (mos.halftone) v1.0.0 protocol, math, visual, and EffectCraft E2E tests.

Usage:
  python3 tools/test_helper.py [path/to/effectcraft-helper-mos-halftone]
"""

import array
import json
import math
import os
import queue
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

PROTO = 1
EFFECT = "mos.halftone"
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(HERE, "tests", "out")
EC_CLI = "/run/media/koggua/43B58C294509EAD9/ruanjian/EffectCraft/effectcraft-cli"

# Flat parameter indices matching helper/src/manifest.rs (28 f64 values)
IDX = {
    "color_mode": 0,
    "dot_shape": 1,
    "frequency": 2,
    "softness": 3,
    "dot_gain": 4,
    "sampling_mode": 5,
    "offset_x": 6,
    "offset_y": 7,
    "brightness": 8,
    "contrast": 9,
    "invert": 10,
    "angle": 11,
    "c_angle": 12,
    "m_angle": 13,
    "y_angle": 14,
    "k_angle": 15,
    "black_gen": 16,
    "fg_r": 17,
    "fg_g": 18,
    "fg_b": 19,
    "fg_a": 20,
    "bg_r": 21,
    "bg_g": 22,
    "bg_b": 23,
    "bg_a": 24,
    "rgb_dark_base": 25,
    "preserve_alpha": 26,
    "mix": 27,
}


def make_params(**overrides):
    p = [
        0.0, 0.0, 80.0, 10.0, 0.0,             # 0..4
        0.0, 0.0, 0.0,                         # 5..7
        0.0, 0.0, 0.0,                         # 8..10
        0.0, 15.0, 75.0, 0.0, 45.0, 100.0,     # 11..16
        0.04, 0.04, 0.05, 1.0,                 # 17..20 fg_color
        0.98, 0.97, 0.95, 1.0,                 # 21..24 bg_color
        1.0, 1.0, 100.0,                       # 25..27
    ]
    for k, v in overrides.items():
        if k == "fg_color":
            for i in range(4):
                p[17 + i] = float(v[i])
        elif k == "bg_color":
            for i in range(4):
                p[21 + i] = float(v[i])
        else:
            p[IDX[k]] = float(v)
    return p


class Helper:
    def __init__(self, exe, env_extra=None):
        env = dict(os.environ)
        env.pop("MOS_LANG", None)
        env.pop("MOS_NAMES_LANG", None)
        env.pop("MOS_PARAMS_LANG", None)
        if env_extra:
            env.update(env_extra)
        self.proc = subprocess.Popen(
            [exe, "--effectcraft-helper"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            env=env,
        )
        self.q = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for raw in self.proc.stdout:
            line = raw.decode("utf-8", "replace").strip()
            if not line:
                continue
            if line.startswith("@ec-helper "):
                line = line[len("@ec-helper "):]
            try:
                self.q.put(json.loads(line))
            except ValueError:
                self.q.put({"op": "@@raw", "line": line})

    def send(self, obj):
        self.proc.stdin.write((json.dumps(obj) + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def recv(self, timeout=20.0):
        return self.q.get(timeout=timeout)

    def close(self):
        try:
            self.send({"op": "shutdown"})
        except OSError:
            pass
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def write_frame(fh, offset, floats):
    arr = array.array("f", floats)
    if sys.byteorder != "little":
        arr.byteswap()
    fh.seek(offset)
    fh.write(arr.tobytes())
    fh.flush()


def read_frame(fh, offset, n_floats):
    fh.seek(offset)
    raw = fh.read(n_floats * 4)
    arr = array.array("f")
    arr.frombytes(raw)
    if sys.byteorder != "little":
        arr.byteswap()
    return arr


def save_png(path, w, h, premul_rgba, bg=(0.12, 0.14, 0.18)):
    rows = bytearray()
    for y in range(h):
        rows.append(0)
        row_off = y * w * 4
        for x in range(w):
            o = row_off + x * 4
            r = premul_rgba[o]
            g = premul_rgba[o + 1]
            b = premul_rgba[o + 2]
            a = max(0.0, min(1.0, premul_rgba[o + 3]))
            inv = 1.0 - a
            cr = max(0.0, min(1.0, r + bg[0] * inv))
            cg = max(0.0, min(1.0, g + bg[1] * inv))
            cb = max(0.0, min(1.0, b + bg[2] * inv))
            rows.append(int(round(cr * 255)))
            rows.append(int(round(cg * 255)))
            rows.append(int(round(cb * 255)))
            rows.append(255)

    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(rows), 6))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def make_test_chart(w, h):
    """Rich synthetic scene with gradient sky, color spheres, stripes, and soft alpha cutout."""
    buf = [0.0] * (w * h * 4)
    for y in range(h):
        ny = y / max(1, h - 1)
        for x in range(w):
            nx = x / max(1, w - 1)
            # Warm-to-cool diagonal gradient base
            r = 0.92 * (1.0 - nx) + 0.15 * nx
            g = 0.78 * (1.0 - ny) + 0.35 * ny
            b = 0.25 + 0.72 * nx * (1.0 - 0.35 * ny)
            a = 1.0

            # Shaded sphere on left
            dx1 = (nx - 0.28) * (w / h)
            dy1 = ny - 0.48
            d1 = math.sqrt(dx1 * dx1 + dy1 * dy1)
            if d1 < 0.28:
                nz = math.sqrt(max(0.0, 0.28 * 0.28 - d1 * d1)) / 0.28
                lx, ly, lz = -0.45, -0.5, 0.74
                ndotl = max(0.0, (dx1 / 0.28) * lx + (dy1 / 0.28) * ly + nz * lz)
                spec = ndotl ** 14
                r = 0.95 * (0.12 + 0.88 * ndotl) + 0.6 * spec
                g = 0.26 * (0.12 + 0.88 * ndotl) + 0.6 * spec
                b = 0.20 * (0.12 + 0.88 * ndotl) + 0.6 * spec

            # Shaded sphere on center-right
            dx2 = (nx - 0.62) * (w / h)
            dy2 = ny - 0.56
            d2 = math.sqrt(dx2 * dx2 + dy2 * dy2)
            if d2 < 0.24:
                nz = math.sqrt(max(0.0, 0.24 * 0.24 - d2 * d2)) / 0.24
                lx, ly, lz = -0.4, -0.55, 0.73
                ndotl = max(0.0, (dx2 / 0.24) * lx + (dy2 / 0.24) * ly + nz * lz)
                r = 0.14 * (0.15 + 0.85 * ndotl)
                g = 0.82 * (0.15 + 0.85 * ndotl)
                b = 0.68 * (0.15 + 0.85 * ndotl)

            # High-frequency stripe patch at bottom-right to stress cell anti-aliasing
            if nx > 0.72 and ny > 0.62:
                s = 0.5 + 0.5 * math.sin((x + y * 0.35) * 0.85)
                r = g = b = 0.08 + 0.88 * s

            # Grayscale ramp bar at top
            if 0.06 <= ny <= 0.16 and 0.08 <= nx <= 0.92:
                t = (nx - 0.08) / 0.84
                r = g = b = t

            o = (y * w + x) * 4
            buf[o] = max(0.0, min(1.0, r)) * a
            buf[o + 1] = max(0.0, min(1.0, g)) * a
            buf[o + 2] = max(0.0, min(1.0, b)) * a
            buf[o + 3] = a
    return buf


def avg_rgb(buf, w, h, x0=0, y0=0, x1=None, y1=None):
    if x1 is None:
        x1 = w
    if y1 is None:
        y1 = h
    sr = sg = sb = 0.0
    n = 0
    for y in range(y0, y1):
        base = y * w * 4
        for x in range(x0, x1):
            o = base + x * 4
            sr += buf[o]
            sg += buf[o + 1]
            sb += buf[o + 2]
            n += 1
    return (sr / n, sg / n, sb / n)


def mae(a, b):
    return sum(abs(x - y) for x, y in zip(a, b)) / len(a)


def validate_manifests(exe, frames_path):
    manifests = {}
    expected = [
        ("zh", "mos_半调网点", "MOS 风格化"),
        ("en", "mos_halftone", "MOS Stylize"),
    ]
    for code, exp_name, exp_cat in expected:
        h = Helper(exe, {"MOS_LANG": code})
        h.send({"op": "hello", "version": PROTO, "frames": frames_path})
        rep = h.recv()
        assert rep["op"] == "hello", rep
        assert rep["version"] == PROTO, rep
        assert rep["name"] == exp_name, f"{code}: got {rep['name']}"
        assert rep["loads"] == [], rep

        h.send({"op": "describe"})
        desc = h.recv()
        assert desc["op"] == "effects" and not desc["errors"], desc
        entry = desc["effects"][0]
        assert entry["padding"] is False, f"expected padding=false, got {entry}"
        m = entry["manifest"]
        assert m["api"] == 2
        assert m["id"] == EFFECT
        assert m["name"] == exp_name
        assert m["category"] == exp_cat
        assert m["description"]

        flat_slots = 0
        for p in m["params"]:
            assert p["id"] and p["name"], p
            pt = p["type"]
            if pt == "slider":
                assert p["min"] <= p["default"] <= p["max"], p
                if "sliderMin" in p and "sliderMax" in p:
                    assert p["min"] <= p["sliderMin"] <= p["sliderMax"] <= p["max"], p
                flat_slots += 1
            elif pt in ("angle", "checkbox", "layer"):
                flat_slots += 1
            elif pt == "popup":
                assert isinstance(p["default"], int) and 0 <= p["default"] < len(p["options"]), p
                flat_slots += 1
            elif pt == "color":
                assert len(p["default"]) == 4, p
                flat_slots += 4
            elif pt == "point":
                flat_slots += 2
            elif pt == "point3":
                flat_slots += 3
            elif pt in ("text", "hidden"):
                pass
            else:
                raise AssertionError(f"Unknown param type: {p}")

        assert flat_slots == 28, f"expected 28 flat slots, got {flat_slots}"
        manifests[code] = m

        # Ping + unknown effect guard
        h.send({"op": "ping"})
        assert h.recv()["op"] == "pong"
        h.send({
            "op": "render", "effect": "mos.nonexistent", "instance": 1, "time": 0.0,
            "frame": {"offset": 0, "width": 4, "height": 4, "origin": [0.0, 0.0], "scale": 1.0},
            "layer_size": [4.0, 4.0], "flat": make_params(),
        })
        assert h.recv()["op"] == "error"
        h.close()

    # Cross-check zh vs en schema parity
    pz = manifests["zh"]["params"]
    pe = manifests["en"]["params"]
    assert len(pz) == len(pe)
    for a, b in zip(pz, pe):
        assert a["id"] == b["id"] and a["type"] == b["type"], (a, b)
        assert a["name"] != b["name"] or a["id"] in ("c_angle",), (a, b)
        if a["type"] == "popup":
            assert len(a["options"]) == len(b["options"]), (a, b)

    # Check mixed language overrides
    h = Helper(exe, {"MOS_NAMES_LANG": "en", "MOS_PARAMS_LANG": "zh"})
    h.send({"op": "hello", "version": PROTO, "frames": frames_path})
    assert h.recv()["name"] == "mos_halftone"
    h.send({"op": "describe"})
    mm = h.recv()["effects"][0]["manifest"]
    assert mm["name"] == "mos_halftone" and mm["params"][0]["name"] == "色彩模式"
    h.close()

    print(f"[OK] Protocol + zh/en manifest parity passed ({len(pz)} params, 28 flat slots)")


def render_call(h, fh, buf, w, h_px, params, origin=(0.0, 0.0), scale=1.0, layer_size=None):
    if layer_size is None:
        layer_size = [w / scale, h_px / scale]
    write_frame(fh, 0, buf)
    h.send({
        "op": "render",
        "effect": EFFECT,
        "instance": 1,
        "time": 0.0,
        "frame": {
            "offset": 0,
            "width": w,
            "height": h_px,
            "origin": list(origin),
            "scale": scale,
        },
        "layer_size": list(layer_size),
        "flat": params,
    })
    rep = h.recv()
    assert rep["op"] == "done", rep
    out = read_frame(fh, 0, w * h_px * 4)
    for v in out:
        assert math.isfinite(v), f"non-finite output pixel value: {v}"
    return out


def test_renders_and_visuals(exe, frames_path):
    os.makedirs(OUT_DIR, exist_ok=True)
    h = Helper(exe, {"MOS_LANG": "zh"})
    h.send({"op": "hello", "version": PROTO, "frames": frames_path})
    assert h.recv()["op"] == "hello"

    w, hh = 640, 360
    scene = make_test_chart(w, hh)

    with open(frames_path, "r+b") as fh:
        # 1. B&W Monochrome Circle
        out_bw = render_call(h, fh, scene, w, hh, make_params(color_mode=0, dot_shape=0, frequency=64, softness=8))
        diff_bw = mae(out_bw, scene)
        assert diff_bw > 0.05, f"B&W didn't transform scene enough: {diff_bw}"
        save_png(os.path.join(OUT_DIR, "01_bw_circle.png"), w, hh, out_bw)

        # 2. CMYK Rosette Separation
        out_cmyk = render_call(
            h, fh, scene, w, hh,
            make_params(color_mode=1, dot_shape=0, frequency=56, softness=6, black_gen=85),
        )
        # Verify channels are genuinely rotated/distinct over mid-gray region
        r_vals = [out_cmyk[i] for i in range(0, len(out_cmyk), 4)]
        g_vals = [out_cmyk[i + 1] for i in range(0, len(out_cmyk), 4)]
        b_vals = [out_cmyk[i + 2] for i in range(0, len(out_cmyk), 4)]
        assert mae(r_vals, g_vals) > 0.02 and mae(g_vals, b_vals) > 0.02
        save_png(os.path.join(OUT_DIR, "02_cmyk_rosette.png"), w, hh, out_cmyk)

        # 3. RGB Additive Separation (dark base on vs custom navy base)
        out_rgb = render_call(
            h, fh, scene, w, hh,
            make_params(color_mode=2, dot_shape=0, frequency=56, softness=8, rgb_dark_base=1),
        )
        save_png(os.path.join(OUT_DIR, "03_rgb_additive.png"), w, hh, out_rgb)

        black_buf = [0.0, 0.0, 0.0, 1.0] * (128 * 128)
        out_rgb_dark = render_call(
            h, fh, black_buf, 128, 128,
            make_params(color_mode=2, bg_color=[0.95, 0.95, 0.95, 1.0], rgb_dark_base=1),
        )
        assert max(avg_rgb(out_rgb_dark, 128, 128)) < 0.001
        out_rgb_bg = render_call(
            h, fh, black_buf, 128, 128,
            make_params(color_mode=2, bg_color=[0.05, 0.12, 0.28, 1.0], rgb_dark_base=0),
        )
        abg = avg_rgb(out_rgb_bg, 128, 128)
        assert abs(abg[0] - 0.05) < 0.01 and abs(abg[2] - 0.28) < 0.01, abg

        # 4. Original Color Dots (pop-art)
        out_orig = render_call(
            h, fh, scene, w, hh,
            make_params(
                color_mode=3, dot_shape=0, frequency=48, softness=6,
                bg_color=[0.05, 0.05, 0.07, 1.0], invert=1,
            ),
        )
        save_png(os.path.join(OUT_DIR, "04_original_color_popart.png"), w, hh, out_orig)

        # 5. All 5 dot shapes contact sheet (Circle / Diamond / Line / Cross / Square)
        sw, sh = 192, 192
        tile_scene = make_test_chart(sw, sh)
        shape_outputs = []
        for s_idx in range(5):
            o = render_call(
                h, fh, tile_scene, sw, sh,
                make_params(color_mode=0, dot_shape=s_idx, frequency=18, softness=4, fg_color=[0.05, 0.05, 0.06, 1.0]),
            )
            shape_outputs.append(o)
        # Ensure all 5 shapes are pairwise distinct
        for i in range(5):
            for j in range(i + 1, 5):
                assert mae(shape_outputs[i], shape_outputs[j]) > 0.02, f"shapes {i} and {j} too similar"

        sheet_w = sw * 5
        sheet = [0.0] * (sheet_w * sh * 4)
        for s_idx, tile in enumerate(shape_outputs):
            for y in range(sh):
                dst_row = (y * sheet_w + s_idx * sw) * 4
                src_row = y * sw * 4
                sheet[dst_row:dst_row + sw * 4] = tile[src_row:src_row + sw * 4]
        save_png(os.path.join(OUT_DIR, "05_shapes_grid.png"), sheet_w, sh, sheet)

        # 6. Sampling mode comparison (CellAverage vs Continuous vs CellCenter)
        samp_outputs = []
        for sm in range(3):
            o = render_call(
                h, fh, tile_scene, sw, sh,
                make_params(color_mode=1, dot_shape=0, frequency=16, sampling_mode=sm, softness=5),
            )
            samp_outputs.append(o)
        assert mae(samp_outputs[0], samp_outputs[1]) > 0.02
        samp_w = sw * 3
        samp_sheet = [0.0] * (samp_w * sh * 4)
        for i, tile in enumerate(samp_outputs):
            for y in range(sh):
                dst_row = (y * samp_w + i * sw) * 4
                src_row = y * sw * 4
                samp_sheet[dst_row:dst_row + sw * 4] = tile[src_row:src_row + sw * 4]
        save_png(os.path.join(OUT_DIR, "06_sampling_compare.png"), samp_w, sh, samp_sheet)

        # 7. mix=0 exact bitwise f32 identity (including HDR > 1.0)
        hdr = [2.75, 0.25, 1.4, 0.8] * (64 * 64)
        hdr_f32 = array.array("f", hdr)
        out_mix0 = render_call(h, fh, hdr, 64, 64, make_params(mix=0.0))
        assert out_mix0.tobytes() == hdr_f32.tobytes(), "mix=0 altered f32 bits"

        # 8. Alpha preservation & NaN/Inf safety
        alpha_buf = [0.0] * (64 * 64 * 4)
        for y in range(64):
            for x in range(64):
                o = (y * 64 + x) * 4
                if 16 <= x < 48 and 16 <= y < 48:
                    alpha_buf[o:o + 4] = [0.35, 0.20, 0.10, 0.5]
        alpha_buf[0] = float("nan")
        alpha_buf[1] = float("inf")
        alpha_buf[2] = float("-inf")
        out_pa = render_call(h, fh, alpha_buf, 64, 64, make_params(preserve_alpha=1))
        assert out_pa[3] == 0.0 and out_pa[7] == 0.0
        assert abs(out_pa[(32 * 64 + 32) * 4 + 3] - 0.5) < 1e-5
        out_no_pa = render_call(h, fh, alpha_buf, 64, 64, make_params(preserve_alpha=0))
        assert abs(out_no_pa[3] - 1.0) < 1e-5

        # 9. Scale=0.5 with non-zero origin
        out_half = render_call(
            h, fh, tile_scene, sw, sh,
            make_params(color_mode=1, frequency=24),
            origin=(8.0, 6.0), scale=0.5, layer_size=[sw * 2.0, sh * 2.0],
        )
        assert len(out_half) == sw * sh * 4

        # 10. 1080p CMYK performance check
        fw, fh_px = 1920, 1080
        big = [0.62, 0.42, 0.35, 1.0] * (fw * fh_px)
        t0 = time.perf_counter()
        render_call(h, fh, big, fw, fh_px, make_params(color_mode=1, frequency=80))
        ms_1080 = (time.perf_counter() - t0) * 1000.0
        print(f"[OK] Renders, invariants, alpha/NaN safety, 6 sample PNGs passed (1080p CMYK incl. IPC: {ms_1080:.1f} ms)")

    h.close()


def test_effectcraft_e2e(exe):
    if not os.path.exists(EC_CLI):
        raise RuntimeError(f"effectcraft-cli not found at {EC_CLI}")

    os.makedirs(OUT_DIR, exist_ok=True)
    out_png = os.path.join(OUT_DIR, "07_effectcraft_e2e.png")
    if os.path.exists(out_png):
        os.remove(out_png)

    with tempfile.TemporaryDirectory() as cfg_dir:
        env = dict(os.environ)
        env["EFFECTCRAFT_HELPERS"] = "1"
        env["EFFECTCRAFT_HELPER_PATH"] = exe
        env["EFFECTCRAFT_CONFIG_DIR"] = cfg_dir
        env["MOS_LANG"] = "zh"

        cmds = [
            {"command": "effect.helpers.scan", "params": {}},
            {"command": "comp.new", "params": {"name": "HalftoneTest", "width": 640, "height": 360, "duration": 1.0, "frameRate": 24}},
            {"command": "layer.newSolid", "params": {"name": "MidTone", "color": [0.62, 0.42, 0.32], "width": 640, "height": 360}},
            {"command": "effect.apply", "params": {"comp": "HalftoneTest", "layer": "#1", "effect": EFFECT}},
            {"command": "prop.set", "params": {"comp": "HalftoneTest", "layer": "#1", "path": "effects/#1/color_mode", "value": 1}},
            {"command": "prop.set", "params": {"comp": "HalftoneTest", "layer": "#1", "path": "effects/#1/网点与采样/frequency", "value": 42.0}},
            {"command": "renderQueue.add", "params": {"comp": "HalftoneTest", "format": "png", "timeSpan": "custom", "start": 0.0, "duration": 0.05, "output": out_png}},
            {"command": "renderQueue.render", "params": {"wait": True}},
        ]

        proc = subprocess.run(
            [EC_CLI, "--empty", "run", "--commands", "-"],
            input=json.dumps(cmds).encode("utf-8"),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=env,
            timeout=90,
        )
        stdout_s = proc.stdout.decode("utf-8", "replace")
        stderr_s = proc.stderr.decode("utf-8", "replace")
        assert proc.returncode == 0, f"CLI exit {proc.returncode}\nSTDOUT:\n{stdout_s}\nSTDERR:\n{stderr_s}"

        # EffectCraft may append frame suffix for PNG sequences; find actual output file.
        rendered_path = out_png
        if not os.path.exists(rendered_path):
            candidates = sorted(
                os.path.join(OUT_DIR, f)
                for f in os.listdir(OUT_DIR)
                if f.startswith("07_effectcraft_e2e") and f.endswith(".png")
            )
            assert candidates, f"no rendered PNG produced; stdout={stdout_s} stderr={stderr_s}"
            rendered_path = candidates[0]

        with open(rendered_path, "rb") as f:
            data = f.read()
        assert data[:8] == b"\x89PNG\r\n\x1a\n" and len(data) > 4096, f"invalid/tiny PNG: {len(data)} bytes"
        print(f"[OK] EffectCraft CLI E2E render passed: {rendered_path} ({len(data)} bytes)")


def main():
    exe = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "dist", "effectcraft-helper-mos-halftone")
    if not os.path.isfile(exe):
        raise SystemExit(f"Helper binary not found: {exe}")

    with tempfile.NamedTemporaryFile(delete=False) as tf:
        frames_path = tf.name
    try:
        validate_manifests(exe, frames_path)
        test_renders_and_visuals(exe, frames_path)
    finally:
        if os.path.exists(frames_path):
            os.remove(frames_path)

    test_effectcraft_e2e(exe)
    print("\nAll mos_halftone tests passed!")


if __name__ == "__main__":
    main()
