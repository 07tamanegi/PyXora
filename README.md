# Pyxora

Fast 2D game library for Python, powered by Rust.

> **Status: v0.8 (early development).** Implemented: window, game loop, GIL
> management, OpenGL 3.3 Core rendering, textures, sprites, a camera, batching,
> instanced drawing, visibility culling, keyboard / mouse / gamepad input, an
> event system, a hybrid ECS, 2D physics, sprite-sheet animation, audio, scenes,
> an asset cache with background loading, tile maps, text / fonts and a UI toolkit.
> Wheels, CI/CD and compatibility testing (v0.9) are still ahead; nothing here has been
> run on macOS yet. The full design is in the
> specification; features described there are not implemented unless listed here.

## Implemented

- Window creation (winit) with a Rust-owned event loop on the main thread
- Fixed 60 Hz update + per-frame update, delta time clamped to 0.25 s
- FPS cap (`fps=0` = uncapped)
- GIL released while the loop waits; acquired only around Python callbacks
- OpenGL 3.3 Core renderer (glow) behind a `GraphicsBackend` abstraction
- `Texture` (PNG/JPEG or raw RGBA; `linear`/`nearest` filtering). CPU data is separate from the GPU copy, which the renderer creates lazily and frees through a destroy queue
- `Sprite`: position, size, scale, rotation (degrees, clockwise), origin, tint/alpha, `z_index`
- Draw order: z-index ascending, ties in call order. Batching only merges *consecutive* sprites with the same texture, so it never changes the result
- Instanced drawing: one static quad + one 64-byte record per sprite, uploaded once per frame
- Visibility culling: sprites fully outside the camera view are dropped before sorting and upload (rotated sprites and rotated/zoomed cameras are handled conservatively)
- `Sprite(region=(x, y, w, h))` draws a sub-rectangle of a texture, so one atlas texture can serve many sprites
- `px.draw_sprites(list)` submits many sprites with one call
- `game.stats`: `draw_calls`, `sprites_submitted/drawn/culled`, `cpu_ms`, `frame_ms` of the last frame
- `Camera`: `position` (world point at screen centre), `zoom`, `rotation`
- Coordinates: pixels, origin top-left, Y down
- Input: `px.key`, `px.mouse`, `px.gamepad` (see below)
- Event system: `@game.on("key_pressed")`, `game.on_event(cb)`
- Callback error policy: `on_error="stop"` (re-raise from `run()`) or `"continue"` (print and keep going)

## Example

```python
import pyxora as px

game = px.Game(width=1280, height=720, title="My Game", fps=144)

sprite = px.Sprite("assets/player.png", position=(100, 100))

@game.on_update
def update(dt):
    sprite.x += 300 * dt

@game.on_draw
def draw():
    sprite.draw()  # only valid inside on_draw

game.run()
```

## Build from source

```bash
python -m venv .venv && source .venv/bin/activate
pip install maturin pytest
maturin develop
pytest          # window tests need xvfb-run, ImageMagick and xdotool on Linux
cargo test
```

## Entities (hybrid ECS)

```python
player = px.Entity(position=(100, 100))
player.add(px.Sprite("assets/player.png"))
player.add(px.BoxCollider(32, 32))

player.transform.x += 300 * dt        # live view of the component data
player.sprite.alpha = 0.5

@game.on_draw
def draw():
    px.world.draw()                    # draws every visible entity sprite

player.destroy()
```

Python gets an object-oriented API; the data lives in a Rust ECS (sparse-set storage: contiguous
component arrays, O(1) add/remove).

- **Handles, not owners.** A Python `Entity` holds only an id (index + generation); the world owns the
  entity and its components. Letting the Python object go out of scope does **not** destroy the entity
  — call `entity.destroy()` or `px.world.clear()`.
- **Stale handles are detected.** After `destroy()`, any use of the handle (or of a `transform` /
  `sprite` view taken earlier) raises `px.InvalidEntityError`, even if another entity has since reused
  the same slot. `entity.alive` never raises. Destroying twice raises.
- **`entity.add(px.Sprite(...))` copies the sprite's appearance** (texture, size, scale, origin, tint,
  region, z-index). The sprite's own position/rotation are ignored: the entity's `Transform` decides.
  Editing the original `Sprite` later does not affect the entity. Adding a component of a type the
  entity already has replaces it.
- **Draw order:** z-index ascending; equal z-indices draw in the order the `Sprite` components were
  added. `px.world.draw()` and standalone `Sprite.draw()` calls interleave in call order.
