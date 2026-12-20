"""Audio inside the game loop. Works with or without an audio device."""
import math
import os
import struct
import sys
import tempfile
import wave

import pyxora as px

path = os.path.join(tempfile.mkdtemp(), "tone.wav")
with wave.open(path, "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(44100)
    w.writeframes(b"".join(struct.pack("<h", int(8000 * math.sin(2 * math.pi * 440 * i / 44100))) for i in range(22050)))

game = px.Game(width=200, height=100, fps=60, vsync=False)
sound = px.Sound(path)
emitter = px.Entity()
emitter.add(px.AudioSource(sound, loop=True))
shot = {"pb": None, "n": 0}


class Done(Exception):
    pass


@game.on_update
def update(dt):
    shot["n"] += 1
    n = shot["n"]
    if n == 5:
        shot["pb"] = px.audio.play(sound, volume=0.3)
        emitter.audio_source.play()
    elif n == 30:
        valid = {"playing", "stopped", "unavailable"}
        if shot["pb"].state not in valid or emitter.audio_source.state not in valid | {"paused"}:
            print("FAIL: unexpected states", shot["pb"].state, emitter.audio_source.state)
            sys.exit(1)
        emitter.destroy()          # must stop its sound without error
    elif n == 40:
        px.audio.stop_all()
        print(f"OK audio in loop: available={px.audio.available} playback={shot['pb'].state}")
        raise Done()


try:
    game.run()
except Done:
    pass
