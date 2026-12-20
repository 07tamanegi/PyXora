import pyxora as px

game = px.Game(width=1280, height=720, title="Hello Pyxora", fps=144)
game.clear_color = (0.08, 0.09, 0.12)

# Any PNG/JPEG works, e.g. px.Sprite("assets/player.png", position=(100, 100)).
# A generated 64x64 checker keeps this example self-contained.
pixels = bytearray()
for y in range(64):
    for x in range(64):
        on = (x // 8 + y // 8) % 2 == 0
        pixels += bytes((240, 180, 60, 255) if on else (60, 80, 200, 255))
tex = px.Texture.from_rgba(64, 64, bytes(pixels), filter="nearest")

player = px.Sprite(tex, position=(640, 360), origin=(0.5, 0.5), scale=2, z_index=1)
spinner = px.Sprite(tex, position=(640, 360), origin=(0.5, 0.5), color=(1, 1, 1, 0.7))
SPEED = 300


@game.on_update
def update(dt):
    # WASD / arrows move the player; hold Shift to go faster.
    speed = SPEED * (2 if px.key.is_down("Shift") else 1)
    player.x += (px.key.is_down("D") or px.key.is_down("Right")) * speed * dt
    player.x -= (px.key.is_down("A") or px.key.is_down("Left")) * speed * dt
    player.y += (px.key.is_down("S") or px.key.is_down("Down")) * speed * dt
    player.y -= (px.key.is_down("W") or px.key.is_down("Up")) * speed * dt
    if px.mouse.is_down("left"):
        # Mouse position is in window pixels; convert through the camera for world space.
        player.position = game.camera.screen_to_world(*px.mouse.position)
    spinner.rotation += 90 * dt


@game.on("key_pressed")
def on_key(event):
    if event.key == "Escape":
        raise SystemExit  # closing the window works too


@game.on_draw
def draw():
    spinner.draw()
    player.draw()


game.run()
