# Mooxel port: Phase 2 handoff (27 December 2026, Windows shader fix)

Phase 2 (renderer and colour). **Next task: apply the fix below and confirm PR #3 passes on Windows.** The exit test is also not met:
nothing new has been compared with editor frames.
Repository: https://github.com/CarrotDev-glitch/mooxel (public: cloning works without a login, pushing does not).

## Start of the next session
Apply `phase2-fxc-fix.patch` to branch `phase2-shapes` (at `638cb2e`), push, and read both CI jobs of PR #3.
It applies with `git apply phase2-fxc-fix.patch` and includes the two deletions. Do not merge until both jobs pass.

## The Windows failure (fixed locally, not yet run on Windows CI)
- `videofx.wgsl`: FXC aborted with an internal compiler error on the single 16-pass shader. It is now one module per
  pass (`src/videofx/`), moved by script with the maths unchanged.
- `grade.wgsl`: FXC also rejected it (X3500/X3511, a write to `left[axis]` inside a loop). CI never reached this,
  because `cargo test` stopped at `features`. Fixed with `select`.
- CI now runs `cargo test --all --no-fail-fast`. `resolve.rs` is deleted.
- Checked: all passes and all other `.wgsl` fragment shaders compile with Microsoft's `d3dcompiler_47.dll` (ps_5_1,
  debug and release flags) on HLSL from naga 31.0.1. Linux: tests, fmt, clippy pass on Rust 1.100.1.
- Old against new video effect output: 7 bytes differ by 1/255 (sharpen and vignette with a layer-mask region).
- Not checked: D3D12 pipeline creation and results on real Windows.

## Checking shaders against FXC without Windows
Generate HLSL with naga 31 (`hlsl-out`, shader model 5.1, `fake_missing_bindings`), then call `D3DCompile` from a small
mingw program under Wine with `WINEDLLOVERRIDES=d3dcompiler_47=n`. The DLL is in the Electron win32-x64 zip on GitHub.
Run `wine64` under `env -i`, or it crashes in this sandbox.

## Done
- `mx-render`: headless wgpu 31, readback, max-channel comparison, golden tests in CI (Mesa Vulkan on Linux).
- `mx-color`: exposure, white balance, wheels, contrast, saturation, vibrance. All 15 cases in `colour.json` to 1e-6.
- `mx-color`, CPU side only, checked against the editor's own code (`tools/colour_fixture.js`): the 16 input colour
  spaces (15 transfer curves, 11 gamuts, Bradford and CAT16), grading curves and their 1024 x 4 table, `.cube` parsing.
  `grade` (see the table below) uses them; the older `Grade` in `lib.rs` is still there and covers primaries only.
- Blend: all 38 modes of the editor's menu in `blend.wgsl`, within 2/255 of `blend.json` (`tools/blend_fixture.js`).
  Modes the editor leaves to the browser use the W3C formulas; add and linear dodge are plus-lighter. Not checked against
  `frames/blend`.
- `easing`: every easing of the keyframe engine, plus `step` and custom bezier, against `easing-engine.json`
  (`tools/easing_fixture.js`) and the Phase 0 `easing.json`. Templates can now use any of them.
- `rects`: the box painter. `resolve.rs` is gone; `tests/project.rs` now goes through `Gpu::render`.
  `builtin-edit-transition`: 720 pixels out in frame 0 (one edge column), 0 in frames 1 and 2, as before.
  The test now premultiplies both sides, because `render` returns straight alpha.
- `shapes-appearance`: 0.58% of pixels differ by more than 2/255 (was 0.55%), 0.18% by more than 8, worst 37.
- The two altered `builtin-edit-transition` frames were restored to the originals.
- Found: the editor draws a `triangle` layer as a rounded blue square. Copied as is.
- Chromium snaps a still box's origin and size to whole CSS pixels; animated boxes are not snapped here.

## Added in the session of 26 December
The owner asked that no frames be captured, so the "Frame check" column is blank. Nothing below was compared with a
frame from the editor.

| Item | Code | Checked against | Frame check |
|---|---|---|---|
| All 102 transitions | `transition`, `style` | the editor's own functions (`tools/transition_fixture.js`) | |
| Drawing a styled layer: 2D/3D transform, filters, clip, mask, opacity | `layer`, `layer.wgsl` | behaviour tests only | |
| Layer stack with blend modes and mattes | `layer` | behaviour tests only | |
| Pen, rectangle and ellipse masks | `mask` | behaviour tests only; rules read from the editor | |
| Gaussian blur, drop shadow, glow, disc blur, chroma and luma key | `effects` | behaviour tests only; glow, disc blur and key are translations of editor shaders | |
| Full grade (all input spaces, CDL, hue, shadows/highlights, tone and gamut mapping) | `mx-color::grade` | the editor's builder and CPU code (`tools/grade_fixture.js`) | |
| Curves, qualifier, LUTs, power window | `grade.wgsl` | shader against this port's CPU code; window only checked to have an effect | |
| 11 built-in looks | `tests/golden/fixtures/grade.json` | the editor's uniforms and CPU output where it has no curves | |
| Loop and ping-pong key wrapping | `easing::wrap_time` | unit test | |