- **Components available:** `Transform` (every entity has one), `Sprite`, `BoxCollider`,
  `CircleCollider`, `Rigidbody`. `Animation` and `AudioSource` arrive with their versions; the camera
  is `game.camera`.
- **Bulk API** (fewer Python/Rust crossings): `px.world.spawn_many(positions, sprite=)`,
  `px.world.positions(entities)`, `px.world.set_positions(entities, positions)` (all-or-nothing),
  `px.world.query(px.Sprite)`, `px.world.entities()`.
- One default world (`px.world`) for now; scenes come in v0.7. Everything runs on the main thread.
- Not done: Archetype ECS (spec §5.1 defers it to profiling), multiple worlds.

## Tile maps

```python
sheet = px.SpriteSheet(px.Texture("tiles.png", filter="nearest"), 16, 16)
level = px.TileMap.from_csv(sheet, open("level1.csv").read(), tile_size=(32, 32))
level.solid = [0, 1, 2]            # tile ids that block
level.build_colliders()            # static colliders for the physics

@game.on_draw
def draw():
    level.draw()                   # only the tiles inside the camera view are submitted
```

- Tile ids are the sheet's frame numbers (row by row); `-1` is empty. `from_rows`, `from_csv`, `set`,
  `fill`, `fill_rect` (clipped to the map), `set_many` (all-or-nothing) and `to_rows` build and edit maps.
- **Culling.** A 200x40 map (8,000 tiles) with a 960x540 view draws ~75 tiles; a 5000x5000 map (25 million
  tiles) costs the same as a screenful. Edge and corner tiles that are partly visible are included.
- **No seams.** Fractional tile sizes, camera positions, zoom and a rotated camera were checked on screen:
  no background shows between tiles. Use `filter="nearest"` on the tileset to avoid bleeding between
  neighbouring tiles of an atlas.
- `world_to_tile`, `tile_to_world`, `tile_at` and `is_solid_at` convert between world and tile coordinates.
- `build_colliders()` merges solid tiles into as few rectangles as possible (greedy rows, then stacking
  identical runs; 8,000 tiles became 50 colliders in the example). The rectangles exactly cover the solid
  tiles and never overlap (checked on random maps). Re-run it after editing the map, destroying the old ones.
- Not done: animated tiles, tile flipping / rotation, isometric / hex grids, Tiled (TMX) import, chunked
  streaming of maps that do not fit in memory.

## Text and fonts

```python
px.draw_text("Score 120", (20, 20), size=24, color=(1, 1, 0))      # built-in pixel font
jp = px.Font("/path/to/NotoSansJP.ttf")                             # any TrueType / OpenType font
px.draw_text("日本語のテキスト", (20, 60), size=28, font=jp, max_width=300)
w, h = jp.measure("日本語", size=28)
px.draw_rect(10, 10, 200, 40, (0, 0, 0, 0.6)); px.draw_rect_outline(10, 10, 200, 40, (1, 1, 1))
```

- `px.Font.default()` is a built-in 8x8 pixel font (ASCII, Latin-1, Greek, box drawing, Hiragana), needs no
  file and scales to any size. **It has no Katakana and no Kanji**: use a TrueType font for those. No font is
  bundled with Pyxora, so there is no font licence to carry; supply your own.
- TrueType glyphs are rasterised on demand into an atlas (256 px, doubling to 4096 px). Rendering has **no
  shaping**: no ligatures, no right-to-left text, no combining marks. Text is laid out left to right with
  kerning, `\n`, word wrap (`max_width`; long words are split) and `left` / `center` / `right` alignment.
- Drawing functions only work inside `on_draw`. By default (`screen=True`) they draw in window pixels on top
  of the world, ignoring the camera, with positions rounded to whole pixels; `screen=False` draws in world
  space. `Sprite.draw(screen=True)` does the same for images (HUD icons).
- A missing glyph is drawn as `?` (pixel font) or the font's own "missing" glyph; a glyph set larger than
  a 4096x4096 atlas raises `RuntimeError`. Not done: bold / italic synthesis, outlines and shadows, rich text,
  signed-distance-field rendering, text input events.

## User interface

