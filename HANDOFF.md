# Mooxel port: handoff to Phase 2 (26 December 2026)

Phase 1 is complete. Start Phase 2: renderer and colour.
Repository: https://github.com/CarrotDev-glitch/mooxel (a new session could not clone it without a login, so attach a zip).

## Attach to the new session
1. A zip of the repository (GitHub: Code, Download ZIP).
2. `Mooxel_Phase0_slim.zip`: plan, specs, shader catalogue, tolerances, the original editor, capture kit.
3. `Mooxel_Phase0_final.zip`: the 888 reference frames.

First message: "Start Phase 2 from HANDOFF.md."

## Phase 2 scope (plan section 8, about 6 weeks estimated)
- wgpu compositor, layer transforms, blend modes, masks.
- `mx-color`: full colour pipeline, curves, LUTs, built-in looks.
- Effects: blur, glow, shadow, chroma key.
- Golden-frame test harness, run in CI.
- Transitions (102 entries in the editor). Added by the owner on 26 December 2026; the plan's 6 weeks did not include them.
  Frames can be rendered from still images; video decoding is Phase 3 and drag onto cuts is Phase 4.
- **Exit:** still frames, transitions included, match the HTML editor within tolerance.

## First steps
1. Check what the sandbox and CI can render on (a software adapter such as lavapipe or WARP is untested here), and whether
   current wgpu builds with the Rust version below.
2. Build the golden-frame harness with one solid-colour case before writing effects.
3. `mx-color` next: `tests/golden/fixtures/colour.json` gives numeric checks without a GPU.
4. Then compositor, transforms, blend, masks, effects, and transitions last (they reuse all of these).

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

## Phase 2 progress (26 December 2026)
- Done: `mx-render` crate with headless wgpu 31, solid-colour render and readback, max-channel comparison,
  one golden test against `project/builtin-edit-transition@1.png`; CI installs Mesa Vulkan on Linux.
- Verified in the sandbox: wgpu 31 builds on Rust 1.91 and renders on llvmpipe (Vulkan).
- Not verified: the Windows (WARP) run and the CI change.
- The golden test passes the colour in directly; it does not read it from a project.
- `mx-color`: exposure, white balance, wheels, contrast, saturation and vibrance match all 15 cases in `colour.json` to 1e-6.
- `mx-color` missing: curves (the fixtures ignore them too), LUTs, looks, hue, shadows/highlights, offset, CDL, qualifier,
  windows, tone and gamut mapping, other input and output spaces, GPU shader.
- Blend: 27 modes in `blend.wgsl` pass within 2/255 against `blend.json` (`tools/blend_fixture.js`; the nine standard
  modes use formulas written there, the rest the editor's JS reference). Not checked against `frames/blend`. Missing:
  hue, saturation, color, luminosity, add, linear dodge, soft light, color dodge/burn, both dissolves.
- Left: resolve step, layer transforms, masks, blur, glow, shadow, chroma key, transitions.

### Resolve step and layer transforms (first part)
- `resolve::template_at` renders `builtin-edit-transition` from the project file: all three reference frames match, apart
  from one column of edge pixels in frame 0.
- It covers only plain solid rectangles on a transparent background, position keys, `linear` and `cubic-inout`. It reads
  the JSON directly, not through `mx-model`. `rects` draws up to 16 rectangles with rotation; resolve never sets rotation.
- Next: read through `mx-model`; backgrounds, gradients, radius, circles; scale, rotation and opacity keys; other easings.