## Added on 27 December
No editor frames exist for any of this, so "Frame check" stays blank.

| Item | Code | Checked against | Frame check |
|---|---|---|---|
| Project + time to frame, both formats | `scene`, `scene/`, `sample` | behaviour tests; all sample projects render without error | |
| CSS colours, gradients, shadows, filters, transforms | `css` | unit test | |
| Shape paths and strokes | `path` | unit test, one template behaviour test | |
| Media clips: fit, clip times, fades, transitions, two-clip dip | `scene/content.rs`, `scene/time.rs` | behaviour tests with a synthetic picture | |
| Track mattes, blend modes | `scene/matte.rs` | behaviour tests | |
| Grade from project data: extra nodes, packed LUTs, looks by name | `mx-color::project` | behaviour tests | |
| Video effects, key, transform, region masks | `videofx`, `videofx.wgsl` | one behaviour test (mosaic in the layer mask) | |
| Layer effects (29 ids) | `layer_fx`, `buffer`, `turbulence` | behaviour test of `invert` only; the rest are untested | |

`mx-render/tests/scene.rs` holds the behaviour tests.

## Added later on 27 December
- Layer effects now paint in the editor's order, read from its `compose` and `syncOverlays`: scanlines, vignette and
  halftone first (they are child elements), then the layer's own CSS filter, then effect filters in list order, then
  the last active reveal (a CSS mask). Before, all ran in list order.
- Overlays follow rounded corners and sit inside the border. A reveal no longer lets glow or shadow show outside the box.
- Then listed in `Rendered::skipped` (drawn since, see "Newly drawn"): motion paths, dashed/dotted/double borders, inset or additional box shadows, box
  shadows on path shapes.
- Tests: all 29 layer effects and the painting order (in `layer_fx.rs`); `tests/features.rs` for video effects, keys and
  regions, chroma and luma key, clip transform, loop and ping-pong, mask opacity and path keys, solo, template effect
  keys, an embedded PNG still and the skipped list.
- Template effect keys `{param: [[t, value, ease]]}` confirmed against the editor's loader.
- `layer_fx::apply` and `apply_stack` take the private `Buffer` type, so code outside `mx-render` cannot call them.

## Review against the editor (27 December, second session)
Read against `app-original.html`. No frames, so "Frame check" stays blank.

| Area | Result |
|---|---|
| Clip timing | Fixed: clips loop unless `vLoop` is "0"; time before the anchor holds `vIn`; freeze frames, reverse and speed ramps were missing |
| Fades, transition easing | Match |
| Video effects, chroma and luma key, keyframe easing | Match (effect shaders, key stages, defaults) |
| Pen, rectangle and ellipse masks | Combining, expansion, feather and invert order match |
| Track mattes | Fixed: the source is hidden unless `h` is 0; choke uses a square window; `cs: "l"` luma; white point floor |
| CSS values | Fixed: radial gradients without `circle` are ellipses; stops blend premultiplied; basic colour names |

`MediaSource` has a new `duration` method (default `None`). Phase 3 must supply it, or a looping or reversed clip
without `vOut` cannot be placed correctly.

## Newly drawn
| Item | Code | Checked against | Frame check |
|---|---|---|---|
| Motion paths | `scene/motion.rs` | the editor's script (read), behaviour tests | |
| Further, inset and spread box shadows, also on path shapes | `scene/boxes.rs` | behaviour tests; CSS rules | |
| Double borders | `scene/boxes.rs` | behaviour tests; stripe width from memory of Chromium | |
| Dashed and dotted borders | `scene/boxes.rs` | behaviour tests; **dash placement is an approximation of Chromium** | |

## Left
1. Frame comparisons for blend, grade, effects, masks, transitions and the items above (on hold: no frame capture).
2. Not reviewed in this pass: the box transform and filter path (`layer.rs`, `style`), the grade wiring in
   `scene/content.rs`, `object-fit`.
3. Seen, not checked: a matte source outside its own clip range gives an empty matte here; the editor may still draw
   it. `to top right` gradients and `hsl()` colours are reported as unsupported.
