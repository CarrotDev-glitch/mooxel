# Mooxel port: Phase 2 handoff (26 December 2026)

Phase 2 (renderer and colour) is in progress and far from complete.
Repository: https://github.com/CarrotDev-glitch/mooxel (public: cloning works without a login, pushing does not).

## Start of the next session
Attach `Mooxel_Phase0_slim.zip` (plan, specs, original editor) and `Mooxel_Phase0_final.zip` (reference frames).
First message: "Continue Phase 2 from HANDOFF.md."

## Repository state
- PR #1 is merged; CI passed on Windows and Ubuntu for it.
- The resolve step is on branch `phase2-mx-render-resolve-am`. Check that it has been merged into `main`.
- Its first commit held altered copies of `builtin-edit-transition@0.png` and `@2.png`. Before merging, both must be
  replaced by the originals from `Mooxel_Phase0_final.zip`, and CI must pass. Never regenerate reference frames.

## Done
- `mx-render`: headless wgpu 31, readback, max-channel comparison, golden tests in CI (Mesa Vulkan on Linux).
- `mx-color`: exposure, white balance, wheels, contrast, saturation, vibrance. All 15 cases in `colour.json` to 1e-6.
- Blend: 27 modes in `blend.wgsl`, within 2/255 of `blend.json` (`tools/blend_fixture.js`; nine standard modes use
  formulas written there, the rest the editor's JS reference). Not checked against `frames/blend`.
- `resolve::template_at` and `rects`: `builtin-edit-transition` renders from its file. Three reference frames match,
  apart from one edge column in frame 0. Plain solid rectangles, transparent background, position keys, `linear` and
  `cubic-inout` (bezier .65,0,.35,1) only. Reads JSON directly, not through `mx-model`. Up to 16 rectangles; rotation
  is drawn but never resolved.

## Left
1. Resolve: read through `mx-model`; backgrounds, gradients, radius, circles, paths, strokes; scale, rotation and
   opacity keys; other easings; `mooxel.project` pixel geometry. `shapes-appearance` is a good next case.
2. Compositor for whole projects (layers joined to blend modes), masks.
3. Blend: hue, saturation, color, luminosity, add, linear dodge, soft light, color dodge, color burn, both dissolves.
4. Colour: curves, LUTs, looks, hue, shadows/highlights, offset, CDL, qualifier, windows, tone and gamut mapping,
   other colour spaces, GPU shader.
5. Effects: blur, glow, shadow, chroma key.
6. Transitions: all 102 (added by the owner on 26 December 2026, on top of the plan's 6-week estimate).
- **Exit:** still frames, transitions included, match the HTML editor within tolerance, with CI passing.

## References (inside the slim package)
- `docs/tolerances.md` (PROPOSED, never tested against a native render), `docs/shader-map.md`, `docs/catalogue.md`.
- `tests/golden/fixtures/`: colour, easing, motion keys, shaders.
- Frames come from the ORIGINAL editor on a software renderer with web fonts blocked. Do not accept text results against
  them. Text is Phase 6.
- For `t-price`, `t-cond` and `t-squeeze`, use frames from the fixed build.
- A few cases differ slightly between capture runs (see the Phase 0 handoff, session 6).

## Open questions for the owner
- Dip to black through both clips was approved. Check whether the reference frames show the old behaviour.

## What Phase 2 builds on
- `mx-model`: typed reads (`geometry`, `style`, `effects`, `masks`, `blend`, `three_d`, `media`, `assets`), typed edits,
  undo/redo, journal, `Store`. See `README.md`.
- Typed values are strings and JSON as the editor wrote them. Geometry is relative fractions in templates and CSS pixels
  in `mooxel.project`, so the renderer needs a resolve step that turns both into one form, including CSS colour,
  gradient and transform parsing. None of that exists yet.
- Background, canvas and colour grades are not typed yet.
- `mx-import`: lossless round trip of all 51 samples. `mx-ffi`: C interface.

## Set up (Ubuntu 24 sandbox, as root)
    apt-get update && apt-get install -y rustc-1.91 cargo-1.91 rust-1.91-clippy rustfmt-1.91 gcc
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
Not tried in the HTML editor: edits to 3D, grades, video effects, audio settings, assets, and edited templates.
Not editable yet: clip timing (needed for Phase 3), background, canvas, captions, markers, mixer, cut-out, roto, puppet,
tracking.

## Watch out
- Never write `css`, `data`, `html` or `media` directly in `mooxel.project`; use typed edits.
- The editor paints `filter` and `mask-image` from effect and mask data; `data.mfxBase` is the user's own filter.
- `live`, `shp`, `sp` are preserved here; the HTML template loader drops them.
- Samples have no `comp`, cut-out, roto, tracking, grade or 3D layer in v1 form.

## Owner decisions so far
Import both `motionforge.template` v2 and `mooxel.project` v1. Windows 10 22H2+ with a D3D12 GPU, one developer,
faithful port first, MP4/WebM in and out, GIF and PNG sequence export. Font recapture skipped for now.
Still assumed, not confirmed: distribution, and bundling of models and fonts.

