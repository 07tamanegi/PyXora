import os
import subprocess
import sys

import pytest
import pyxora as px


def _has_audio():
    """False when the extension was built with --no-default-features (no `audio` feature)."""
    try:
        px.audio.use_mock_backend(44100)
        return True
    except px.AudioError:
        return False


pytestmark = pytest.mark.skipif(not _has_audio(), reason="built without the `audio` feature")


@pytest.fixture(autouse=True)
def mock_audio():
    px.audio.strict = False
    px.audio.use_mock_backend(44100)
    px.audio.master_volume = 1.0
    px.world.clear()
    yield
    px.audio.stop_all()
    px.world.clear()
    px.audio.strict = False


# ---- sounds ---------------------------------------------------------------------------------

def test_sound_loads_and_reports_its_properties(wav):
    s = px.Sound(wav(seconds=0.5))
    assert s.duration == pytest.approx(0.5, abs=0.01) and s.sample_rate == 44100 and s.frames == 22050
    assert "Sound(" in repr(s)


def test_sound_errors(tmp_path):
    with pytest.raises(FileNotFoundError):
        px.Sound(str(tmp_path / "missing.wav"))
    bad = tmp_path / "bad.wav"
    bad.write_bytes(b"not audio")
    with pytest.raises(ValueError, match="decode"):
        px.Sound(str(bad))
    with pytest.raises(ValueError):
        px.Sound.from_bytes(b"garbage")


def test_same_file_is_cached(wav):
    f = wav()
    px.assets.clear_cache()
    before = px.assets.stats()["sound_decodes"]
    first = px.Sound(f)  # keep it alive: the cache holds weak references only
    second = px.Sound(f)
    assert px.assets.stats()["sound_decodes"] - before == 1 and first.frames == second.frames
    del first, second
    import gc
    gc.collect()
    px.Sound(f)
    assert px.assets.stats()["sound_decodes"] - before == 2, "freed assets are decoded again"


# ---- playback (mock clock: time moves only with advance) ------------------------------------

def test_position_follows_the_audio_clock_and_a_one_shot_ends(wav):
    p = px.audio.play(px.Sound(wav(seconds=1.0)))
    px.audio.advance(0.5)
    assert p.state == "playing" and p.playing and p.position == pytest.approx(0.5, abs=0.02)
    px.audio.advance(0.7)
    assert p.state == "stopped" and not p.playing


def test_loop_pause_resume_stop_seek(wav):
    snd = px.Sound(wav(seconds=0.5))
    p = px.audio.play(snd, loop=True)
    px.audio.advance(2.0)
    assert p.playing, "a looping sound does not end"
    p.pause()
    px.audio.advance(0.05)
    frozen = p.position
    px.audio.advance(0.5)
    assert p.state == "paused" and p.position == frozen
    p.resume()
    px.audio.advance(0.1)
    assert p.playing
    p.seek(0.25)
    px.audio.advance(0.01)
    assert p.position >= 0.25
    p.stop()
    px.audio.advance(0.05)
    assert p.state == "stopped"


def test_fade_out_reads_stopped_at_once_but_keeps_sounding_until_done(wav):
    p = px.audio.play(px.Sound(wav(seconds=2.0)))
    px.audio.advance(0.05)
    p.stop(fade=0.5)
    px.audio.advance(0.1)
    assert p.state == "stopped"
    pos = p.position
    px.audio.advance(0.1)
    assert p.position > pos, "still advancing while the fade-out runs"
    px.audio.advance(1.0)
    assert p.state == "stopped"


def test_pitch_and_volume_are_validated_and_applied(wav):
    snd = px.Sound(wav(seconds=4.0))
    fast = px.audio.play(snd, pitch=2.0, volume=0.5)
    slow = px.audio.play(snd, pitch=0.5)
    px.audio.advance(0.5)
    assert fast.position == pytest.approx(1.0, abs=0.06) and slow.position == pytest.approx(0.25, abs=0.04)
    assert fast.volume == 0.5 and fast.pitch == 2.0
    fast.volume = 0.1
    fast.pitch = 1.0
    assert (fast.volume, fast.pitch) == (pytest.approx(0.1), 1.0)
    for bad in [lambda: px.audio.play(snd, volume=-1), lambda: px.audio.play(snd, pitch=0),
                lambda: setattr(fast, "volume", float("nan")), lambda: setattr(fast, "pitch", -1),
                lambda: fast.stop(fade=-1), lambda: fast.seek(float("inf"))]:
        with pytest.raises(ValueError):
            bad()


