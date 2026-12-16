# Automata: Rule 30 → Game of Life → 3D CA

Three stacked cellular automata feeding into each other:

1D feeds into 2D feeds into 3D.

Written in Rust, compiled to WASM and rendered with WebGPU or WebGL 2.

![Screenshot](README.png)

## AI assistance

Years ago I coded the Rule 30 to Game of Life (1D to 2D) using javascript
and WebGL, but failed to get a 3D CA working. In 2026 I revisited this with
ClaudeClaude and vibecoded the 3D CA along with:

- porting from WebGL to WebGPU
- refactored from Javascript to Rust + WASM

## Build & run

Rust with `wasm32-unknown-unknown` target and `wasm-bindgen-cli` are required. Then:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.123 --locked

./build.sh --serve        # Builds both renderers and serves on port 8080
```

Open [the local preview](http://localhost:8080/). The page prefers WebGPU
and falls back to WebGL 2 automatically. To compare them on the same device,
open [the WebGL 2 preview](http://localhost:8080/?renderer=webgl2). Expand the
rule and camera panel at the top right to see which renderer is active.

The browser needs WebAssembly and either WebGPU or WebGL 2. If WebGPU runs
in software, the warning offers a WebGL 2 link in case that backend has
hardware acceleration. WebGL 1 is unsupported.

## Info popups ⓘ

It's all plain markdown in `web/content/`, edit and reload (no rebuild needed).

## Tests

`cargo test --release` runs host-side simulation tests. `cargo test --release --test explore_rules --ignored --nocapture` runs the original rule-exploration harness.

`cargo test --release --test rule_search search -- --ignored --nocapture` runs the search the current presets came from. It records what the cascade really feeds the 3D floor, then scores each rule and drift speed on how busy it stays without filling the box (`N=` sets how many random rules to try alongside the known ones, `PHONE=1` uses a phone-width feed). `cargo test --release --test feed_stats -- --ignored --nocapture` shows what reaches the floor over time.
`feed_vs_height` shows how the Game of Life band's height changes that, and `bench3d` times a 3D step (both `--ignored --nocapture`). For the search, `DIMS=nx,ny,nz` sets the 3D box size and `GOL_ROWS=` the Life band height.

...it's not great, and I'm not sure any of the rulesets are good for this use-case. For example crystal growth and pyroclastic consumes the world from any input. It was interesting to poke at nevertheless

## Graphics and performance

Aurora is the default for new visitors. Existing theme selections are preserved.
Drag the 3D view to orbit, scroll or pinch to zoom, and open the current rule
at the top right to edit the camera. The speed readout is simulation ticks
per second. Several ticks can be drawn in one frame.

The 3D simulation counts neighbours by visiting live cells and skips empty
blocks. This favours the sparse presets used here. Dense custom rules in
the search harness may take longer. The renderer batches exposed faces
facing the camera into a single draw. Pause leaves the last frame in place
until a change to the simulation, camera, layout or palette.

To compare browser builds, run [tests/bench-browser.js](tests/bench-browser.js)
in the console on a freshly loaded page with the default band heights. This
resets the run and leaves it paused. Use the same viewport, pixel ratio and
GPU for each build. The script steps to tick 800 and then measures three
24-frame intervals with three ticks per frame. The frame rate measures
animation callbacks and can be capped by the display. The tick timings
include undo history and exclude drawing.

## Renderer builds

Both builds share the simulation, UI and WGSL shaders. The WebGPU module
lives in `web/pkg/` and the WebGL 2 module in `web/pkg/webgl2/`. Deploy the
whole `web/` directory; `./deploy-george.sh` pulls `main`, builds and copies it
to automata.george.it.csiro.au if that commit isn't there yet. The WASM files are about 94 KB and 983 KB respectively
with gzip enabled.

The page probes WebGPU before importing a module. If the browser lacks
WebGPU or returns no adapter, it only downloads the WebGL 2 build. If WebGPU
fails during startup, the page replaces the canvas and retries with WebGL 2.
A lost WebGL context requires a reload, which resets the simulation.

With the preview running, Python Playwright and its Chromium browser
installed, run `python3 tests/renderers.py` to check backend selection,
downloads, controls, resizing and the unsupported-browser message.
