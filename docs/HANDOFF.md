# Pyxora 引き継ぎ資料

作成時点: v0.8 完了、v0.9 着手直後。この資料だけで開発を再開できるように書いてあります。
**読む順番の目安**: §0(状態)→ §6(環境構築)→ §9(次にやること)→ 必要に応じて他の章。

---

## 0. 一言でいうと

- **Pyxora** は、Python から使える 2D ゲーム開発ライブラリです。内部エンジンは Rust(PyO3 + maturin)で、描画は OpenGL 3.3 Core です。
- ロードマップ(元の仕様書 §18)の **v0.1〜v0.8 は実装・検証済み**です。**v0.9(Wheel / CI/CD / 互換性検証)は着手しただけで、成果物はありません**。v1.0 は未着手です。
- 最新の成果物は `Pyxora-handoff.zip`(この資料を含む全ソース)です。
- **重要な注意**: 開発に使っていたサンドボックスが 2 回初期化され、`/tmp` のツールチェーンと作業ディレクトリが消えました。**会話の最後の時点で信頼できるのは、このアーカイブだけ**です。ソースはそこから復元済みで、再構築の手順は §6 にあります。
- この会話のあいだに行った検証(テスト件数など)は、環境の初期化**前**の値です。復元後の再検証結果は §2.3 に書きます。

## 1. プロジェクトの目的と仕様書

元の仕様書(日本語、全 31 章)はユーザーが会話の冒頭で提示したもので、**このアーカイブには含まれていません**。コードのコメントや README が `§番号` で仕様書の章を参照しています。仕様書を手元に置いて作業してください。要点は次のとおりです。

| 項目 | 内容 |
|---|---|
| 方針 | Python が公開 API、Rust が内部エンジン。2D 特化、OpenGL、Python↔Rust 間の呼び出しは減らす |
| 初期対応 | macOS Apple Silicon (ARM64) と Linux x86_64、Python 3.10 以上、OpenGL 3.3 Core 相当 |
| ECS | Hybrid ECS(Python はオブジェクト指向 API、Rust 側は Sparse Set) |
| ループ | イベントループは Rust 側が所有、メインスレッド。Fixed Update 60Hz、物理も 60Hz |
| 配布 | PyPI、バージョンごとの Wheel(abi3 は使わない)、Trusted Publishing(長期トークンを置かない) |
| 性能目標 | 10,000 Sprite の描画(特定環境での目標であり、保証値ではない) |
| 1.0 の条件 | 仕様書 §20(本資料 §10 に達成状況) |

## 2. 現在の状態

### 2.1 バージョン別の進捗(仕様書 §18 のロードマップ)

| Ver | 内容 | 状態 |
|---|---|---|
| 0.1 | PyO3、Window、ゲームループ、GIL 管理 | 完了 |
| 0.2 | OpenGL、Texture、Sprite、Camera | 完了 |
| 0.3 | Batching、Instancing、Culling | 完了 |
| 0.4 | Input、Fixed Update、Event System | 完了(ゲームパッドは実機未検証) |
| 0.5 | Entity、Sparse Set、Components | 完了 |
| 0.6 | Collision、Spatial Hash、Rigidbody | 完了(SAT・CCD は未実装) |
| 0.7 | Animation、Audio、Scene、Asset | 完了(実スピーカーでの再生は未検証) |
| 0.8 | UI、TileMap、最適化 | 完了 |
| **0.9** | **Wheel、CI/CD、互換性検証** | **未完了(§9)** |
| 1.0 | Stable Release | 未着手 |

### 2.2 規模と検証状況(環境初期化の直前の値)

- ソース約 12,200 行(Rust + Python)、100 ファイル。
- テスト: **Rust 202 件**(既定の機能)/ 185 件(`--no-default-features`)、**Python 221 件**(連続 2 回成功)。
- 実ウィンドウのテスト(`tests/graphics/*.py`)は、Xvfb 上で `xdotool` により本物のキー・マウス入力を送り、ImageMagick の `import` で画面のピクセルを読み取って検証します。
- **変異テスト(mutation testing)を習慣にしていました**: 新しい検証を書いたら、実装をわざと壊して、そのテストが失敗することを確認し、元に戻す。これで「通りすぎるテスト」を見抜けます(実例: アニメーションの時間計算のずれはウィンドウのテストでは検出できず、単体テストで検出された)。

