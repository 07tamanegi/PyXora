"""Scenes: named groups of entities that are loaded and unloaded together (spec §4.1 Scene).

Entities live in the global world; a ``Scene`` is a bookkeeping object that remembers which
entities belong to a level / menu / screen and destroys them when it is unloaded.
"""
from __future__ import annotations

from typing import Callable, Iterable

from ._native import Entity, Sprite

__all__ = ["Scene", "SceneManager", "scenes"]


class Scene:
    """A group of entities with a lifecycle.

    ``build(scene)`` runs on :meth:`load` and should create the scene's entities with
    :meth:`create` / :meth:`add`. :meth:`unload` destroys every entity of the scene that is still
    alive, then calls ``on_unload(scene)``.
    """

    def __init__(
        self,
        name: str,
        build: Callable[["Scene"], object] | None = None,
        on_unload: Callable[["Scene"], object] | None = None,
    ) -> None:
        if not isinstance(name, str) or not name:
            raise ValueError("a scene needs a non-empty name")
        if build is not None and not callable(build):
            raise TypeError("build must be callable")
        if on_unload is not None and not callable(on_unload):
            raise TypeError("on_unload must be callable")
        self.name = name
        self._build = build
        self._on_unload = on_unload
        self._entities: list[Entity] = []
        self._loaded = False

    # -- membership -----------------------------------------------------------------------

    def create(self, position: tuple[float, float] = (0.0, 0.0), *components: object, **entity_kwargs: object) -> Entity:
        """Create an entity that belongs to this scene. Extra positional arguments are components
        to add (``scene.create((10, 20), px.Sprite(tex), px.Rigidbody())``)."""
        entity = Entity(position, **entity_kwargs)  # type: ignore[arg-type]
        self._entities.append(entity)
        try:
            for component in components:
                entity.add(component)  # type: ignore[arg-type]
        except BaseException:
            self._entities.remove(entity)
            entity.destroy()  # do not leave a half-built entity behind
            raise
        return entity

    def add(self, entity: Entity) -> Entity:
        """Make an existing entity part of this scene (it is destroyed with it)."""
        if not entity.alive:
            raise ValueError("cannot add a destroyed entity to a scene")
        if entity not in self._entities:
            self._entities.append(entity)
        return entity

    def remove(self, entity: Entity) -> None:
        """Stop tracking an entity (it is *not* destroyed)."""
        self._entities.remove(entity)

    @property
    def entities(self) -> list[Entity]:
        """The scene's entities that are still alive, in the order they were added."""
        self._entities = [e for e in self._entities if e.alive]
        return list(self._entities)

    def __contains__(self, entity: object) -> bool:
        return entity in self._entities and getattr(entity, "alive", False)

    def __len__(self) -> int:
        return len(self.entities)

    # -- lifecycle ------------------------------------------------------------------------

    @property
    def loaded(self) -> bool:
        return self._loaded

    def load(self) -> "Scene":
        """Run ``build`` once. If it raises, everything it created is destroyed again and the
        scene stays unloaded, so a failed load leaves nothing behind."""
        if self._loaded:
            raise RuntimeError(f"scene {self.name!r} is already loaded")
        try:
            if self._build is not None:
                self._build(self)
        except BaseException:
            self._destroy_all()
            del self._entities[:]
            raise
        self._loaded = True
        return self

    def unload(self) -> None:
        """Destroy the scene's entities and run ``on_unload``. Unloading an unloaded scene does nothing."""
        if not self._loaded:
            return
        self._loaded = False
        self._destroy_all()
        del self._entities[:]
        if self._on_unload is not None:
            self._on_unload(self)

    def _destroy_all(self) -> None:
        # newest first, so anything created from earlier entities goes before them
        for entity in reversed(self._entities):
            if entity.alive:
                entity.destroy()

    def draw(self) -> None:
        """Draw only this scene's sprites, in the order the entities were added (call it from
        ``on_draw`` *instead of* ``px.world.draw()``, which draws every scene)."""
        for entity in self.entities:
            if entity.has(Sprite):
                sprite = entity.sprite
                if sprite is not None and sprite.visible:
                    entity.draw()

    def __repr__(self) -> str:
        return f"Scene({self.name!r}, {'loaded' if self._loaded else 'unloaded'}, {len(self)} entities)"


class SceneManager:
    """Keeps track of the active scene. Switching is immediate: do not switch from inside a loop
    over the old scene's entities."""

    def __init__(self) -> None:
        self._current: Scene | None = None

    @property
    def current(self) -> Scene | None:
        return self._current

    def switch(self, scene: Scene | None) -> Scene | None:
        """Unload the current scene, then load ``scene`` (``None`` just unloads). If the new
        scene fails to load, the error propagates and there is no active scene."""
        old, self._current = self._current, None
        if old is not None and old is not scene:
            old.unload()
        elif old is scene and scene is not None:
            scene.unload()  # switching to the active scene reloads it
        if scene is not None:
            scene.load()
            self._current = scene
        return scene

    def unload_all(self, extra: Iterable[Scene] = ()) -> None:
        for s in (self._current, *extra):
            if s is not None:
                s.unload()
        self._current = None


scenes = SceneManager()
