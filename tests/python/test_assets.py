import gc
import os
import time

import pytest
import pyxora as px

from conftest import write_png


@pytest.fixture(autouse=True)
def clean():
    px.assets.clear_cache()
    gc.collect()
    yield
    px.assets.clear_cache()


def decodes():
    return px.assets.stats()["texture_decodes"]


def test_same_file_shares_one_decoded_asset(png):
    f = png()
    a, b = px.Texture(f, filter="nearest"), px.Texture(f, filter="nearest")
    assert a is not b and a.id == b.id, "two Python objects, one decoded texture"
    st = px.assets.stats()
    assert (st["texture_misses"], st["texture_hits"], st["textures_alive"], st["texture_decodes"]) == (1, 1, 1, 1)


def test_filter_and_file_distinguish_assets(png):
    f, g = png("a.png"), png("b.png", rgba=(0, 255, 0, 255))
    ids = {px.Texture(f, "nearest").id, px.Texture(f, "linear").id, px.Texture(g, "nearest").id}
    assert len(ids) == 3


def test_assets_are_freed_with_their_last_user_and_reloaded_afterwards(png):
    f = png()
    first = px.Texture(f)
    first_id = first.id
    again = px.Texture(f)
    assert again.id == first_id
    del first, again
    gc.collect()
    assert px.assets.stats()["textures_alive"] == 0, "the cache must not keep unused assets alive"
    assert px.Texture(f).id != first_id


def test_a_sprite_keeps_its_texture_alive_and_batches_with_siblings(png):
    f = png()
    s1, s2 = px.Sprite(f), px.Sprite(f)
    gc.collect()
    assert px.assets.stats()["textures_alive"] == 1
    e = px.Entity()
    e.add(s1)
    del s1, s2
    gc.collect()
    assert px.assets.stats()["textures_alive"] == 1, "the entity's sprite component still uses it"
    e.destroy()
    gc.collect()
    assert px.assets.stats()["textures_alive"] == 0


def test_editing_a_file_reloads_it(png, tmp_path):
    f = png(width=4, height=4)
    old = px.Texture(f)
    write_png(f, 6, 6)
    new = px.Texture(f)
    assert old.size == (4, 4) and new.size == (6, 6) and old.id != new.id


def test_clear_cache_keeps_live_textures_working(png):
    f = png()
    live = px.Texture(f)
    px.assets.clear_cache()
    other = px.Texture(f)
    assert other.id != live.id and live.size == (8, 8)


def test_errors_for_missing_and_corrupt_files(tmp_path):
    with pytest.raises(FileNotFoundError):
        px.Texture(str(tmp_path / "nope.png"))
    bad = tmp_path / "bad.png"
    bad.write_bytes(b"not an image")
    with pytest.raises(ValueError, match="decode"):
        px.Texture(str(bad))
    with pytest.raises(FileNotFoundError):
        px.Texture(str(tmp_path))  # a directory


# ---- async --------------------------------------------------------------------------------

def test_async_load_finishes_and_matches_the_sync_cache(png):
    f = png(width=16, height=16)
    h = px.assets.load_texture_async(f, "nearest")
    assert h.wait(10) is True and h.ready and h.done and not h.failed and h.error is None
    assert h.texture.size == (16, 16)
    assert px.Texture(f, "nearest").id == h.texture.id, "sync load hits the async result"
    again = px.assets.load_texture_async(f, "nearest")
    assert again.ready, "a cached file is ready immediately"


def test_concurrent_async_requests_for_one_file_decode_once(png):
    f = png(width=64, height=64)
    before = px.assets.stats()["texture_decodes"]
    hs = [px.assets.load_texture_async(f) for _ in range(8)]
    assert px.assets.wait_all(hs, timeout=10) is True
    assert len({h.texture.id for h in hs}) == 1
    assert px.assets.stats()["texture_decodes"] - before == 1, "one decode for eight requests"


def test_async_failures_are_reported_not_lost(tmp_path):
    missing = px.assets.load_texture_async(str(tmp_path / "gone.png"))
    assert missing.done and missing.failed and "not found" in missing.error
    with pytest.raises(px.AssetError, match="not found"):
        missing.texture
    junk = tmp_path / "junk.png"
    junk.write_bytes(b"junk")
    h = px.assets.load_texture_async(str(junk))
    assert h.wait(10) and h.failed and "decode" in h.error
    with pytest.raises(px.AssetError):
        h.texture


def test_wait_all_accepts_mixed_handles_and_validates(png, wav):
    hs = [px.assets.load_texture_async(png()), px.assets.load_sound_async(wav())]
    assert px.assets.wait_all(hs, timeout=10) is True
    assert hs[1].sound.duration == pytest.approx(1.0, abs=0.01)
    assert px.assets.wait_all([]) is True
    with pytest.raises(ValueError):
        px.assets.wait_all(["nope"])
    with pytest.raises(ValueError):
        px.assets.wait_all(hs, timeout=-1)
    with pytest.raises(ValueError):
        hs[0].wait(float("nan"))


def test_many_async_loads_in_parallel(png, tmp_path):
    paths = [write_png(tmp_path / f"p{i}.png", 32, 32, (i, i, i, 255)) for i in range(24)]
    hs = [px.assets.load_texture_async(p) for p in paths]
    assert px.assets.wait_all(hs, timeout=30) is True
    assert all(h.ready for h in hs) and len({h.texture.id for h in hs}) == 24
    assert px.assets.stats()["loading"] == 0