### 2.3 復元後の再検証

**復元後の再検証は完了していません。** 環境の初期化後、ソースを zip から復元し、`scripts/setup_env.sh` の各手順(`apt`、venv、Rust 1.100)が動くことまでは確認しました。しかし、その後の `cargo test`(初回のため全依存のコンパイルが必要)は、環境が再び再起動されて**途中で中断**されました。したがって:

- 復元したソースが**そのままビルド・テストを通ること**は、この時点では再確認できていません。ただし、ソースは v0.8 の最終状態の zip(テスト全件成功の直後に作成したもの)から展開したもので、その後に変更したのは `tools/check_versions.py` の再作成、`scripts/`、本資料の追加だけです(Rust / Python のソースは変更していません)。
- 最初にやること: `bash scripts/setup_env.sh && source scripts/env.sh && cargo test && maturin develop --release && pytest -q`。期待値は §2.2 の件数(Rust 202、Python 221)です。ここで差が出たら、それは環境の問題か、復元の欠落です。

## 3. リポジトリ構成

```
benchmarks/assets.py
benchmarks/entities.py
benchmarks/physics.py
benchmarks/sprites.py
examples/animation_audio/main.py
examples/entities/main.py
examples/hello_world/main.py
examples/physics/main.py
examples/ui_tilemap/main.py
python/pyxora/__init__.py
python/pyxora/_native.pyi
python/pyxora/game.py
python/pyxora/py.typed
python/pyxora/scene.py
python/pyxora/ui.py
scripts/env.sh
scripts/setup_env.sh
src/assets/cache.rs
src/assets/loader.rs
src/assets/mod.rs
src/audio/engine.rs
src/audio/mod.rs
src/audio/stub.rs
src/core/game.rs
src/core/mod.rs
src/core/time.rs
src/ecs/animation.rs
src/ecs/component.rs
src/ecs/entity.rs
src/ecs/mod.rs
src/ecs/storage.rs
src/ecs/system.rs
src/ecs/world.rs
src/input/events.rs
src/input/gamepad.rs
src/input/keys.rs
src/input/mod.rs
src/input/state.rs
src/lib.rs
src/physics/fast.rs
src/physics/hash.rs
src/physics/mod.rs
src/physics/shapes.rs
src/physics/step.rs
src/platform/context.rs
src/platform/mod.rs
src/python/animation.rs
src/python/assets.rs
src/python/audio.rs
src/python/camera.rs
src/python/ecs.rs
src/python/game.rs
src/python/input.rs
src/python/mod.rs
src/python/physics.rs
src/python/sprite.rs
src/python/text.rs
src/python/texture.rs
src/python/tilemap.rs
src/renderer/camera.rs
src/renderer/mod.rs
src/renderer/opengl.rs
src/renderer/queue.rs
src/text/mod.rs
src/tilemap/mod.rs
tests/graphics/anim_scene_check.py
tests/graphics/audio_check.py
tests/graphics/batching_check.py
tests/graphics/ecs_render_check.py
tests/graphics/input_check.py
tests/graphics/physics_check.py
tests/graphics/render_check.py
tests/graphics/spec_example_check.py
tests/graphics/tilemap_check.py
tests/graphics/ui_check.py
tests/python/conftest.py
tests/python/test_animation.py
tests/python/test_assets.py
tests/python/test_audio.py
tests/python/test_ecs.py
tests/python/test_game.py
tests/python/test_graphics_api.py
tests/python/test_input_api.py
tests/python/test_input_integration.py
tests/python/test_physics.py
tests/python/test_physics_window.py
tests/python/test_render.py
tests/python/test_scene.py
tests/python/test_text_api.py
tests/python/test_tilemap.py
tests/python/test_ui.py
tests/python/test_window_features.py
tools/check_versions.py
tools/license_report.py
```

