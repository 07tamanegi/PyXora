"""Physics step cost without a window (spec §9, §30).

    python benchmarks/physics.py --count 2000 --scenario pile|sparse|one-cell

pile     bodies fall into a walled arena and pile up (many contacts)
sparse   bodies spread out with no contacts (broad-phase overhead only)
one-cell every body in one grid cell: worst case for the spatial hash (all pairs are candidates)

Reports results for *this* machine only. Build with `maturin develop --release` first.
"""
import argparse
import platform
import random
import statistics
import time

import pyxora as px

DT = 1 / 60


def build(count, scenario, rng):
    px.world.clear()
    px.physics.reset()
    W, H = 1200.0, 700.0
    if scenario == "pile":
        for pos, size in [((W / 2, H + 10), (W + 40, 20)), ((-10, H / 2), (20, H * 2)), ((W + 10, H / 2), (20, H * 2))]:
            e = px.Entity(position=pos)
            e.add(px.BoxCollider(*size, origin=(0.5, 0.5)))
        for i in range(count):
            e = px.Entity(position=(rng.uniform(20, W - 20), rng.uniform(-H * 3, H * 0.5)))
            e.add(px.CircleCollider(5) if i % 2 else px.BoxCollider(10, 10, origin=(0.5, 0.5)))
            e.add(px.Rigidbody(restitution=0.2))
    elif scenario == "sparse":
        px.physics.gravity = (0, 0)
        side = int(count ** 0.5) + 1
        for i in range(count):
            e = px.Entity(position=((i % side) * 40.0, (i // side) * 40.0))
            e.add(px.CircleCollider(5))
            e.add(px.Rigidbody(velocity=(rng.uniform(-5, 5), rng.uniform(-5, 5))))
    else:  # one-cell
        px.physics.gravity = (0, 0)
        px.physics.cell_size = 10_000  # explicit: forces every body into one cell
        for i in range(count):
            e = px.Entity(position=(rng.uniform(0, 5000), rng.uniform(0, 5000)))
            e.add(px.CircleCollider(2))
            e.add(px.Rigidbody())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=2000)
    ap.add_argument("--scenario", choices=["pile", "sparse", "one-cell"], default="pile")
    ap.add_argument("--warmup", type=int, default=240)
    ap.add_argument("--steps", type=int, default=120)
    a = ap.parse_args()

    build(a.count, a.scenario, random.Random(3))
    for _ in range(a.warmup):
        px.physics.step(DT)
    times, events = [], 0
    for _ in range(a.steps):
        t = time.perf_counter()
        events += len(px.physics.step(DT))
        times.append((time.perf_counter() - t) * 1000)
    times.sort()
    print(f"pyxora {px.__version__} | python {platform.python_version()} | {platform.platform()} | {platform.machine()}")
    print(f"scenario={a.scenario} bodies={a.count} warmup={a.warmup} steps={a.steps}")
    print(f"step ms: avg {statistics.fmean(times):.2f} | median {statistics.median(times):.2f} | "
          f"p95 {times[int(len(times) * .95)]:.2f} | max {times[-1]:.2f}   (budget at 60 Hz: 16.67 ms)")
    print(f"events in measured steps: {events}")


if __name__ == "__main__":
    main()
