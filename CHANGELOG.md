# Changelog

## 0.8.0 (unreleased)
- Tile maps: `px.TileMap` (camera culling, CSV / rows loading, solid tiles, merged static colliders).
- Text: `px.Font` (built-in 8x8 pixel font; TrueType / OpenType via fontdue), `px.draw_text`, `px.draw_rect`,
  `px.draw_rect_outline`; word wrap, alignment, kerning; screen-space drawing pass (`screen=True`),
  `Sprite.draw(screen=True)`.
- UI: `pyxora.ui` (`Panel`, `Label`, `Button`, `Slider`, `Checkbox`, `ProgressBar`, anchors, stack layouts,
  event-driven input, `ui.wants_mouse()`).
- Physics optimisation after profiling: automatic broad-phase cell size (`px.physics.cell_size` is now `None`
  by default), duplicate-free pair generation, faster hashing; dense 5,000-body pile 45 ms -> 8 ms.
- Fix: word wrap broke a line that fit exactly. Fix: slider track was invisible on the default panel.
- `examples/ui_tilemap`.

## 0.7.0
- Assets: weak-reference cache shared by `Texture` / `Sprite` / loaders (same file = same texture),
  background loading with `px.assets.load_texture_async` / `load_sound_async`, `px.assets.stats()`.
- Animation: `SpriteSheet`, `Clip`, `Animator` (loop / once / ping_pong), `animation_finished` event.
- Audio (Kira 0.12): `Sound`, `px.audio`, `Playback`, `AudioSource`; graceful behaviour without a device;
  `audio` cargo feature; mock backend for tests.
- Scenes: `px.Scene`, `px.scenes`.
- `Texture.id`, `THIRD_PARTY_NOTICES.md`, `tools/license_report.py`, `benchmarks/assets.py`,
  `examples/animation_audio`.

## 0.6.0
- Physics: `Rigidbody` (dynamic / kinematic / static), `CircleCollider`, `BoxCollider(origin=, trigger=)`,
  spatial-hash broad phase, AABB / circle contacts, sequential-impulse solver (gravity, forces, mass,
  friction, restitution), triggers, overlap queries, `px.physics`.
- Collision events: `collision_enter/exit`, `trigger_enter/exit`.
- Render interpolation for moving bodies; `Game.stats["alpha"]`.
- Teleport semantics for `transform.position` / `set_positions` on bodies.
- Not included: SAT / rotated shapes, continuous collision detection, layers, sleeping.
- `benchmarks/physics.py`, `examples/physics`.

## 0.5.0
- Hybrid ECS: `px.Entity`, `px.world`, `Transform` / `Sprite` / `BoxCollider` components, generation-checked
  handles with `px.InvalidEntityError`, sparse-set storage, registration-order drawing, bulk API.
- Entity sprites drawn with `px.world.draw()` / `entity.draw()`.
- `benchmarks/entities.py`, `examples/entities`.

## 0.4.0
- `px.key`, `px.mouse`, `px.gamepad` with down / pressed / released; context-aware fixed-update semantics.
- Event system (`game.on(...)`, `game.on_event`) with a bounded queue and documented delivery rules.
- `Camera.screen_to_world()` / `world_to_screen()`.
- Optional `gamepad` cargo feature (default on).
- Spec §1.4 example now runs unchanged (covered by a test).

## 0.3.0
- Instanced sprite rendering (one quad + per-sprite instance data, one upload per frame).
- Visibility culling against the camera view.
- `Sprite(region=...)` for texture atlases; `px.draw_sprites()`; `Game.stats`.
- `benchmarks/sprites.py` (spec §30).

## 0.2.0
- OpenGL 3.3 Core renderer, `Texture`, `Sprite`, `Camera`, `Game.clear_color`, z-index ordering, consecutive-texture batching.
- Fix: `Game.run()` no longer holds a mutable borrow, so callbacks can use `game.camera` / `game.running`.

## 0.1.0
- PyO3 binding, window, fixed-timestep game loop, GIL management, callback error policy.