主要ディレクトリの役割:

| パス | 役割 |
|---|---|
| `src/core` | ゲームループ(`game.rs`)と固定タイムステップ(`time.rs`)。PyO3 に依存しない(`GameHandler` トレイト経由) |
| `src/platform` | winit + glutin による Window と OpenGL コンテキスト |
| `src/renderer` | `GraphicsBackend` 抽象、OpenGL バックエンド(インスタンス描画)、Camera、描画コマンドキュー(ワールド用と画面固定 UI 用) |
| `src/ecs` | 世代付き Entity ID、Sparse Set、`World`、コンポーネント(Transform / Sprite / BoxCollider / CircleCollider / Rigidbody / Animator / AudioSource) |
| `src/physics` | 形状の狭域判定、空間ハッシュ、ステップ処理(積分・ソルバー・イベント) |
| `src/input` | キー名の対応表、入力状態(固定更新用ラッチ)、イベントキュー、ゲームパッド(gilrs) |
| `src/assets` | テクスチャ、弱参照キャッシュ、バックグラウンドローダー |
| `src/audio` | Kira による音声(`engine.rs`)と、音声なしビルド用のスタブ(`stub.rs`) |
| `src/text` | フォント(内蔵 8x8 ビットマップ + fontdue による TrueType)とテキストレイアウト |
| `src/tilemap` | タイルマップ(カリング、固体タイルの矩形マージ) |
| `src/python` | PyO3 バインディング(Python から見える API の実体)。ここ以外は Python を知らない |
| `python/pyxora` | Python パッケージ(`game.py`、`ui.py`、`scene.py`、型スタブ `_native.pyi`、`py.typed`) |
| `tests/python` | pytest(ヘッドレス + ウィンドウテストの起動役) |
| `tests/graphics` | 実ウィンドウで動かす検証スクリプト(`*_check.py`) |
| `benchmarks` | `sprites.py` / `entities.py` / `physics.py` / `assets.py`(仕様書 §30 に沿った計測) |
| `tools` | `license_report.py`(依存クレートのライセンス集計)、`check_versions.py` |
| `scripts` | `setup_env.sh`(環境再構築)、`env.sh` |

## 4. アーキテクチャの要点

- **スレッド**: ウィンドウ・イベントループ・OpenGL・Python コールバックはすべてメインスレッド。アセットのデコードだけがワーカースレッドで、OpenGL にも Python にも触らない。GPU テクスチャは描画時にメインスレッドで遅延生成する。
- **GIL**: ループ全体を `py.allow_threads` の中で回し、Python コールバックの呼び出しごとに `Python::with_gil` で取得する。`run()` はオブジェクトを短くしか借用しない(コールバック内で `game.camera` を触れるように)。
- **フレームの順序**(仕様書 §6.3): OS イベント → 入力更新 → イベント配信 → 固定更新(各ステップの後に物理) → `on_update` → アニメーション → `on_draw`(描画コマンドを記録するだけ) → レンダラーが一括描画 → スワップ。
- **描画**: ワールドのコマンドを z-index の安定ソート(同じ z は呼び出し順)→ 視界外を除外 → 連続する同一テクスチャだけをバッチ化(描画順は変えない)→ 1 フレームに 1 回インスタンスをアップロード → 描画。UI(画面固定)は別リストで、ワールドの後に別の投影で描く(z-index に関係なく最前面)。
- **所有権**(仕様書 §25): Python の `Entity` は ID だけを持つ薄いハンドルで、実体と全コンポーネントは Rust の `World` が持つ。破棄後のハンドル使用は `InvalidEntityError`。Python オブジェクトが消えてもエンティティは消えない(`destroy()` が必要)。
- **物理**: 位置積分 → 空間ハッシュ → 狭域判定(AABB / 円)→ イベント差分 → 逐次インパルス法 → 書き戻し。回転とトルクはない。描画は直近 2 回の物理位置の間で補間する。同じ入力でビット単位に同じ結果になる(決定的)。
- **入力**: 物理キー位置(レイアウト非依存)。固定更新の中では「押された瞬間」をちょうど 1 回だけ返すラッチを使う(144fps でも 30fps でも取りこぼし・二重検出がない)。
- **イベントキュー**(仕様書 §27.3 の決定): 時刻は OS から受け取った時点、配信はフレームに 1 回(固定更新の前)、FIFO、キーのオートリピートは無視、連続する `mouse_moved` は 1 つに統合、上限 4096 で古いものから破棄、1 フレームの配信は 1,024 件まで。
- **アセット**: キャッシュは弱参照のみ。最後の利用者が消えた時点で解放される。キーにファイルのサイズと更新時刻が入るので、編集すると再読み込みされる。

