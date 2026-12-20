"""Pyxora — fast 2D game library for Python, powered by Rust."""

from ._native import (
    Animator,
    AssetError,
    AudioError,
    AudioSource,
    BoxCollider,
    Camera,
    CircleCollider,
    Clip,
    Entity,
    Event,
    Font,
    InvalidEntityError,
    Rigidbody,
    Sound,
    Sprite,
    SpriteSheet,
    Texture,
    TileMap,
    Transform,
    __version__,
    assets,
    audio,
    draw_rect,
    draw_rect_outline,
    draw_sprites,
    draw_text,
    gamepad,
    key,
    mouse,
    physics,
    world,
)
from . import ui
from .game import Game
from .scene import Scene, SceneManager, scenes

__all__ = [
    "Animator", "AssetError", "AudioError", "AudioSource", "BoxCollider", "Camera", "CircleCollider",
    "Clip", "Entity", "Event", "Font", "Game", "InvalidEntityError", "Rigidbody", "Scene", "SceneManager",
    "Sound", "Sprite", "SpriteSheet", "Texture", "TileMap", "Transform", "__version__", "assets", "audio",
    "draw_rect", "draw_rect_outline", "draw_sprites", "draw_text", "gamepad", "key", "mouse", "physics",
    "scenes", "ui", "world",
]