- **Exit (not met):** still frames, transitions included, match the HTML editor within tolerance, with CI passing
  (Windows fix not yet confirmed, see above).

### Not drawn
Listed in `Rendered::skipped`: text, buttons and icons (Phase 6); 3D (Phase 9); video pictures until a `MediaSource`
supplies them (Phase 3); stabiliser; layer warp, puppet, mesh warp, liquify (Phase 8); groups, compositions, effect
layers, multicam; gradient stops after the third.
Neither format stores an image or video background: the editor saves them as transparent.

Notes: `style_layer` takes `px`, output pixels per CSS pixel; what the editor's export uses for blur and perspective
has not been checked. Every pass uploads and reads back through the CPU in 8 bits, and layer effects and media fitting
run on the CPU: fine for stills, too slow for playback (Phase 3).

## New entry points
- `Gpu::render(project, t, width, height, scene::Options, &media)` returns the frame and what was skipped.
- `media::MediaSource` (implement it for decoded video in Phase 3); `media::Stills` for embedded images.
- `Gpu::video_effects`; `layer_fx::apply`; `mx_color::project::{look_names, apply_look, unpack_lut, build_nodes}`.
- `transition::style` / `ease`, `mask::parse` / `coverage_in`, `Gpu::style_layer`, `composite`, `grade`.
- Regenerate numeric fixtures with `node tools/<name>_fixture.js ../kit/tests/golden/app-original.html > ...`
  (no frames involved).

## References (inside the slim package)
- `docs/tolerances.md` (PROPOSED, never tested against a native render), `docs/shader-map.md`, `docs/catalogue.md`.
- `repo/tests/golden/fixtures/`: blend, colour, easing, grade, transitions. `kit/tests/golden/fixtures/`: motion keys,
  audio, shaders.
- Frames come from the ORIGINAL editor on a software renderer with web fonts blocked. Do not accept text results against
  them. Text is Phase 6.
- For `t-price`, `t-cond` and `t-squeeze`, use frames from the fixed build.
- A few cases differ slightly between capture runs (see the Phase 0 handoff, session 6).

## Open questions for the owner
- Dip to black through both clips was approved. Check whether the reference frames show the old behaviour.

## What Phase 2 builds on
- `mx-model`: typed reads and edits, undo/redo, journal, `Store`. See `README.md`. `state` and `data_attr` are now
  public.
- `mx-import`: lossless round trip of all samples. `mx-ffi`: C interface (no render call yet).

## Set up (Ubuntu 24 sandbox, as root)
    apt-get update && apt-get install -y rustc-1.91 cargo-1.91 rust-1.91-clippy rustfmt-1.91 gcc mesa-vulkan-drivers libvulkan1
    export PATH=/usr/lib/rust-1.91/bin:$PATH
    cargo test --all && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings
    cargo build --release -p mx-ffi
    gcc -Wall -Icrates/mx-ffi/include crates/mx-ffi/smoke.c target/release/libmx_ffi.a -lpthread -ldl -lm -o /tmp/smoke && /tmp/smoke

Editor check (Python Playwright; fixed editor = `app-original.html` patched by `editor-save-fix/patch.py`, then
`editor-preset-fix/patch.py`, each taking input and output):

    python3 tools/editor_check.py /path/to/fixed.html basic text_edit muted untouched
    python3 tools/editor_check.py /path/to/fixed.html fx_removed fx_changed masks_changed resized_masked duplicated

## Phase 1 state
CI passed on windows-latest and ubuntu-latest (commit 95d4c70). C smoke test and editor check are not in CI.
Not editable yet: clip timing (needed for Phase 3), background, canvas, captions, markers, mixer, cut-out, roto,
puppet, tracking. Not tried in the HTML editor: edits to 3D, grades, video effects, audio settings, assets, and edited
templates.

## Watch out
- Never write `css`, `data`, `html` or `media` directly in `mooxel.project`; use typed edits.
- The editor paints `filter` and `mask-image` from effect and mask data; `data.mfxBase` is the user's own filter.
- `live`, `shp`, `sp` are preserved here; the HTML template loader drops them.
- Samples have no `comp`, cut-out, roto, tracking, grade or 3D layer in v1 form.

## Owner decisions so far
Import both `motionforge.template` v2 and `mooxel.project` v1. Windows 10 22H2+ with a D3D12 GPU, one developer,
faithful port first, MP4/WebM in and out, GIF and PNG sequence export. Font recapture skipped for now.
Still assumed, not confirmed: distribution, and bundling of models and fonts.