## 5. 仕様書 §21 の未確定項目 12 件の扱い

| # | 項目 | 結論 / 状態 |
|---|---|---|
| 1 | winit / glutin のバージョン | winit 0.29.15 + glutin 0.31 + glutin-winit 0.4 + raw-window-handle 0.5 + glow 0.13。Linux (X11 / Xvfb) で動作確認。**Wayland・macOS は未確認** |
| 2 | GL コンテキスト生成 | glutin の `DisplayBuilder`、OpenGL 3.3 Core(Linux で確認。macOS は未確認) |
| 3 | macOS の最低バージョン | **未確認**(macOS で動かしていない) |
| 4 | Linux の最低 glibc | **未確定**。このサンドボックス(glibc 2.39)でビルドした Wheel は `manylinux_2_39` と判定された。2.28 を目標にするには古い glibc のビルド環境が必要(§9) |
| 5 | CPython と Wheel の組み合わせ | Python 3.10〜3.13、バージョンごとの Wheel(abi3 なし)。**3.12 でのみテスト済み**。他は `uv python install` で用意できることを確認(§9) |
| 6 | 音声ライブラリ | **Kira 0.12.6 を採用**(MIT OR Apache-2.0、cpal 経由)。`cpal-realtime*` 機能は libdbus と MPL-2.0 クレートを避けるため無効 |
| 7 | コールバックの例外処理 | `on_error="stop"`(`run()` から再送出)/ `"continue"`(出力して続行) |
| 8 | イベントの配信タイミング | §4 のとおり |
| 9 | Entity ハンドルの無効化 | (index, generation)。世代が合わなければ `InvalidEntityError` |
| 10 | Asset Cache の解放 | 弱参照。最後の利用者と同時に解放 |
| 11 | Renderer の破棄キュー | 実装済み(`TextureAsset` の Drop → キュー → 次のフレームでレンダラーが削除) |
| 12 | PyPI / GitHub の名前 | 確認時点で PyPI の `pyxora` は **404(未登録)**。`pyxor` は別名で存在する。GitHub には名前に pyxora を含むリポジトリが 3 件(`Rathinakumar907/pyxora`、`07tamanegi/PyXora` ほか)。**登録の予約ではない**(実際の取得は TestPyPI / PyPI での登録が必要) |

## 6. 環境構築とコマンド

前提: Ubuntu 24.04、root。**1 コマンドで再構築できます**:

```bash
bash scripts/setup_env.sh     # apt + Python venv + Rust 1.100(conda-forge)。数分
source scripts/env.sh         # PATH 設定(CARGO_INCREMENTAL=0 を含む)
```

よく使うコマンド:

```bash
cargo test                                   # Rust の単体テスト(既定の機能)
cargo test --no-default-features             # 音声・ゲームパッドなしのビルド
maturin develop --release                    # Python から使える拡張を venv に入れる
pytest -q                                    # Python テスト(ウィンドウテスト含む。xvfb-run / import / xdotool があれば実行)
xvfb-run -a -s "-screen 0 1280x720x24" python tests/graphics/ui_check.py   # 実ウィンドウ検証を単独で
python benchmarks/physics.py --scenario pile --count 5000
python tools/license_report.py               # 依存クレートのライセンス集計
python tools/check_versions.py               # バージョン整合性
```

