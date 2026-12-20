"""Sprite throughput benchmark (spec §30).

    python benchmarks/sprites.py --count 10000 --seconds 10 [--bulk] [--offscreen-fraction 0.0]

Reports a result for *this* machine and configuration only; do not quote it as a
general guarantee. Build with `maturin develop --release` first.
"""
import argparse
import platform
import random
import statistics
import time

import pyxora as px


class Done(Exception):
    pass


def pct(values, p):
    v = sorted(values)
    return v[min(len(v) - 1, int(len(v) * p / 100))]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=10_000)
    ap.add_argument("--seconds", type=float, default=10.0)
    ap.add_argument("--warmup-frames", type=int, default=60)
    ap.add_argument("--width", type=int, default=1280)
    ap.add_argument("--height", type=int, default=720)
    ap.add_argument("--bulk", action="store_true", help="use px.draw_sprites() instead of per-sprite draw()")
    ap.add_argument("--textures", type=int, default=1, help="distinct textures (sprites alternate; >1 breaks batching)")
    ap.add_argument("--atlas", action="store_true",
                    help="pack the --textures images into ONE atlas texture and use Sprite(region=...)")
    ap.add_argument("--offscreen-fraction", type=float, default=0.0, help="share of sprites placed outside the view")
    ap.add_argument("--vsync", action="store_true")
    a = ap.parse_args()

    rng = random.Random(1234)
    game = px.Game(width=a.width, height=a.height, fps=0, vsync=a.vsync)
    colors = [(rng.randrange(256), rng.randrange(256), rng.randrange(256), 255) for _ in range(a.textures)]
    texs = [px.Texture.from_rgba(16, 16, bytes(c) * 256) for c in colors]
    if a.atlas:
        # One 16*N x 16 atlas holding the same N colours, drawn through regions.
        row = [bytes(t_rgba) for t_rgba in colors]
        atlas_rows = [b"".join(col * 16 for col in row) for _ in range(16)]
        atlas = px.Texture.from_rgba(16 * len(row), 16, b"".join(atlas_rows), filter="nearest")
    sprites = []
    for i in range(a.count):
        off = rng.random() < a.offscreen_fraction
        x = rng.uniform(a.width + 100, a.width + 2000) if off else rng.uniform(0, a.width - 16)
        pos = (x, rng.uniform(0, a.height - 16))
        if a.atlas:
            sprites.append(px.Sprite(atlas, position=pos, region=((i % len(row)) * 16, 0, 16, 16)))
        else:
            sprites.append(px.Sprite(texs[i % len(texs)], position=pos, z_index=0))

    frames, cpu, calls, t0 = [], [], 0, None
    n = 0

    @game.on_update
    def update(dt):
        for s in sprites:
            s.rotation += 90 * dt

    @game.on_draw
    def draw():
        nonlocal n, t0, calls
        if a.bulk:
            px.draw_sprites(sprites)
        else:
            for s in sprites:
                s.draw()
        n += 1
        if n > a.warmup_frames:
            st = game.stats  # stats of the previous frame
            if t0 is None:
                t0 = time.perf_counter()
            frames.append(st["frame_ms"])
            cpu.append(st["cpu_ms"])
            calls = st
            if time.perf_counter() - t0 >= a.seconds:
                raise Done()

    try:
        game.run()
    except Done:
        pass

    avg = statistics.fmean(frames)
    print(f"pyxora {px.__version__} | python {platform.python_version()} | {platform.platform()} | {platform.machine()}")
    print(f"sprites={a.count} textures={a.textures} offscreen={a.offscreen_fraction:.0%} res={a.width}x{a.height} "
          f"vsync={a.vsync} fps_cap=none mode={'bulk' if a.bulk else 'per-sprite'}{' atlas' if a.atlas else ''} frames={len(frames)}")
    print(f"avg FPS      : {1000 / avg:9.1f}")
    print(f"frame ms     : avg {avg:.2f} | p95 {pct(frames, 95):.2f} | p99 {pct(frames, 99):.2f}")
    print(f"cpu ms       : avg {statistics.fmean(cpu):.2f} (callbacks + render submit, excl. swap wait)")
    print(f"draw calls   : {calls['draw_calls']} | drawn {calls['sprites_drawn']} | culled {calls['sprites_culled']}")


if __name__ == "__main__":
    main()
