"""Moving many ECS entities every frame: per-entity access vs the bulk API (spec §5.6, §30).

    python benchmarks/entities.py --count 10000 --mode per-entity|bulk|spawn-only

Reports results for *this* machine only. Build with `maturin develop --release` first.
"""
import argparse
import platform
import random
import statistics
import time

import pyxora as px


class Done(Exception):
    pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=10_000)
    ap.add_argument("--seconds", type=float, default=6.0)
    ap.add_argument("--warmup-frames", type=int, default=60)
    ap.add_argument("--mode", choices=["per-entity", "bulk", "static"], default="per-entity")
    a = ap.parse_args()

    rng = random.Random(7)
    game = px.Game(width=1280, height=720, fps=0, vsync=False)
    tex = px.Texture.from_rgba(16, 16, bytes((200, 120, 40, 255)) * 256)
    t_spawn = time.perf_counter()
    entities = px.world.spawn_many(
        [(rng.uniform(0, 1264), rng.uniform(0, 704)) for _ in range(a.count)], sprite=px.Sprite(tex)
    )
    spawn_ms = (time.perf_counter() - t_spawn) * 1000
    speeds = [rng.uniform(-60, 60) for _ in range(a.count)]
    positions = px.world.positions(entities)

    frames, cpu, n, t0 = [], [], 0, None

    @game.on_update
    def update(dt):
        nonlocal positions
        if a.mode == "per-entity":
            for e, v in zip(entities, speeds):
                e.transform.x += v * dt
        elif a.mode == "bulk":
            positions = [(x + v * dt, y) for (x, y), v in zip(positions, speeds)]
            px.world.set_positions(entities, positions)

    @game.on_draw
    def draw():
        nonlocal n, t0
        px.world.draw()
        n += 1
        if n > a.warmup_frames:
            if t0 is None:
                t0 = time.perf_counter()
            st = game.stats
            frames.append(st["frame_ms"])
            cpu.append(st["cpu_ms"])
            if time.perf_counter() - t0 >= a.seconds:
                raise Done()

    try:
        game.run()
    except Done:
        pass

    print(f"pyxora {px.__version__} | python {platform.python_version()} | {platform.platform()} | {platform.machine()}")
    print(f"entities={a.count} mode={a.mode} res=1280x720 vsync=off frames={len(frames)} "
          f"spawn_many={spawn_ms:.1f}ms")
    print(f"cpu ms/frame (callbacks + render submit, excl. swap wait): avg {statistics.fmean(cpu):.2f} "
          f"| median {statistics.median(cpu):.2f}")
    print(f"frame ms: avg {statistics.fmean(frames):.2f}")


if __name__ == "__main__":
    main()