- 初回のビルドは数分かかる(約 290 クレート)。2 回目以降は `pyxora` クレートだけなので 1〜2 分。
- 依存の Rust バージョン: Rust ≥ 1.80 なら `Cargo.lock` で再現できる(以前の Rust 1.75 では依存を手動で固定する必要があった。もう不要)。
- 機能(cargo features): `gamepad`(要 libudev-dev)、`audio`(要 libasound2-dev)。どちらも既定で有効。

## 7. 開発中に学んだ落とし穴(同じ失敗を避けるために)

**サンドボックス**
- 1 コマンドの上限は 300 秒。長いビルドは `setsid nohup ... &` でバックグラウンド実行し、ログを `tail` で確認する。`pkill` は自分のシェルを巻き込むことがある。
- **環境が突然初期化される**ことがある(`/tmp` も作業ディレクトリも消える)。永続するのは `/mnt/user-data/outputs` だけ。**区切りごとに zip を出力しておく**こと。
- `apt-get install` に実体のないパッケージ名を 1 つ混ぜると全体が失敗する(`fonts-japanese-gothic` は仮想名 → `fonts-ipafont-gothic` を使う)。
- ディスクが埋まりやすい: `CARGO_INCREMENTAL=0` にする。古いテストバイナリは `cargo clean -p pyxora` で消せる(3 GB 以上戻る)。
- 中断された `maturin build` は `dist/` に 22 バイトの壊れた Wheel を残す。ビルド前に `rm -rf dist`。

**テスト・検証**
- ImageMagick の `import -window root ppm:-` は既定で 16 ビット。必ず `-depth 8` を付ける。
- `xdotool search --name` は**正規表現**。タイトルに `+` などがあると見つからない。
- Xvfb にはウィンドウマネージャーがないので、キーボード入力には `xdotool windowfocus <id>` が必要(マウスは不要)。
- ALSA の `null` デバイスでは音が一瞬で再生し終わる(リアルタイムの速度にならない)。再生途中の挙動は Kira の `MockBackend` で決定的にテストする(`px.audio.use_mock_backend()` + `px.audio.advance(秒)`)。
- `cargo test` は並列実行される。グローバル状態(音声エンジンなど)をテストで共有しないよう、状態をインスタンスとして持てる設計にしてある。
- Python テストでは `px.world.clear()` のたびに Entity の世代が進む。ID を実行間で比較するときは下位 32 ビット(スロット)で比較する。

**PyO3 0.22 / Rust**
- 1 つの `#[pyclass]` に `#[pymethods]` は 1 ブロックしか書けない(`multiple-pymethods` 機能は使っていない)。マクロで追加メソッドを渡して回避した例が `src/python/assets.rs`。
- `create_exception!` は新しい rustc で `unexpected_cfgs` 警告を出す → ファイル先頭に `#![allow(unexpected_cfgs)]`。
- `#[derive(Default)]` はジェネリクスに `T: Default` を要求する → 手動実装(`ButtonSet`、`LoadState` の Clone など)。

## 8. 既知の制限・未実装(全体)

- **プラットフォーム**: macOS(Apple Silicon)でのビルド・実行は**一度もしていない**。Wayland も未確認。Windows は対象外。
- **描画**: Framebuffer / Lighting / Particles / カスタム Shader(仕様書 §7.2 の「基本的なカスタム Shader」)は未実装。
- **物理**: 回転・SAT(回転した図形)・連続衝突判定(薄い壁のすり抜けがあり得る)・スリープ・衝突レイヤー・ジョイント・レイキャストなし。積み重ねは小さな山のみ安定。
- **入力**: ゲームパッドは実機で試していない。テキスト入力イベントなし。
- **音声**: 長い曲のストリーミング(全部メモリに展開)、位置に応じた定位、エフェクト、ミキサーなし。実スピーカーでの再生は未確認。
- **テキスト / UI**: シェーピングなし(リガチャ、右から左、結合文字は不可)。内蔵フォントにカタカナ・漢字なし(TrueType を使う)。キーボードフォーカス、テキスト入力欄、スクロールコンテナなし。UI は純 Python なので、ウィジェットが数千個になると毎フレームの Python コストがかかる。
- **TileMap**: アニメーションタイル、反転・回転、TMX(Tiled)インポートなし。
- **ECS**: Archetype ECS は仕様どおり未実装(性能評価次第)。World は 1 つだけ。
- **ライセンス**: 依存 292 クレート。GPL はなし。MPL-2.0 が 11 件(symphonia 系 10 + triple_buffer。ファイル単位のコピーレフトで、改変しなければ問題ないが告知が必要 → `THIRD_PARTY_NOTICES.md`)。macOS / Windows 向けの依存セットは未監査。
- **性能の数値はすべて「1 コア・ソフトウェア OpenGL(llvmpipe)のサンドボックス」での値**で、実機 GPU での保証ではない。仕様書の目標(10,000 Sprite)は実機未検証。測定のばらつきは ±30% 程度。