```python
from pyxora import ui

panel = ui.Panel(20, 20, 240, 150, layout="vertical", padding=10, spacing=8)
panel.add(ui.Label("Volume"))
panel.add(ui.Slider(width=220, on_change=lambda s: setattr(px.audio, "master_volume", s.value)))
panel.add(ui.Button("Quit", width=220, on_click=lambda b: game.stop()))
ui.add(panel)
ui.add(ui.Label("v0.8", -10, -10, anchor="bottom-right"))      # stays in the corner when the window is resized

@game.on_draw
def draw():
    px.world.draw()
    ui.draw()
```

- Widgets: `Panel` (container, optional vertical / horizontal stacking), `Label`, `Button`, `Slider`,
  `Checkbox`, `ProgressBar`. Positions use **anchors** (nine of them) relative to the parent or the window.
- **Input is event driven** and routed to the UI before your own handlers. A button clicks only if the mouse
  is pressed *and* released on it; a slider keeps the drag even when the cursor leaves it. In your own
  `mouse_pressed` handler, `ui.wants_mouse()` tells you the cursor is over the UI so you can ignore the click.
- UI is drawn in screen space on top of everything, whatever the z-index of world sprites.
- Not done: keyboard focus and tab navigation, **text input fields**, scrolling containers, drag and drop,
  themes beyond per-widget colours, automatic text clipping inside a widget. Widgets are pure Python on top of
  `draw_rect` / `draw_text`, so very large UIs (thousands of widgets) will cost Python time every frame.

## Assets

```python
tex = px.Texture("hero.png")                         # decoded once per file, then shared
h = px.assets.load_texture_async("level2.png")       # decode on a worker thread
snd = px.assets.load_sound_async("music.ogg")
px.assets.wait_all([h, snd], timeout=10)             # or poll h.ready each frame
sprite = px.Sprite(h.texture)
```

- **Shared and de-duplicated.** Loading one file several times (`Texture(path)`, `Sprite(path)`,
  `px.assets.load_*`) returns the *same* decoded asset (`texture.id` is equal), so sprites built from one
  path share a GPU texture and batch into one draw call.
- **Lifetime.** The cache holds weak references only: an asset is freed with its last user (a texture,
  sprite, entity or playback) and its GPU copy is released on the render thread. There is no "unload"
  call and no leak from forgotten entries. `px.assets.clear_cache()` makes later loads decode again.
- **Edited files are re-read:** the cache key includes the file's size and modification time.
- **Background loading** (spec §11.5): worker threads only read and decode; they never touch OpenGL or
  Python objects. The GPU upload happens later on the main thread, the first time a texture is drawn.
  Concurrent requests for one file share a single decode. Failures are never lost: `handle.failed`,
  `handle.error`, and `handle.texture` raises `px.AssetError`.
- `px.assets.stats()` reports cache hits/misses, **actual decodes**, live entries and loads in flight.
- Not done: fonts and shaders as assets, a texture atlas packer, streaming of large files.

## Animation

```python
sheet = px.SpriteSheet(px.Texture("hero.png"), 32, 32)          # grid of 32x32 frames
hero = px.Entity((100, 100))
hero.add(px.Sprite(sheet.texture))
hero.add(px.Animator({
    "idle": px.Clip(sheet.row(0), fps=8),
    "attack": px.Clip(sheet.row(1), fps=14, mode="once"),
}))
hero.animator.play("attack")

@game.on("animation_finished")
def done(e):
    e.entity.animator.play("idle")
```

- An `Animator` drives the entity's `Sprite.region` (and, with `resize=True`, its size to the frame size)
  once per frame, after `on_update`. Modes: `loop`, `once` (holds the last frame, then sends one
  `animation_finished` event with `e.entity` and `e.clip`), `ping_pong`. `speed` scales time; time is
  kept in `f64`, so a long session does not drift.
- `play(name)` on the running clip does nothing (use `restart=True`); a finished `once` clip starts over.
- A frame outside the texture is **an error, not ignored**: the animation stops and a message is printed
  (`px.world.update_animations` raises `ValueError`).
- `px.world.update_animations(dt)` steps animations by hand for tools and headless tests.
- Not done: tweening / property animation, per-frame events, animation blending.

## Audio

```python
snd = px.Sound("jump.wav")                       # WAV, OGG Vorbis, MP3, FLAC (decoded into memory)
pb = px.audio.play(snd, volume=0.8, loop=False, pitch=1.0)
pb.pause(); pb.resume(); pb.stop(fade=0.5); pb.position
px.audio.master_volume = 0.5

e.add(px.AudioSource(snd, loop=True, autoplay=True))     # owned by the entity
```