def test_instances_are_independent_and_stop_all(wav):
    snd = px.Sound(wav(seconds=2.0))
    a = px.audio.play(snd)
    px.audio.advance(0.3)
    b = px.audio.play(snd)
    px.audio.advance(0.1)
    assert a.position > b.position + 0.2
    a.stop()
    px.audio.advance(0.05)
    assert a.state == "stopped" and b.playing
    px.audio.stop_all()
    px.audio.advance(0.05)
    assert b.state == "stopped"


def test_dropping_the_handle_does_not_stop_the_sound(wav):
    snd = px.Sound(wav(seconds=2.0))
    px.audio.play(snd)  # fire and forget
    p2 = px.audio.play(snd)
    px.audio.advance(0.2)
    assert p2.playing


def test_master_volume_validation():
    px.audio.master_volume = 0.5
    assert px.audio.master_volume == 0.5
    for bad in (-0.1, float("nan"), float("inf")):
        with pytest.raises(ValueError):
            px.audio.master_volume = bad


def test_advance_and_mock_validation():
    with pytest.raises(ValueError):
        px.audio.advance(-1)
    with pytest.raises(px.AudioError):
        px.audio.use_mock_backend(0)


# ---- AudioSource component ----------------------------------------------------------------

def test_audio_source_lifecycle(wav):
    snd = px.Sound(wav(seconds=1.0))
    e = px.Entity()
    e.add(px.AudioSource(snd, volume=0.5, loop=False))
    src = e.audio_source
    assert src is not None and e.has(px.AudioSource) and src.state == "stopped" and not src.playing
    src.play()
    px.audio.advance(0.3)
    assert src.playing and src.position == pytest.approx(0.3, abs=0.03)
    src.pause()
    px.audio.advance(0.05)
    assert src.state == "paused"
    src.resume()
    src.volume = 0.2
    src.loop = True
    assert (src.volume, src.loop) == (pytest.approx(0.2), True)
    assert src.sound.duration == pytest.approx(1.0, abs=0.01)
    src.play()  # restarts
    px.audio.advance(0.02)
    assert src.position < 0.1
    src.stop()
    px.audio.advance(0.05)
    assert src.state == "stopped"
    assert px.world.query(px.AudioSource) == [e]
    assert e.remove(px.AudioSource) and e.audio_source is None


def test_audio_source_autoplay_and_validation(wav):
    snd = px.Sound(wav(seconds=1.0))
    e = px.Entity()
    e.add(px.AudioSource(snd, autoplay=True))
    px.audio.advance(0.1)
    assert e.audio_source.playing
    with pytest.raises(ValueError):
        px.AudioSource(snd, volume=-1)
    with pytest.raises(ValueError):
        e.audio_source.volume = float("nan")
    with pytest.raises(ValueError):
        e.audio_source.stop(fade=-1)
    e.destroy()
    with pytest.raises(px.InvalidEntityError):
        e.audio_source


# ---- no audio device -----------------------------------------------------------------------

def run_without_a_device(code):
    # An empty ALSA config means "no devices at all", whatever the host has.
    env = dict(os.environ, ALSA_CONFIG_PATH="/dev/null", HOME="/nonexistent")
    return subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, env=env, timeout=60)


def test_without_a_device_the_game_keeps_running_and_warns_once(wav):
    f = wav()
    r = run_without_a_device(f"""
import pyxora as px
s = px.Sound({f!r})
assert px.audio.available is False and px.audio.error
p = px.audio.play(s)
q = px.audio.play(s)
assert p.state == q.state == "unavailable" and p.position == 0.0
p.pause(); p.stop(); p.volume = 0.5
e = px.Entity(); e.add(px.AudioSource(s, autoplay=True))
assert e.audio_source.state == "unavailable" and not e.audio_source.playing
print("OK")
""")
    assert r.returncode == 0 and "OK" in r.stdout, r.stdout + r.stderr
    assert r.stderr.count("audio is unavailable") == 1, "warn once, not on every play: " + r.stderr


def test_strict_mode_raises_when_there_is_no_device(wav):
    f = wav()
    r = run_without_a_device(f"""
import pyxora as px
px.audio.strict = True
try:
    px.audio.play(px.Sound({f!r}))
except px.AudioError as e:
    print("OK", e)
""")
    assert r.returncode == 0 and "OK audio is unavailable" in r.stdout, r.stdout + r.stderr