## 9. 次にやること(v0.9 の残作業)

**v0.9 では実質的な成果物はまだない**ので、以下を最初からやる。調査済みの事実を併記する。

1. **環境の再構築**(§6)。
2. **Wheel のビルド(Python 3.10〜3.13)**
   - インタープリターの用意: `uv python install 3.10 3.11 3.13`(`UV_PYTHON_INSTALL_DIR=/tmp/pythons`。GitHub のリリースから取得でき、**動作確認済み**)。
   - `maturin build --release -i <python のパス> -o dist` を各バージョンで(バックグラウンドで)。`maturin sdist -o dist` も。
3. **Linux の glibc 互換性(仕様書 §21 の 4)** ← 一番大きな未解決点
   - このホスト(glibc 2.39)でビルドすると Wheel は `manylinux_2_39` になる。**glibc 2.28 以上の環境に入る Wheel にするには、manylinux_2_28 のコンテナ(`pypa/manylinux_2_28`)でビルドする**必要がある(CI では maturin-action を使う想定。この環境では Docker は未確認)。
   - 拡張は動的に **`libasound.so.2`(LGPL-2.1)と `libudev.so.1`** に依存する。選択肢: (a) `auditwheel repair` で同梱する(libudev の同梱は一般に推奨されない。libasound の LGPL にも注意)、(b) 実行時依存として文書化する、(c) 音声・ゲームパッドを実行時に読み込む(dlopen)形にして、無くても import できるようにする。**未決定**。`auditwheel show` で実際の外部依存を確認すること。
4. **各 Python バージョンでの互換性検証**: 新しい venv に Wheel だけをインストール(Rust なし)→ `pytest` を全バージョンで実行。「pip からインストールできる」(仕様書 §20)の実証にもなる。
5. **GitHub Actions**: `ci.yml` は既存(ubuntu-latest / macos-14、Python 3.10〜3.13)。**未実行**。追加するもの: `build_wheels.yml`(manylinux_2_28 + macOS ARM64)、`publish.yml`(**Trusted Publishing**: `id-token: write`、environment、まず TestPyPI。長期トークンは置かない)。`actionlint` などで構文を静的検証する(実行はできない)。
6. **メタデータ**: `pyproject.toml` に `license-files`、`project.urls`、`keywords`、Python バージョンと OS の classifiers を追加。`tools/check_versions.py` を CI に組み込む。
7. **ドキュメント**(仕様書 §17): `docs/` に `installation.md`、`getting_started.md`、`architecture.md`(本資料 §4・§5 が下書きになる)、`api/`、`tutorials/`。現状は README だけ。
8. **macOS Apple Silicon での検証**: 一度も実行していない。ここが一番のリスク(glutin / winit のスレッド制約、OpenGL 非推奨環境、CoreAudio)。実機または CI で。
9. **TestPyPI での公開テスト**(仕様書 §20 の最後の項目)。
10. その後、v1.0 に向けて §10 の未達項目を潰す。

## 10. v1.0 リリース条件(仕様書 §20)の達成状況