- Playback uses [Kira](https://github.com/tesselode/kira) through cpal (ALSA on Linux, CoreAudio on
  macOS). The device is opened on first use.
- **No audio device is not a crash.** `px.audio.available` is False, a warning is printed **once**, and
  `play()` returns a playback whose `state` is `"unavailable"`. Set `px.audio.strict = True` to raise
  `px.AudioError` instead.
- `play()` is fire-and-forget: dropping the returned `Playback` does **not** stop the sound.
  An `AudioSource` is different: destroying the entity, removing the component or replacing it stops
  its sound.
- `Playback.state` follows the request: after `stop(fade=1)` it reads `"stopped"` while the fade-out is
  still audible.
- `px.audio.use_mock_backend()` + `px.audio.advance(seconds)` run a silent engine whose clock you
  control, for deterministic tests.
- Not done: streaming of long music files (everything is decoded into memory), positional / spatial
  audio (`AudioSource` volume does not depend on position), effects, mixer tracks, realtime thread
  priority. Audio is a cargo feature (`audio`, on by default).

## Scenes

```python
def build(scene):
    scene.create((100, 100), px.Sprite("player.png"), px.Rigidbody())
    scene.create((400, 500), px.BoxCollider(800, 20))

level = px.Scene("level1", build, on_unload=lambda s: print("bye"))
px.scenes.switch(level)       # unloads the current scene first, then builds this one
level.draw()                  # only this scene's sprites (px.world.draw() draws all scenes)
```

A `Scene` is a named group of entities with a lifecycle: `unload()` destroys the entities that are still
alive and calls `on_unload`. It is a Python-level bookkeeping object on top of the global world, not a
separate world. If `build` raises, everything it created is destroyed again, so a failed load leaves
nothing behind. Switching is immediate: do not switch from inside a loop over the old scene's entities.
Not done: saving / loading scenes from files, multiple simultaneous worlds.

## Physics

```python
px.physics.gravity = (0, 980)                       # default; px/s^2, +y is down

floor = px.Entity(position=(500, 600))
floor.add(px.BoxCollider(1000, 20, origin=(0.5, 0.5)))   # collider without Rigidbody = static

ball = px.Entity(position=(500, 100))
ball.add(px.CircleCollider(12))
ball.add(px.Rigidbody(restitution=0.6, friction=0.4))     # dynamic by default

@game.on("collision_enter")
def hit(e):
    print(e.entity, e.other, e.normal)

ball.rigidbody.apply_impulse(0, -400)
px.physics.overlap_box(0, 0, 100, 100)              # entities touching a region
```

The simulation steps at 60 Hz **right after `on_fixed_update`** (spec §6.3/§9.4), so set velocities,
forces and impulses there.

- **Bodies.** `Rigidbody(body_type="dynamic" | "kinematic" | "static", mass, gravity_scale, friction,
  restitution, velocity)`. Dynamic bodies feel gravity, forces and collisions; kinematic bodies move by
  `velocity` only and push dynamic bodies; static bodies (and colliders without a Rigidbody) never move.
  Friction combines as `sqrt(a * b)`, restitution as `max(a, b)`. Bounces slower than 30 px/s are
  suppressed so resting bodies do not jitter.
- **Colliders.** One per entity. `BoxCollider(width, height, offset, origin, trigger)` — its top-left is
  `position + offset - origin * size`; the default `origin=(0, 0)` matches a default `Sprite`, so give a
  centred sprite and its collider the same `origin=(0.5, 0.5)`. `CircleCollider(radius, offset, trigger)` is
  centred at `position + offset`. The Transform's scale scales colliders (circles use the larger axis);
  **rotation is ignored**.
- **Triggers** (`trigger=True`) report overlaps but never push anything.
- **Collision events**: `collision_enter` / `collision_exit` (solid) and `trigger_enter` / `trigger_exit`.
  Each event names the two entities as `e.entity` and `e.other`. The order inside a pair is stable but
  **not meaningful** (it follows slot index, not creation order), so identify yours with
  `e.involves(player)` and `e.other_than(player)`. `e.normal` (enter only) points from `entity` to `other`. They are queued like other events and delivered at the start of the **next**
  frame. If an entity is destroyed mid-contact, no exit event is sent for it (the handle would be invalid).
  `px.physics.contacts(entity)` lists current overlaps as of the last step.
- **Interpolation.** Moving bodies are drawn between their last two physics positions, so 144 FPS
  rendering is smooth with 60 Hz physics. Assigning `transform.position` (or `set_positions`) is a
  teleport and restarts the interpolation.
