"""Texture loading: synchronous decode vs the background loader (spec §11, §30).

    python benchmarks/assets.py --count 48 --size 1024

The point of the async loader is that the *calling thread* is not blocked while images decode,
not that decoding gets faster: total time depends on how many CPU cores you have.
Reports results for this machine only.
"""
import argparse
import os
import platform
import random
import struct
import tempfile
import time
import zlib

import pyxora as px


def write_png(path, size, rng):
    # Noisy rows so zlib has real work to do (flat images would decode instantly).
    row = bytes(rng.randrange(256) for _ in range(size * 4))
    raw = b"".join(b"\x00" + row[i % 64:] + row[:i % 64] for i in range(size))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw, 1)) + chunk(b"IEND", b""))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=48)
    ap.add_argument("--size", type=int, default=1024)
    a = ap.parse_args()
    rng = random.Random(5)
    d = tempfile.mkdtemp()
    paths = []
    for i in range(a.count):
        p = os.path.join(d, f"img{i}.png")
        write_png(p, a.size, rng)
        paths.append(p)
    mb = sum(os.path.getsize(p) for p in paths) / 1e6

    px.assets.clear_cache()
    t = time.perf_counter()
    keep = [px.Texture(p) for p in paths]
    sync_s = time.perf_counter() - t
    del keep
    px.assets.clear_cache()

    t = time.perf_counter()
    handles = [px.assets.load_texture_async(p) for p in paths]
    submit_ms = (time.perf_counter() - t) * 1000          # time the calling thread was blocked
    # While the workers decode, the main thread stays free: count how much of its own work fits in.
    ticks, t1 = 0, time.perf_counter()
    while not all(h.done for h in handles):
        ticks += 1
        time.sleep(0)
    wait_s = time.perf_counter() - t1
    total_s = time.perf_counter() - t
    assert all(h.ready for h in handles)
    cached = time.perf_counter()
    again = [px.assets.load_texture_async(p) for p in paths]
    cached_ms = (time.perf_counter() - cached) * 1000
    assert all(h.ready for h in again)

    print(f"pyxora {px.__version__} | python {platform.python_version()} | {platform.platform()} | cores={os.cpu_count()}")
    print(f"{a.count} PNG files, {a.size}x{a.size}, {mb:.1f} MB on disk")
    print(f"sync   : {sync_s * 1000:8.0f} ms   (calling thread blocked for all of it)")
    print(f"async  : {total_s * 1000:8.0f} ms total, calling thread blocked {submit_ms:.2f} ms to submit; "
          f"main loop ran {ticks} iterations while waiting")
    print(f"cached : {cached_ms:8.2f} ms for {a.count} already-loaded files")


if __name__ == "__main__":
    main()