| 条件 | 状態 |
|---|---|
| macOS Apple Silicon で動作する | **未検証** |
| Linux x86_64 で動作する | 達成(Xvfb + ソフトウェア GL。実 GPU は未検証) |
| 対象 Python バージョンでテストが通る | **3.12 のみ**(3.10 / 3.11 / 3.13 は未実施) |
| pip からインストールできる | **未検証**(Wheel をインストールするテストをしていない) |
| OpenGL による 2D 描画が動作する | 達成 |
| Sprite と Texture を扱える | 達成 |
| Batching が動作する | 達成 |
| Camera が動作する | 達成 |
| Hybrid ECS が動作する | 達成 |
| Input が動作する | 達成(ゲームパッド実機は未検証) |
| Collision が動作する | 達成 |
| エラー処理が整備されている | 概ね達成(各所で例外化。方針は README に記載) |
| ドキュメントが用意されている | **一部**(README のみ。`docs/` は未作成) |
| 対象環境向け Wheel が配布されている | **未達** |
| TestPyPI で公開テストが完了している | **未達** |

## 11. Python API の早見表

```python
import pyxora as px
from pyxora import ui

game = px.Game(width, height, title, fps, vsync, on_error="stop")   # on_update / on_fixed_update / on_draw / on_event / game.on("key_pressed", ...)
game.camera (position, zoom, rotation, screen_to_world, world_to_screen); game.clear_color; game.stats

px.Texture(path, filter) / Texture.from_rgba(...)      px.Sprite(texture, position, size, rotation, scale, origin, color, z_index, region).draw(screen=False)
px.draw_sprites([...]);  px.draw_text / draw_rect / draw_rect_outline(..., screen=True);  px.Font(path) / Font.default()

px.Entity(position, rotation, scale)    .add(Sprite|BoxCollider|CircleCollider|Rigidbody|Animator|AudioSource|Transform)
    .transform / .sprite / .collider / .rigidbody / .animator / .audio_source   .destroy()   px.InvalidEntityError
px.world (draw, clear, spawn_many, positions, set_positions, query, update_animations)
px.physics (gravity, cell_size=None(auto), step, overlap_point/box/circle, contacts)
px.key / px.mouse / px.gamepad;   px.Event (.type, .key, .x, .y, .entity, .other, .normal, .clip ...)
px.SpriteSheet / px.Clip / px.Animator;   px.TileMap;   px.Scene / px.scenes
px.assets (load_texture_async, load_sound_async, wait_all, stats, clear_cache);  px.Sound / px.audio / px.AudioSource
ui.Panel / Label / Button / Slider / Checkbox / ProgressBar;  ui.add / ui.draw / ui.wants_mouse()
```

## 12. 主な計測値(参考。1 コア・ソフトウェア GL のサンドボックス)

- スプライト 10,000 個(1 テクスチャ): CPU 約 5.7 ms/フレーム。90% が画面外なら約 1.7〜2.0 ms。
- 物理(`px.physics.step`、平均): 広がった 10,000 個 1.45 ms / 積み重なった 2,000 個 4.9 ms / **5,000 個 8.3 ms**(最適化前 45 ms)。
- アセット: 1024×1024 の PNG 32 枚、同期 127 ms(呼び出し側が全部ブロック)/ 非同期は呼び出し側 0.3 ms しかブロックしない(1 コアなので全体は約 210 ms)。

## 13. 付録: この会話の経緯と成果物

- v0.1 から v0.8 まで、各バージョンの終わりに zip を出力してきました(最終的に `Pyxora-v0.8.zip` のみ残存)。
- v0.9 では、名前の確認(§5-12)、Python 3.10/3.11/3.13 の取得、Wheel のビルドを試みました。ビルドは環境の初期化で中断され、**成果物は残っていません**。
- 初期化のあとに行ったのは、ソースの復元、環境再構築スクリプトの検証(`apt` の修正を含む)、`tools/check_versions.py` の再作成、本資料の作成です。
- 本資料を含むアーカイブ: `Pyxora-handoff.zip`(全ソース + `docs/HANDOFF.md` + `scripts/`)。単独の `HANDOFF.md` も同じ内容です。