- **Queries**: `px.physics.overlap_point / overlap_box / overlap_circle` (use a spatial hash that is
  rebuilt only when something changed).
- **Broad phase.** `px.physics.cell_size` is `None` (automatic) by default: the grid cell is 3x the median
  body size, so a huge floor does not distort it. Set a number to override it. The setting only affects speed,
  never which collisions are found (checked against a brute-force test).
- `px.physics.step(dt)` advances the simulation by hand and returns the events; it exists for tools and
  deterministic headless tests. The simulation is deterministic: the same inputs give identical results.

**Limits of this version** (be aware before building on it):

- No rotation or torque; no SAT yet, so no rotated boxes or polygons (spec §9.3 step 6). I implemented
  the collision events (step 7) before SAT because they are needed to use the system at all.
- **No continuous collision detection:** a body that moves further than its own size in one step can pass
  through a thin wall (tested: 400 px/s against a 20 px wall is fine).
- No sleeping, no collision layers / masks, no joints, no raycasts.
- Stacking is stable for small stacks (3 boxes tested), not for tall piles.
- The solver is a simple sequential-impulse scheme; it is not a substitute for a mature physics engine.

## Input

```python
px.key.is_down("D")          # held
px.key.is_pressed("Space")   # went down this frame
px.key.is_released("Space")  # went up this frame
px.mouse.position            # (x, y) in window pixels, origin top-left
px.mouse.is_pressed("left")  # also: delta, wheel
game.camera.screen_to_world(*px.mouse.position)
px.gamepad.axis("left_x")    # needs a connected pad: px.gamepad.connected()
```

- Keys are **physical positions** (WASD works on any layout). Names are case-insensitive and
  ignore `_`/`-`: `"left_shift"`, `"Esc"`, `"F5"`. `"Shift"`, `"Ctrl"` and `"Alt"` match either side.
  `px.key.names()` lists them. An unknown name raises `ValueError` instead of silently returning `False`.
- `is_pressed` / `is_released` are **context-aware**: inside `on_fixed_update` they report a press
  exactly once even if no fixed step ran in the frame it happened (e.g. at 144 fps) or two ran
  (e.g. at 30 fps); everywhere else they refer to the current frame. A tap shorter than one frame
  is never lost.
- OS key auto-repeat never produces another press. Losing window focus releases all keys and buttons.
- Stick Y is positive **downwards** (like screen coordinates). Sticks below 0.1 read 0.
- Mouse wheel is in lines, positive = up.

### Events

```python
@game.on("key_pressed", "mouse_pressed")
def handler(e):
    print(e.type, e.key, e.button, e.x, e.y, e.time)
```

Types: `key_pressed`, `key_released`, `mouse_pressed`, `mouse_released`, `mouse_moved`,
`mouse_wheel`, `window_resized`, `focus_changed`. Fields that do not apply are `None`.

Delivery rules (these settle the open items of spec §27.3):

| Item | Rule |
|---|---|
| Timestamp | seconds since the loop started, taken when the OS reported the event |
| Delivery | once per frame, after input is updated and before fixed updates |
| Order | FIFO, as reported by the OS |
| Duplicates | key auto-repeat is ignored; consecutive `mouse_moved` events are merged (last position, summed delta) |
| Discard | queue holds 4096 events; when full the **oldest** is dropped and a warning is printed at exit |
| Overload / recursion | at most 1024 events per frame (the rest wait for the next frame); events raised while handling events are delivered next frame |

An exception in a handler follows the `on_error` policy like any other callback.

## Performance notes

Measured with `benchmarks/sprites.py` on **one specific machine**: a single-core Linux
x86_64 sandbox using Mesa llvmpipe (software OpenGL), 1280x720, vsync off, Python 3.12,
release build, 10,000 sprites. These numbers say little about real GPUs and are not a
guarantee; run the script on your own hardware.

| Case | Draw calls | CPU ms/frame | Avg FPS |
|---|---|---|---|
| 1 texture, all visible | 1 | ~5.7 | ~20 (software rasteriser bound) |
| 1 texture, 90% off-screen (culled) | 1 | ~2.0 | ~131-139 |
| 8 textures **alternating** | 10,000 | ~195-233 | ~4-5 |
| same 8 images packed in an **atlas** (`region=`) | 1 | ~6-8 | ~19-23 |

