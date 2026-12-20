import pytest
import pyxora as px

DT = 1 / 60


@pytest.fixture(autouse=True)
def clean():
    px.world.clear()
    px.physics.reset()
    yield
    px.world.clear()
    px.physics.reset()


def sheet(cols=4, rows=2, frame=8):
    tex = px.Texture.from_rgba(cols * frame, rows * frame, bytes((255, 255, 255, 255)) * (cols * frame * rows * frame), filter="nearest")
    return px.SpriteSheet(tex, frame, frame)


def test_construction_and_defaults():
    m = px.TileMap(sheet(), 10, 5)
    assert (m.columns, m.rows, m.tile_size, m.size, m.position) == (10, 5, (8, 8), (80, 40), (0, 0))
    assert m.get(0, 0) == -1 and m.solid == [] and m.last_drawn == 0
    scaled = px.TileMap(sheet(), 4, 4, tile_size=(16, 16), position=(100, 50), z_index=3, color=(1, 0.5, 0.25))
    assert (scaled.size, scaled.position, scaled.z_index, scaled.color) == ((64, 64), (100, 50), 3, (1, 0.5, 0.25, 1))
    for args in [(0, 5), (5, 0), (100_000, 100_000)]:
        with pytest.raises(ValueError):
            px.TileMap(sheet(), *args)
    with pytest.raises(ValueError):
        px.TileMap(sheet(), 2, 2, tile_size=(0, 8))
    with pytest.raises(ValueError):
        px.TileMap(sheet(), 2, 2, color=(1, 2))


def test_get_set_and_indexing_errors():
    m = px.TileMap(sheet(), 4, 3)
    m.set(3, 2, 5)
    m[1, 1] = 2
    assert (m.get(3, 2), m[1, 1], m[0, 0]) == (5, 2, -1)
    for bad in [lambda: m.get(4, 0), lambda: m.get(0, 3), lambda: m.get(-1, 0), lambda: m.set(0, -1, 1),
                lambda: m.__getitem__((9, 9))]:
        with pytest.raises(IndexError):
            bad()
    for bad_id in (8, -2, 1000):
        with pytest.raises(ValueError, match="tileset"):
            m.set(0, 0, bad_id)


def test_fill_fill_rect_and_set_many():
    m = px.TileMap(sheet(), 5, 5)
    m.fill_rect(-2, -2, 4, 4, 1)
    m.fill_rect(4, 4, 10, 10, 3)
    rows = m.to_rows()
    assert rows[0][:3] == [1, 1, -1] and rows[4][4] == 3 and sum(t != -1 for r in rows for t in r) == 5
    m.fill(0)
    assert all(t == 0 for r in m.to_rows() for t in r)
    with pytest.raises(IndexError):
        m.set_many([(0, 0, 1), (9, 9, 2)])
    assert m.get(0, 0) == 0, "set_many is all-or-nothing"
    with pytest.raises(ValueError):
        m.set_many([(0, 0, 1), (1, 1, 99)])
    m.set_many([(0, 0, 1), (1, 1, 2)])
    assert (m[0, 0], m[1, 1]) == (1, 2)


def test_from_rows_and_from_csv():
    m = px.TileMap.from_rows(sheet(), [[0, 1, 2], [3, -1, 5]], position=(10, 20))
    assert (m.columns, m.rows, m.position) == (3, 2, (10, 20)) and m.to_rows() == [[0, 1, 2], [3, -1, 5]]
    c = px.TileMap.from_csv(sheet(), "0,1,2\n\n3,,5\n")
    assert c.to_rows() == [[0, 1, 2], [3, -1, 5]]
    for bad in ([], [[]], [[0, 1], [2]], [[0, 99]]):
        with pytest.raises(ValueError):
            px.TileMap.from_rows(sheet(), bad)
    with pytest.raises(ValueError, match="line 2, column 2"):
        px.TileMap.from_csv(sheet(), "0,1\n2,x\n")
    with pytest.raises(ValueError):
        px.TileMap.from_csv(sheet(), "\n\n")


def test_coordinates():
    m = px.TileMap(sheet(), 10, 10, tile_size=(16, 8), position=(100, 50))
    assert m.world_to_tile(100, 50) == (0, 0) and m.world_to_tile(116, 58) == (1, 1)
    assert m.world_to_tile(99.9, 49.9) == (-1, -1)
    assert m.tile_to_world(2, 3) == (132, 74)
    m.set(2, 3, 4)
    assert m.tile_at(140, 80) == 4 and m.tile_at(50, 80) is None
    m.position = (0, 0)
    assert m.world_to_tile(140, 80) == (8, 10) and m.tile_at(140, 80) is None


def test_solid_tiles_and_queries():
    m = px.TileMap(sheet(), 4, 4)
    m.fill(0)
    m[1, 1] = 3
    m.solid = [3]
    assert m.solid == [3] and m.is_solid_at(12, 12) and not m.is_solid_at(2, 2) and not m.is_solid_at(-5, 5)
    with pytest.raises(ValueError):
        m.solid = [8]


def test_build_colliders_cover_exactly_the_solid_tiles():
    m = px.TileMap.from_csv(sheet(), "\n".join([
        "1,1,1,1,1,1",
        "1,0,0,0,0,1",
        "1,0,0,2,0,1",
        "1,1,1,1,1,1",
    ]), tile_size=(10, 10), position=(100, 200))
    m.solid = [1, 2]
    es = m.build_colliders()
    assert 1 <= len(es) <= 6 and all(e.has(px.BoxCollider) and e.rigidbody is None for e in es)
    covered = set()
    for e in es:
        (x, y), (w, h) = e.transform.position, e.collider.size
        for tx in range(round((x - 100) / 10), round((x - 100 + w) / 10)):
            for ty in range(round((y - 200) / 10), round((y - 200 + h) / 10)):
                assert (tx, ty) not in covered, "no overlaps"
                covered.add((tx, ty))
    assert covered == {(x, y) for y in range(4) for x in range(6) if m[x, y] in (1, 2)}
    assert px.physics.overlap_point(105, 205) and not px.physics.overlap_point(125, 215)


def test_bodies_land_on_tilemap_floor_and_stop_at_walls():
    m = px.TileMap.from_csv(sheet(), "\n".join(["1,0,0,0,0,1"] * 3 + ["1,1,1,1,1,1"]), tile_size=(20, 20))
    m.solid = [1]
    m.build_colliders()                       # left/right walls x=0..20 and 100..120; floor y=60..80
    ball = px.Entity(position=(60, 5))
    ball.add(px.CircleCollider(8))
    ball.add(px.Rigidbody(velocity=(0, 0)))
    for _ in range(240):
        px.physics.step(DT)
    assert ball.transform.position[1] == pytest.approx(60 - 8, abs=1.0), "rests on the tile floor"
    ball.rigidbody.velocity = (400, 0)
    for _ in range(120):
        px.physics.step(DT)
    assert ball.transform.position[0] <= 100 - 8 + 1.0, "stopped by the right wall"


def test_draw_outside_on_draw_raises():
    m = px.TileMap(sheet(), 2, 2)
    with pytest.raises(RuntimeError, match="on_draw"):
        m.draw()


def test_repr():
    assert "TileMap(3x2 tiles" in repr(px.TileMap(sheet(), 3, 2))
