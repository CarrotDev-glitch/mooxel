# Mooxel port: Phase 1 handoff (26 December 2026, session 2)

## How to resume
Attach `mooxel_phase1.zip` (this code) and `Mooxel_Phase0_slim.zip` (specs, plan, samples).
Suggested first message: "Continue Phase 1 from the handoff."
The full `Mooxel_Phase0_final.zip` (888 reference frames) is not needed until Phase 2. The owner should keep it safe.

## Set up (Ubuntu 24 sandbox, as root)
    apt-get update && apt-get install -y rustc-1.91 cargo-1.91 rust-1.91-clippy rustfmt-1.91 gcc
    export PATH=/usr/lib/rust-1.91/bin:$PATH
    cargo test --all && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings
    cargo build --release -p mx-ffi
    gcc -Wall -Icrates/mx-ffi/include crates/mx-ffi/smoke.c target/release/libmx_ffi.a -lpthread -ldl -lm -o /tmp/smoke && /tmp/smoke

Editor check (needs Python Playwright and the fixed editor). The fixed editor is the slim package's
`tests/golden/app-original.html`, patched by `editor-save-fix/patch.py` and then `editor-preset-fix/patch.py`
(each takes: input output).

    python3 tools/editor_check.py /path/to/Mooxel-S_fixed.html basic text_edit muted untouched
    python3 tools/editor_check.py /path/to/Mooxel-S_fixed.html fx_removed fx_changed masks_changed resized_masked duplicated

## State
Passing on Linux: tests (round trip, undo/redo/recovery fuzz, typed edits, storage and crash cases), fmt, clippy, C smoke test.
The fuzz was also run once with 20,000 cases.
Done this session: typed reads and edits, asset commands, all duplicate copies kept in step, safe saving, local git repository.
Editor check (computed styles and data, not pixels): text, style, position, effects, masks, blend, resize of a masked layer,
mute and a duplicated layer reopened correctly with no page errors.
**Not checked in the editor:** 3D edits, grades, video effects, audio settings and tracking (no samples have them),
adding or removing assets, effects on a matte or SVG-filter layer. No template was reopened in the editor.

## Phase 1 exit (plan section 8)
Met: all 51 samples save to disk and reload losslessly. CI passed on windows-latest and ubuntu-latest (owner's repository, commit 95d4c70).

## Remaining
1. The code now lives in the owner's GitHub repository. Its history differs from the zip's, so copy changed files across.
2. Owner check of the README's "Not done yet" list: does any of it belong in Phase 1?
3. Then Phase 2 (renderer and colour). It needs `Mooxel_Phase0_final.zip` for the 888 reference frames.

## Watch out
- Typed values are views over the source JSON. Never write `css`, `data`, `html` or `media` directly in `mooxel.project`.
- The editor paints `filter` and `mask-image` from effect and mask data; `data.mfxBase` is the user's own filter.
- Samples have no `comp`, cut-out, roto, tracking, grade or 3D layer in v1 form.

## Owner decisions so far
Import both `motionforge.template` v2 and `mooxel.project` v1. Windows 10 22H2+ with a D3D12 GPU, one developer,
faithful port first, MP4/WebM in and out, GIF and PNG sequence export. Font recapture skipped for now.
Still assumed, not confirmed: distribution, and bundling of models and fonts.