Physics (`benchmarks/physics.py`, `px.physics.step` without a window, same single-core machine, release build,
60 Hz budget = 16.7 ms per step). v0.8 optimised the broad phase after profiling; "before" is v0.6/v0.7:

| Scenario | Bodies | Before (avg) | After (avg) |
|---|---|---|---|
| spread out, no contacts | 2,000 | 0.38 ms | 0.25 ms |
| spread out, no contacts | 10,000 | 2.14 ms | 1.45 ms |
| falling into a pile (many contacts) | 500 | 0.63 ms | 0.42 ms |
| falling into a pile | 2,000 | 9.8 ms | 4.9 ms |
| falling into a pile | 5,000 | **45 ms** (over budget) | **8.3 ms** |
| every body forced into one cell (`cell_size=10_000`, artificial worst case) | 500 / 2,000 | 0.92 / 17.5 ms | 0.47 / 15.0 ms |

What the profile of the 5,000-body pile showed (36 ms in one measured run): candidate-pair generation 30 %,
collision-event bookkeeping 19 %, narrow phase 17 %, solver 15 %. The causes and fixes: the fixed 64 px grid
was far larger than the 10 px bodies, so most candidate pairs did not touch (now the cell size is chosen
automatically, 3x the median body size; the factor was picked from a measured sweep); pairs were sorted and
de-duplicated (now each pair is produced once, from the first cell the two bodies share); the maps used the
default SipHash (now a cheap hash, since the keys are engine-generated); and two maps were built where one
sufficed. Results are checked against a brute-force collision test, and simulations remain bit-for-bit
deterministic. Timings on this shared single core vary by about +/-30 % from run to run, so treat the
small differences as noise; the 5x gain on the dense pile is well outside it. The one-cell row is a
quadratic worst case (every pair is a candidate) that only appears if you override the cell size badly.

Not optimised (no measurement showed a need): the renderer (sprite throughput did not change), the solver
iterations, and the pure-Python UI. A dense pile of ~5,000 bodies is now about the practical limit for 60 Hz here.

Asset loading (`benchmarks/assets.py`, 32 PNG files of 1024x1024, **single core**): decoding them
synchronously took ~127 ms with the calling thread blocked throughout; the background loader blocked the
calling thread for ~0.3 ms to submit them and delivered everything after ~210 ms (longer in total here
because one core is shared with the waiting loop). Already-loaded files return in ~0.1 ms for all 32. The
benefit is a responsive main thread, not faster decoding; speed-ups need more cores.

Entities (`benchmarks/entities.py`, same machine, 10,000 entities with sprites, release build):
`spawn_many` took ~6 ms; drawing them costs about 4 ms of CPU per frame. Moving all of them from
Python every frame took ~2.3 ms with `e.transform.x += ...` and ~1.5 ms with the bulk
`set_positions` API when timed directly (no window), i.e. the bulk API is about 1.5x faster here, not
dramatically so. Inside the benchmark window the three modes (static, per-entity, bulk) were within
measurement noise of each other (4.0 / 4.6 / 4.3 ms CPU per frame on a shared single core).

What the sprite results show, and what they do not:

- Draw order (z-index, then call order) is always preserved, so sprites are only batched
  with *neighbours* that share a texture. Alternating textures at the same z-index therefore
  costs one draw call per sprite. **Pack frequently mixed images into an atlas.**
- Culling matters when much of the world is off-screen.
- `px.draw_sprites()` vs. a Python loop of `sprite.draw()` showed no measurable difference in this
  setup (the remaining CPU time is dominated by per-sprite Python updates and sorting).
- Uploading all instances once per frame (spec §26.1) did not speed things up here; for the
  10,000-draw-call worst case it was slightly slower on this software driver (~194 -> ~233 ms,
  within the noise of a shared single core). Its benefit on real GPU drivers is untested.
- The 10,000-sprite target of the specification has **not** been validated on real hardware.

Audio uses Kira / cpal, which needs the ALSA headers on Linux (`apt install libasound2-dev`); build with
`--no-default-features` to leave out audio and gamepad. See `THIRD_PARTY_NOTICES.md` for the licences
that ship in a wheel (notably MPL-2.0 audio decoders).

Gamepad support uses `gilrs`, which needs the libudev headers on Linux
(`apt install libudev-dev pkg-config`). Build with `--no-default-features` to leave it out.

Platforms for the initial release: macOS Apple Silicon (ARM64), Linux x86_64. Python 3.10+.

## License

MIT
