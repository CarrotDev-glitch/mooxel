# Next session: build the inspector (handoff, 30 December 2026)

**State.** `phase4-split` on GitHub was at `7f6920d` (transitions) on 30 December. On top of it are commits for
grid and track moves, overlapping transitions, and this note, handed over as patches. Check GitHub
first: GitHub wins. No patches need applying to `repo/` in the package.

**Not verified.** The WinUI code of those commits was never compiled or run, and CI has not seen them. The owner
builds with `cargo build --release -p mx-engine`, then `dotnet run -c Release` in `ui/Mooxel`. Ask for that result
first and fix what fails. Phase 3 is not signed off.

**Task: inspector** (plan, Phase 4): appearance, gradients, per-corner radii, shadow, glow.
- Source of behaviour: `kit/tests/golden/app-original.html`. Read the inspector code there before writing.
- Still open after it: colour panel, gizmo (then grid snap, rulers, guides).
- Pattern to follow: an `Edit` in `mx-model` (undoable, refuses locked layers), an op in `mx-engine`, then `ui/`.
- Check: `cargo test -p mx-model -p mx-engine` (needs ffprobe), clippy, `ui/EngineCheck` (needs .NET 10).
- Never regenerate, edit or re-save anything under `tests/golden/frames/`.

---

# Latest: transitions overlap both clips, as in the HTML editor (29 December 2026)

- `Project::transition` (`mx-model/src/transitions.rs`) follows `addTransition`, `trPlan`, `trUnwind` and the black
  fades. Video clips only, on any layer. `Edit::Transition` is gone.
- The window draws a box over the cut. Click it, then Delete removes it and a name replaces it.
- Playback timing was compared with `applyFx`: same start, end, default length and easing. Not changed.
- Checked on Linux: model and engine tests, clippy, EngineCheck. WinUI code NOT compiled or run.

---

# Latest: grid, track moves, roll and slide over transitions, audio track locks (29 December 2026)

- Grid: a 12 by 6 guide over the picture. No snap to it, since nothing can be dragged on the picture yet.
- Drag a clip up or down to change track, or below the last lane for its own. One clip; video or sound onto its own kind.
- Roll and slide find clips overlapping in a transition; roll keeps the overlap (the HTML editor removes it).
- Audio track lock is the lock on the track's root layer. `p1.mtrk` is motion tracking, so older notes were wrong.
- Checked on Linux: model and engine tests, clippy, EngineCheck. WinUI code NOT compiled or run.
- Parity gap: adding a transition does not overlap the two clips as `addTransition` and `trPlan` in the HTML do.

---

# Latest: transitions on the timeline (29 December 2026)

- Added: `Edit::Transition`, timeline ops 8 and 9, a Transitions strip (click applies to the selected clip, drag
  drops on a clip), Remove, an orange mark on clips. Clip lines gained two transition lengths before the name.
- Checked on Linux: model and engine tests, clippy. WinUI code NOT compiled or run.
- Still open: roll and slide across overlapping transition pairs; autosave; export. Next: inspector.

---

# Latest: timeline patches pushed, package rebuilt (29 December 2026)

- `phase4-split` is at `ceb33df` on GitHub, with every timeline patch in it. Nothing left to apply.
- The owner applied the patches and tested; results were not reported. CI result for `ceb33df` not seen.
- A pull request into `main` was not confirmed. Check PR #4 too. Do not merge for the owner.
- Not done: transitions at a cut, autosave, export. Next: slice 5 (inspector).
- Older entries below that say "Not pushed" or "handed over as a patch" are history.

---

# Latest: clock past the end after turning Loop off (29 December 2026)

- Owner saw 135.46 / 75.58 s. The time heard kept what earlier loop wraps had added. Fixed in `mx-output`, with a
  test that failed before. One commit, as a patch.

---

# Latest: zoom out past fit (29 December 2026)

- Zooming out goes on until the furthest clip ends halfway across. Shift+Z still fits the timeline to the width.
  One commit, as a patch. Not built or run on Windows.

---

# Latest: Ctrl+wheel over the whole timeline (29 December 2026)

- Ctrl+wheel was heard only over the lanes canvas. Now over the layer names, the space under the lanes and the
  scrollbar too, with a bigger step. One commit, as a patch. Not built or run on Windows.

---

# Latest: blurry window and dialogs (29 December 2026)

- Owner's screenshot: app and Open dialog blurred. Added `ui/Mooxel/app.manifest` (PerMonitorV2), one commit, as a
  patch. Not built or run on Windows.

---

# Latest: timeline bugs from the owner's test (29 December 2026)

## State
- `phase4-split`: one commit on top of the J K L and loop commit, handed over as a patch.
- Linux: `cargo test --all` 157 passed, clippy clean, `EngineCheck` passes. WinUI changes NOT compiled or run.

## Fixed
- Group move kept only the last clip's place (each write replaced the whole row table) but shifted every clip's footage.
- A dragged clip showed its old place until the engine answered. The window now shows the result at once, and the
  engine raises `revision` for refused and empty edits too.
- Zoom was capped at 1x for short videos.
- Shift+click selects as Ctrl+click does, and both can start a group drag.
- Shortcuts: `Root` now takes the focus. A likely cause, not reproduced: needs the owner's test.

---

# Latest: J K L with sound, K stepping, looping (29 December 2026)

## State
- `phase4-split`: one commit on top of slices 3 and 4, handed over as a patch.
- Linux: `cargo test --all` 156 passed, clippy `-D warnings` and fmt clean, release `mx-engine` and `EngineCheck` pass.
- NOT compiled or run: the WinUI changes. Sound has not been heard on a device.

## Done
- `Transport::fill` plays every speed, forwards and backwards; `tick` is gone. The engine shuttles
  (`mx_engine_shuttle`), no longer the UI by seeking. `Status` has `rate`.
- Holding K, J and L step a frame (silent).
- Loop button (`mx_engine_loop`): normal playing goes round between in and out, or the whole timeline.

## Gaps
- Pitch follows speed. Backwards video may update unevenly, as decoders only read forwards.
- There is no export in the native app yet. When there is, it should offer the in/out range.

---

# Latest: slices 3 and 4 built (rest of the timeline) (29 December 2026)

## State
- `phase4-split`: one commit on top of slice 2, handed over as a patch.
- Linux: `cargo test --all` 153 passed (timeline test rerun alone after a test-only fix), clippy `-D warnings` and fmt
  clean, release `mx-engine` and `EngineCheck` pass.
- NOT compiled or run: all WinUI code, now including `MainWindow.Timeline.cs`. Windows build and hand test needed.

## Done
- `mx-model/marks.rs`: markers (`p1.markers`), in/out (`p1.io`), moving several clips, moving and deleting keys.
  `mx_engine_timeline`, `mx_engine_marks`. Clip lines: `... hidden locked kind volume name`.
- UI: ruler, zoom (Ctrl+wheel, + -, Shift+Z), scrollbar, follow, Left/Right (Shift: 10), Home/End, PageUp/Down, J K L,
  snap button and N, M, I, O, Alt+X, Ctrl+click, Ctrl+Shift+click on sound, box select, Ctrl+A, group move,
  key diamonds (drag, Del), volume line, Ctrl+Alt(+Shift)+, . for 10-frame slip (slide).
- Markers, in/out and keys match in the patched HTML editor after reload.

## Gaps
- J/L faster than 1x and backwards step the picture by seeking, without sound. K+J/L frame step not done.
- In/out do not loop playback or limit export.
- Keys are not moved by group drag (same as a single drag).

## Next: slice 5 (inspector).

---

# Latest: slice 2 built (layer headers) (29 December 2026)

## State
- Branch `phase4-split`: `phase3-media` (`4a80377`) + slice 1 + slice 2, handed over as patches. Not pushed, no CI yet.
- Linux: `cargo test --all` 152 passed, clippy `-D warnings` and fmt clean, release `mx-engine` and `EngineCheck` pass.
- NOT compiled: the WinUI app (lane headers, rename dialog, locked clips not draggable). Windows CI or the owner's PC.
- Slice 1 has no Windows test result from the owner yet.

## Done
- `Edit::Rename`, `Hide`, `Lock`, `Reorder` in `mx-model/src/headers.rs`, each for every clip of a track.
  `mx_engine_layer` (`LayerOp` in `Engine.cs`). Clip lines are now `... keys hidden locked name`.
- Locked (own or group) clips refuse trim, split and delete; a roll, slide or ripple trim touching one is refused.
- Fixed: split and duplicate list the copy above its source in `state.t.k` (it was below).
- Checked in the patched HTML editor after reload: names, hidden, locked, tree order and layer order match for
  original, edited and split files. Not checked there: picture.

## Known gaps
- Ripple delete still moves later locked clips, as the HTML editor's `rippleShift` does.
- Audio track locks in `p1.mtrk` are still not read.

## Next: slice 3 (ruler, zoom, scroll, frame step, J K L, snap), see the list below.

---

# Latest: slice 1 built (split, delete, duplicate) (29 December 2026)

## State
- Base `phase3-media` at `4a80377`; slice 1 is one commit on top, handed over as a patch. Not pushed, no CI yet.
- Linux: `cargo test --all` 149 passed, clippy `-D warnings` and fmt clean, `EngineCheck` passes.
- NOT compiled: the WinUI app (`MainWindow.xaml.cs`, keys S, Del, Shift+Del, Ctrl+D). Windows CI or the owner's PC.

## Done
- `Edit::Split`, `Delete{ripple}`, `Duplicate` in `mx-model/src/clips.rs`; `mx_engine_clip`; `Media::adopt`
  (new layers find their files); project length, clock and status follow an edit.
- `easing.rs` and `sample.rs` moved to `mx-model`.
- Fixed: trims now update `state.v.d[id].r`, which the HTML editor applies on open.
- Editor rows are pixels at a fixed px/second: lengthening widens `row-bg`.
- Checked in the HTML editor (patched with `kit/editor-save-fix/patch.py`): original, split, ripple delete and
  duplicate files open with the right ranges (one 1 ms rounding). Not checked there: picture, layer names, keys.

## Differences from the HTML editor, and known gaps
- Lengthening the project stretches only non-video, non-audio clips that ran to the old end.
- Audio tracks locked through `p1.mtrk` are not read; only layer lock (`cls`, `state.t.m`).
- Q/W and slide move a split part's own keys, but the editor reads the first part's keys on open (older
  behaviour, an existing test expects it). Matters only for keyframed split clips. Ripple delete handles it.
- Project length limit stays 600 s.

## Next: slice 2 (layer headers), see the entry below.

---

# Latest: Inspector + Timeline research; NO CODE CHANGED (29 December 2026)

## Next session: start here
**Do not audit again. Do not re-read the whole code or HTML editor. This entry is the map. Start writing slice 1.**
The owner is short on tokens: build one slice, test, commit, hand over its patch, then start the next.
Owner's request: "Complete all of Inspector and Timeline", no mistakes.

## State
- Base: `phase3-media` at `d9616a4` (same as package `_33` `repo/`). This entry is the only change on top.
- PR #4 into `main` open, not merged (from the last handoff, not re-checked). `main` is `1f2de7f`.
- CI on `d9616a4`, last seen: one Ubuntu job passed, other jobs incl. Windows still running. `c50a84c`: not read.
- Linux, this base: build OK, `cargo test --all` 142 passed. Clippy, fmt, `EngineCheck` not run this session.

## Sandbox setup (worked)
    apt-get update
    apt-get install -y rustc-1.97 cargo-1.97 rust-1.97-clippy rustfmt-1.97 mesa-vulkan-drivers libvulkan1 dotnet-sdk-10.0 libasound2-dev pkg-config
    export PATH=/usr/lib/rust-1.97/bin:$PATH MOOXEL_REQUIRE_FFMPEG=1     # ffmpeg already installed
    timeout 290 cargo build --all-targets > /tmp/build.log 2>&1          # 1 core: run again until it finishes
    timeout 290 cargo test --all --no-fail-fast > /tmp/test.log 2>&1
- NuGet is blocked, so WinUI cannot compile here; Windows CI is the real check. PyPI wheels `winui3-Microsoft.UI.Xaml`
  (`.Controls`, `.Input`, `.Controls.Primitives`) download with `pip download --no-deps --only-binary=:all:
  --platform win_amd64 --python-version 3.12`. Not opened: that they hold usable type stubs is unconfirmed.
- HTML editor runs headless: copy `kit/tests/golden/app-original.html`; Playwright at
  `/usr/local/lib/node_modules_global/playwright`, args `--use-gl=angle --use-angle=swiftshader
  --enable-unsafe-swiftshader --allow-file-access-from-files`; abort http requests; wait for `window.MFTemplates`;
  `MFTemplates.loadStrict(json)`; mouse-click a `.scene-el` to fill the inspector (`MF.select` does not).
- Round trip of a saved `mooxel.project` (never done): `app-original.html` opens only templates. Inject
  `kit/editor-save-fix/save.js`, call `_mfAutosave.openText(text)`, reload.

## Code map
- `mx-model/command.rs`: `Command` (AddLayer, RemoveLayer, MoveLayer, SetName, SetField, SetKeys, SetPath, Batch);
  `apply` returns the inverse. `SetPath` is internal (`check_public` refuses it), so new operations go in `Edit`.
- `mx-model/edit.rs`: `Edit` = Geometry, Style, Text, Effects, Masks, Blend, ThreeD, MediaData (refuses
  vIn/vOut/vAnchor), ClipRange, ClipShift, ClipSlip. Helpers `data_writes`, `style_writes`, `media_data`,
  `row_write`, `clip_shift`, `MIRRORS`. Typed edits write all copies.
- `mx-model/timeline.rs`: `rows()` (EMPTY for templates: no trimmable clips), `track()` (`segOf`), `drag_limits`,
  `trim()`, test helper `project()`. `view.rs`: geometry, style, effects, masks, blend, data_attr.
  `history.rs`: `Session`. `css.rs`: `declarations`, `set`, `check`.
- `mx-import/src/lib.rs` `export`: `register_new_layers` adds only `state.v` and `state.x` for new layers. It does
  NOT add `state.c`, `b`, `t`, `k.dp`, `g` or `p1.*`; new operations must write them. `prune` removes only ids
  present at import, so delete must remove state itself (layers made by split would be missed).
- `mx-engine/lib.rs`: C functions, `Status` (mirrored in `Engine.cs`), clip lines
  `id lane start end low high trims keys name` (tabs). `worker.rs`: command loop, `Versions`, `trim()`, `edited()`,
  `timeline()`, `refusal()`. A new call needs: `Command` + extern fn, worker arm, `Engine.cs` DllImport,
  `ui/EngineCheck/Program.cs`.
- `ui/Mooxel`: `MainWindow.xaml` (rows: preview, transport, timeline, note), `MainWindow.xaml.cs` (`Clip.Parse`,
  `DrawTimeline`, pointer handlers, `Snapped`, `Shortcut`, `Save`/`Keep`). WindowsAppSDK 2.7.2. No `app.manifest`.

## Renderer (`mx-render/src/scene.rs`, `scene/content.rs`)
- Keys read: `posX posY width height` (% of artboard), `rotation` (deg), `scale`, `opacity` (%), `blend`.
  Keyed rotation or scale replaces the whole CSS transform with rotate + scale.
- Artboard px: 16:9 560x315, 1:1 400x400, 9:16 220x391, 4:5 320x400; template `canvas.ref`.
- Hidden when `state.t.m[id].visible == false`; solo from `p1.trk`. Order: layer array, stable sort by `z-index`.
- NOT drawn: text, button, icon, model3d, group, comp, fx. So Typography edits would not show (Phase 6).
- Fill: `background-image` gradient, else `background`, else `background-color`; `border`; `border-radius`.
  Path shapes (`data-mfPath`) take fill/stroke from the `.mf-shape-fill` / `.mf-shape-stroke` markup in `html`
  (templates: `path`, `stroke`), so CSS background/border edits do not affect mooxel.project path shapes.

## Project state shapes (`mooxel.project`, seen in `mx-import/tests/data/video.mooxel.json`)
- `state.c`: `[{id:"row-bg",left:"0px",width:"1380px"},{id:"row-<id>",left,width}]`
- `state.b[id]`: `{left,top,width,height,transform,opacity,translate}`
- `state.t`: `{m:{id:{id,kind:"layer",type,visible,locked,renamed,name}}, k:{root:[ids],id:[]}, p:{id:"root"}}`
- `state.v`: `{ids:[..], d:{id:{m:{vMuted,vAnchor,vIn,vOut,vLoop}, s:segOf, op, r:[in,out]}}}`
- `state.k.dp[id]: ""`; `state.s[id]` keys; `p1.trk[id]: {mute,solo}`; `p1.markers`; `p1.io: {in,out}`
- Lock is also layer `cls: true` and class `mf-locked`. New layer ids are `el-new-N`.

## HTML editor behaviour (line numbers in `app-original.html`)
- Split (`splitClip` 14523): refuse within 0.04 s of an edge. Copy goes right after the original, gets the keys,
  name without " Copy", `data.segOf` = original's segOf or id, `data.mfOp="1"`. Video/audio:
  `mid = vIn + max(0, t - vAnchor) * vSpeed`; first `vOut = max(vIn+0.05, mid)`; second `vIn = mid, vAnchor = t`;
  remove `vFadeOut,vTrOut` from the first, `vFadeIn,vTrIn` from the second. Rows `[in,t]`, `[t,out]`.
  S splits the selected clips, else every clip under the playhead except the background.
- Delete (`deleteClips`, after 14600): skips locked. Ripple: merge the deleted ranges, last first, move EVERY clip
  on all tracks starting at or after each range end back by its length, with `vAnchor` and ALL their keys.
- Duplicate (`duplicateClips`): paste at the selection's latest end, same track (`segOf` = root), keys inside
  [in,out] copied and shifted (`dupKeysInto` adds boundary keys); lengthens the project if needed.
- Freeze (`freezeFrame`, 2 s): split, third layer `vFreeze=1, vIn=srcT, vOut=srcT+0.05, vAnchor=t, vSpeed=1,
  vMuted=1, vLoop=1`, no fades; later clips ripple by 2 s. Detach audio: new audio layer copying
  `vIn vOut vSpeed vVol vLoop vAnchor vFadeIn vFadeOut`; video gets `vMuted=1, vDetached=1`.
- `p1` collector 39366. Marker fields not read (popup at 39198: name, length).

## Inspector in the HTML editor
- Shape: Transform (X Y W H %, aspect link, rotation, scale; keyframe diamond each); Shape (radius px, per-corner);
  Appearance (opacity slider+key, Shadow None/Soft/Hard, Glow None/Subtle/Strong, blend+key); Fill & outline
  (Gradient/Solid/None, colour, outline None/Solid/Dashed/Dotted, width, colour); Extra fills & strokes; Motion path;
  Masks; Track Matte; Light Options.
- Text: Typography (font, weight, size, width, leading, tracking, word, align, style, case, features, box,
  vertical, paragraph, indent, colour, opacity, swatches, gradient/outline/shadow/highlight), then as above.
- Video/audio inspector: NOT captured (`_mfVidInspect`).
- Keyable: `posX posY width height rotation scale opacity` (32486). Effect params: editing a keyed one sets a key
  at the playhead (same for transform assumed, not read).
- Shadow/glow (22123, 22313) are layer effects `{u,id,on,p}` in `data-mfx`; `Edit::Effects` already writes them.
  shadow soft `{o:35,dir:90,d:24,bl:45}`, hard `{o:80,dir:45,d:14,bl:0}`, colour `#000000`;
  glow subtle `{r:25,i:55}`, strong `{r:60,i:95}`, colour `#8FB0FF`. None removes the effect and its keys;
  a preset clears that effect's keys; other values show as Custom. New `u`: any unique string.
  Fields: offset X/Y = cos/sin(dir)*d*0.5 (±50), blur = bl*0.5; glow radius = r*0.6 (0..60), intensity.
- Fill (10623-10960): `none`; solid hex; `linear-gradient(135deg, #a, #b)`, or with `rgba() p%` stops (2 to 8).
  Defaults `#FF4D6D #8B5CF6`, 135, radius 16. Radius `Rpx` or `tl tr br bl`. Border `none` or `Wpx style colour`,
  width 0..60, turning on sets 2. Saved files may hold `rgb()` colours and border longhands: parse both.

## Plan 7a behaviours still to do
Box select; Ctrl+Shift+click an audio clip selects it and earlier ones on its track; strong blue selected frame;
narrow clips hide duration, keep name; volume (dB) line reacts only when very close; background clip spans the
project; horizontal scrollbar always visible. (Q/W, `[ ]`, roll are done.) Playback clock: audio is master.

## Work left, in slices (proposed order, nothing built)
1. `Edit::Split`, `Delete{ripple}`, `Duplicate` in a new `mx-model` file with all state writes; engine calls; keys
   S, Del, Shift+Del, Ctrl+D. Test undo equals original, and open the saved file in the HTML editor.
2. Layer headers: name, rename, hide, lock (trims must refuse locked), reorder (array AND `state.t.k.root`).
3. Ruler times, zoom, scroll, frame step, Home/End, J K L, snap toggle, 10-frame slip/slide.
4. Markers, in/out, multi-select, box select, keyframe diamonds (move, delete), rest of 7a.
5. Inspector: engine "properties of layer" call + set calls; transform with keys, opacity, blend.
6. Inspector: shadow, glow, radius, fill, gradient, outline; media volume, speed, fades.
7. Masks, track matte, motion path, extra fills/strokes, lights (in the HTML inspector; plan line does not name
   them). Typography waits for Phase 6. Gizmo, colour panel, transitions browser are not part of this request.

Never regenerate, edit or re-save anything under `tests/golden/frames/`.

---

# Latest: CI crash fixed, app run on the owner's PC (29 December 2026)

## State
- Branch `phase3-media` at `c50a84c`, PR #4 into `main` **open, not merged**. `main` is at `1f2de7f`.
- CI passed on Windows and Ubuntu at `4a6de7f`. CI for `c50a84c` was still running when this was written: check it.
- Both builds work on the owner's PC (`mx-engine` release and the WinUI app, x64). Clone: `C:\Users\hp\Downloads\mooxel`.

## Done this session
- Fixed the Windows CI crash (`STATUS_ACCESS_VIOLATION` in the `mx-engine` tests). Likely cause, from reading
  cpal 0.16.0: its process-wide device enumerator is made on the first engine thread, and COM is closed when that
  thread ends. `mx-output/src/device.rs` now makes it on a thread that never ends. CI passed once with this.
- A first fix (one shared GPU device) did not help and was reverted.
- A timeline click on an empty part or the ruler no longer clears the selection; Escape still does.

## Seen by the owner in the app
- Opening a video, saving a project, trimming and snapping work.
- Not reported yet: playback smoothness and sound, ripple, roll, slip, slide, move.
- The window "seems low quality". Not settled whether blurry or plain. There is no `app.manifest`; the DPI
  awareness value in Task Manager was asked for and not reported.
- A test step "press [, then ]" is wrong as written: after `[` the playhead is at the clip's start, so `]` is
  refused until the playhead is moved.

## Next
1. Check CI on `c50a84c`, confirm playback, then the owner merges PR #4.
2. New branch `phase4-split` from `main`: split a clip at the playhead.
3. Then marks and autosave. Inspector, colour panel, gizmo and transitions browser are not started
   (Phase 4 roughly 25% done, a judgement from the plan's feature list).

## Working notes
- The owner uses PowerShell in VS Code. Give ready-to-paste commands. Do not merge for them.
- The assistant's sandbox could read the public repository but had no login to push.
- The `SHA256SUMS` of the `_32` package was stale (matched `ba47793`), and its `repo/` was two commits behind.

---

# Latest: Phase 4 snapshot integrated (29 December 2026)
- Applied the missing `phase4-timeline`, `phase4-trim`, `phase4-save`, and `phase4-tools` patches as separate commits
  after the already-present shell and proxy-wait work. The result matches `repo/`, including `PROXY_HEIGHT = 1080`;
  no branch-only Phase 4 work was discarded.
- Fixed the proxy readiness engine test so it observes the open/preparation state before asking to play, using a
  long fixture so a fast encoder cannot complete the proxy before the assertion.
- Validation and CI follow-up: pending in this session.

---

# Latest: move, snapping, roll, slip, slide (29 December 2026)
- Added (`phase4-tools.patch`, applies after `phase4-save.patch`): drag a clip to move it; drags snap within 7 px
  to the playhead, keyframes and clip edges, else to whole frames (Alt drags freely). E rolls the cut to the
  playhead; Alt+`,` `.` slips and Alt+Shift+`,` `.` slides by one frame. Split clips share a lane.
- Fixed: Q and W closed the gap for sound clips too; the HTML editor does so for video only.
- As in the HTML editor, a dragged clip takes its footage but not its keyframes.
- Not ported: split (so roll and slide only work on projects that already hold split clips), moving a clip to
  another track, multi-select and box select, marks, grid, transitions at a cut (roll and slide look only for
  clips that meet, not overlapping transition pairs), 10-frame slip and slide.
- Checked on Linux: fmt, clippy, tests, `EngineCheck`, the window's C# against stand-in types.
  **Not run: Windows build, WinUI app.**
- Next: split, then marks and autosave. Better after the owner has run the app.

---

# Latest: saving (29 December 2026)
- Added (`phase4-save.patch`, applies after `phase4-trim.patch`): Save button, Ctrl+S, Ctrl+Shift+S (save as), an
  "unsaved changes" title, and a question before Open or closing the window would lose edits.
- A project file is written back to itself; the first save of each opened file copies it to `<name>.json.bak`.
  A video opened directly asks for a `.json` name, and that file holds the whole video.
- A frame that cannot be drawn no longer discards the project, so edits can still be saved.
- Not covered: no autosave or crash recovery (`mx_model::Store` is not used yet); edits are lost if the app
  crashes. A file changed by another program while open is written over (the `.bak` holds it as of the save).
- Checked on Linux: fmt, clippy, 137 tests, `EngineCheck`, the window's C# against stand-in types.
  **Not run: Windows build, WinUI app.** The owner will test later. The saved file has not been opened in the
  HTML editor.
- Next: snapping, then roll, slip and slide; autosave.

---

# Latest: clip selection and trims (29 December 2026)
- Added (`phase4-trim.patch`, applies after `phase4-timeline.patch`): click a clip to select it; drag its edges;
  `[` `]` trim to the playhead; Q W ripple trim; Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z undo and redo; Esc clears.
  The strip above the lanes moves the playhead without selecting.
- Model: `mx-model/src/timeline.rs` (rows, limits, trims), `Edit::ClipRange` and `Edit::ClipShift`. The engine now
  holds a `Session`, and mixes the sound again after each edit. `mx-render` reads rows through `Project::rows`.
- **Edits are not saved.** Closing the app or opening a file loses them.
- Differences from the HTML editor: a frozen clip keeps its frame when its start is trimmed (the editor changes
  `vIn`); no snapping, box select, multi-select, roll, slip or slide yet.
- Clips split from one another share a track for ripple and drag limits, but are still drawn on separate lanes.
- The engine tests now run one at a time. **A guess** at the Windows CI access violation (two tests each made a
  GPU device at once). Not reproduced; the CI log has not been seen.
- Checked on Linux: fmt, clippy, 135 tests, `EngineCheck`, and the window's C# against stand-in types.
  **Not run: Windows build, WinUI app** (so `[` `]` keys, pointer capture and drawing are untested).
- Next: saving, snapping, then roll, slip and slide.

---

# Latest: read-only timeline (28 December 2026)
- ca46bf0 on `phase3-media` (PR #4, open): Ubuntu CI passed; Windows CI failed with STATUS_ACCESS_VIOLATION in the
  `mx-engine` test process. Cause unknown, not addressed. Local build and owner's preview were fine.
- Added (`phase4-timeline.patch`): clip lanes under the transport, playhead, click or drag to seek. No editing yet.
- Checked on Linux: fmt, clippy, 127 tests. Not run: Windows build, WinUI app.
- Next: the access violation (needs the CI log), then clip selection and trims.

---

# Latest: playback waits for the proxy (28 December 2026)
- Owner's PC, RTX 3050: `effects_time` shapes now 0.6 to 0.8 ms (shape shader alone 11.6 ms). Slow shapes fixed.
- Playback of a 2160x3840, 60 fps video stuttered with the CPU at 100%. The proxy folder held only `-540.mov`
  files, so no 1080 proxy had finished. **Likely** cause: playing the original while the proxy was made; or the
  app run was an older build. Not confirmed.
- Changed (`phase4-proxy-wait.patch`): Play does nothing until proxies are ready; messages "Preparing the preview.
  You can play when it is ready." and "Preview ready." Seeking while preparing still reads the original.
- Checked on Linux (software GPU): 127 tests, clippy, fmt, release build of `mx-engine`. Not run: Windows build,
  WinUI app, the owner's PC.
- Next: owner checks quality, sound, smoothness with the 1080 proxy. If it stutters, try `PROXY_HEIGHT` 540.
  Then the timeline.

---

# Earlier: first run on the owner's PC (28 December 2026)
No code has changed since slim 27.

## Results on the owner's PC (RTX 3050)
- `effects_time`, ms a frame: video 1.6, drop shadow 2.4, mask 1.7, feathered mask 1.8; shape 0.6, box shadow 0.6,
  drop shadow 0.8, blur 0.7, oversized 0.7; shape shader alone 11.6. **Slow shapes are fixed.**
- Playback in the app: heavy stutter and lag, CPU at 100%.
- Test video: 2160x3840, 60 fps.
- `%LOCALAPPDATA%\Mooxel\proxies` holds only `-540.mov` files, no `-1080.mov`.

## Not known
- Whether the app that was run had the 1080 change (the old folder `C:\Users\hp\Mooxel\mooxel` may differ), or
  the 1080 proxy never finished (closing the app cancels it).
- Which process used the CPU. Likely, not confirmed: the 4K original being played while no proxy was ready.
- Picture quality and sound: not reported.

## Next, in order
1. Check `PROXY_HEIGHT` in the folder the owner builds from, rebuild, open the video, wait for `-1080.mov`, reopen
   and play. If it still stutters, compare with 540.
2. Get quality and sound results. Consider showing proxy progress instead of stuttering through the original.
3. Start the timeline once playback is smooth. Phase 3 is not signed off; Phase 4 is about 5% done.

---

# Latest: first run on the owner's PC (28 December 2026)
- CI built the Windows app, and the local engine build works. The window opened a portrait video and showed the
  picture. **Not yet reported:** sound, play/pause smoothness, `effects_time` output (slow shapes unconfirmed).
- Owner: picture looks low quality. Likely cause: the engine played tall videos from 540 px proxies. Changed
  `PROXY_HEIGHT` to 1080 in `mx-engine/src/worker.rs`. **Not built or tested**; check quality and smoothness.
  If still soft, check the source file's own resolution.
- Local build errors on the PC (`mx_play::load`, `Player::name`) went away after `cargo clean`: stale build output
  was the likely cause.
- `phase4-shell.patch` does not include the 1080 change; the files under `repo/` do.
- Phase 4 is about 5% done. Next: the timeline.

---

# Mooxel port: Phase 4 handoff, first session (28 December 2026)

Phase 4 has started by the owner's choice. **Phase 3 is not signed off.** Attach `Mooxel_full_slim_26.zip`. Not pushed.

## Changed (`phase4-shell.patch`)
- Shape shader: reads a storage buffer field by field (was a uniform array, a whole layer copied per pixel) and skips
  the shadow under fully covered pixels. That this is why shapes are slow on NVIDIA is **a guess, not confirmed**.
- `effects_time` drew boxes about 2.9 times the canvas width (the board is 560x315 CSS px). Sizes fixed;
  "shape, oversized" is the old "shape" case. "shape shader alone" times the shader with a readback.
- New crate `mx-engine` (cdylib): playback on its own thread; open, play, pause, seek, newest frame as BGRA.
  `load` moved from `mx-play`'s program to its library.
- New `ui/Mooxel` (WinUI 3, .NET 10, Windows App SDK 2.7.2) and `ui/EngineCheck` (the same C# calls, no window).
- CI builds the engine, runs `EngineCheck`, builds the app on Windows and uploads it.

## Checked (Linux, software GPU)
Shader: byte-identical output over 9 rect cases and all of them stacked. Oversized shape 339 to 210 ms; a shape that
fits the canvas 37 ms. 125 existing tests passed after the shader change; after adding the engine, `mx-engine` and
`mx-play` tests, clippy, fmt. `EngineCheck` passed.
**Not run: the WinUI app (never compiled), Windows, a real GPU, FXC on `rects.wgsl`, the new CI.**

## Next
1. Read Windows CI; fix what the app build reports.
2. On the PC: `cargo run --release -p mx-render --example effects_time` (whole output), then
   `cargo build --release -p mx-engine` and `dotnet run --project ui/Mooxel -p:Platform=x64`.
3. If shapes are still slow, time the GPU passes on the PC before changing more.
4. Then the timeline.

Limits of the first window: frames are read back and copied into a bitmap (not yet drawn straight to the window);
a video opened directly is read whole into memory, as in `mx-play`; 30 fps fixed.

---

# Mooxel port: handoff for the next session (28 December 2026)

**Next: Phase 4 (UI shell), by the owner's choice. Phase 3 is not signed off.** Attach `Mooxel_full_slim_25.zip`.
Latest tested commit: bef9534 on `phase3-media` (PR #4, open, not merged). Only this file changed since.

## Open from Phase 3
1. **Shapes are still 960 to 1205 ms a frame on the RTX 3050** (video 4.7 ms). Fix first: any shape will stall the UI.
   bef9534 has the cached pipeline and GPU path (`rects.rs`, `content.rs` checked on GitHub), so the tenth session's
   explanation was wrong or incomplete. Cause unknown. On the software GPU a plain shape went 334 to 169 ms.
   Not checked: time spent in the `rects.wgsl` pass itself on NVIDIA.
2. `effects_time` crashed once with STATUS_ACCESS_VIOLATION after "video, mask" in the unfiltered run. Not
   reproduced: each shape case once, video once, feathered mask 5 times. Cause unknown.
3. Feathered video mask varied from 14 to 53 ms over 5 runs.
4. Full-size playback misses the budget (37 to 40 ms) on `1227.mp4`, which is H.264 1440x2560 at 120 fps. With
   proxy: 0 dropped. Hardware decode did not help.
5. "sound device lost" appeared 5 times in one run, none in the next. Cause unknown.
6. J/L: owner heard no audio while pressing them. Reverse and fast play are silent by design; L once from pause
   should have sound. Not confirmed.
7. Not tested: an HTML-editor project (timing and looks), switching sound device.
8. Phase 2 frame comparisons against the HTML editor have never been run.

Passed: CI on Windows and Ubuntu, 125 tests, proxy playback of 8 layers (23 dropped of about 4800), sound and sync.

## Phase 4 start
- Plan: C# + WinUI 3 in `ui/`, talking to the Rust engine (see `kit/Mooxel_Native_Port_Plan.md`).
- Owner needs the "WinUI application development" workload in Visual Studio Installer (was not ticked).
- The assistant's Linux sandbox cannot build or run WinUI: check through Windows CI and the owner's PC.
- First step: a window that opens a project, shows the preview, plays and pauses. Then the timeline.

---

# Mooxel port: Phase 3 handoff, tenth session (28 December 2026)

Phase 3 is **not signed off**. Attach `Mooxel_full_slim_24.zip`. Not pushed. PR #4 has the ninth session (b9190fa).

## Owner's PC (slim 23, RTX 3050)
CI passed on Windows and Ubuntu. Proxy playback passed (8 layers, 2 to 4 dropped; 4K none). Sound in sync, J K L and
arrows work. Failed: shapes 1186 to 1680 ms a frame; Video 1 without proxy 37 to 40 ms; "sound device lost" 5 times.

## Changed (`phase3-shapes.patch`)
- The box shape pipeline was built on every call (the likely cause of the shape times). Now built once.
- A box shape with nothing for the CPU to add stays on the GPU.
- `mx-play` says what happened after reopening the sound device.

## Checked (Linux, software GPU)
`cargo test --all` (125), fmt, clippy. ms a frame: shape 334 to 169, box shadow 997 to 783, drop shadow 1055 to
809, blur 663 to 455. Not run: Windows, real GPU.

## Open
1. Re-time shapes on the owner's PC.
2. Sound device error: not reproduced, cause unknown.
3. Full-size playback: decode wait 15, upload 10, GPU 9 ms. Get Video 1's size (ffprobe). Proxies avoid it.
4. No HTML-editor project has been timed or compared. Device switching untested (one device).

---

# Mooxel port: Phase 3 handoff, ninth session (28 December 2026)

Phase 3 code is done; its exit (smooth multi-layer playback, measured fps) still needs the owner's PC.
Do not start Phase 4 until that passes. Attach `Mooxel_full_slim_23.zip`. Not pushed.

## Changed (`phase3-effects.patch`)
- CSS filters, drop shadows, masks and mattes run on the GPU for layers without layer effects.
- Mask coverage is kept between frames (last 8). Blurs with sigma over 6 px run at a reduced size.
- The CPU blur (layer effects, box shadows) uses all cores. New `mx-render` example `effects_time`.

## Checked (Linux, software GPU, one core)
`cargo test --all` (125 passed), fmt, clippy. ms a frame at 1600x900, only comparable with each other:
shape blur 4853 to 663, shape drop shadow 11075 to 1055, video drop shadow 17903 to 1370, video mask 802 to 524.
Not run: Windows, real GPU, CI, hardware decode.

## Owner test
    cargo run --release -p mx-render --example effects_time
    cargo run --release -p mx-play -- <video> <video> --proxy 540 --layers 8 --fps 60 --auto --timing
Then the same with `MOOXEL_HWACCEL=auto`; a project with shadows and masks; a 4K source; J, K, L; switching the
sound device; CI on Windows.

## Still on the CPU
Layer effects, box shadows other than the topmost plain one, and shape drawing.

---

# Mooxel port: Phase 3 handoff, eighth session (28 December 2026)

Attach `Mooxel_full_slim_21.zip`. This session's change is not pushed.

## Owner's PC (slim 19, two videos, `--proxy 540 --layers 8 --fps 60`)
Shown 4814, dropped 2, late 1, 5.2 ms a frame at 1762x991. Owner: "everything is perfect" (sync and device switching
were asked about, not reported one by one).

## Changed (`phase3-blur.patch`)
- CSS blur on a video picture or layer now runs on the GPU (it was on the CPU) unless effects, shadows or masks need
  the CPU anyway.

## Checked (Linux, software GPU)
`cargo test -p mx-render` (new test: within 2/255 of the CPU), fmt, clippy. Not timed. Not run: Windows, real GPU, CI.

## Next session: complete Phase 3 (do not start Phase 4)
1. **Shapes, layer effects, drop shadows, masks and mattes still run on the CPU.** A project using them could stutter;
   none has been timed on a real GPU. Time such a project first (`mx-play project.json --auto --timing`; ask the owner
   for one saved from the HTML editor), then move the slowest part to the GPU, with a test against the CPU result.
   - Where: `scene.rs` (effects, shadows, masks; mattes read the frame back after `place_image`), `scene/content.rs`
     (shapes, picture masks), `layer_fx.rs`, `buffer.rs`, `mask.rs`, `scene/matte.rs`.
   - `Gpu::drop_shadow` takes whole-pixel offsets; the CPU path does not.
2. **Hardware decode** (`MOOXEL_HWACCEL=auto`) is wired in but never measured. Compare `--timing` with and without it,
   also without `--proxy`. Decode wait was 0.5 ms with proxies, so little gain is expected there.

## Still to check on the owner's PC
CI and a run of the GPU blur on Windows; sound following a device switch; J, K, L; a 4K source with proxies.
The Phase 2 frame comparisons were never run.

## Start
Apply the zip's `repo/` as `COPILOT_PROMPT.md` says. Sandbox set-up is under "Set up" further down; also install
`rust-1.91-clippy rustfmt-1.91`.

---

# Mooxel port: Phase 3 handoff, seventh session (28 December 2026)

Phase 3 is **not finished**; do not start Phase 4. Attach `Mooxel_full_slim_19.zip`. This session's change is not pushed.

## Owner's PC (slim 18 build)
`GPU: NVIDIA GeForce RTX 3050 6GB Laptop GPU (Vulkan)`, shown 2129, dropped 156, late 2, 9.8 ms a frame at 1600x900
(decode wait 0.7, upload 3.7, other CPU 3.4, GPU 1.5, show 0.4). No sound was heard.

## Changed (`phase3-sound.patch`)
- Videos given to `mx-play` were always silent: the project it builds had no timeline rows (`state.c`), and the mix
  skips a clip without one. It now has them.
- Each video given is heard (before, only the first layer was unmuted). A file without a sound track is named.

## Checked (Linux, Rust 1.91)
New test in `mx-play` (failed with a silent mix before the change), `cargo test -p mx-play`, fmt, clippy on `mx-play`.
Not run: Windows, a real sound device, GitHub CI.

## Left in Phase 3
1. On the PC: confirm sound and sync, and switch the output device while playing.
2. Frame time is inside 33 ms. Find why 156 frames were still dropped.
3. Items 3 and 4 of the sixth session.

---

# Mooxel port: Phase 3 handoff, sixth session (28 December 2026)

Phase 3 is **not finished**; do not start Phase 4. Attach `Mooxel_full_slim_18.zip`. Nothing from the fifth or sixth
session is pushed (`phase3-media` was at d535c2f, PR #4).

## Changed (`phase3-finish.patch`, on top of slim 17)
- Proxies are kept between runs (`MOOXEL_CACHE`, else `%LOCALAPPDATA%\Mooxel\proxies`; 4 GB, least recently used go
  first) and can be made in the background (`Media::with_background_proxies`). They are copies of the user's video
  left on disk. `--auto` still makes them before playing.
- `Media::set_live` (on in `mx-play`): a layer that has shown a picture is not waited for beyond a few milliseconds.
  Late frames are counted. A layer's first picture is still waited for.
- The player is reopened when the default sound device changes or one appears (checked once a second, by name). A lost
  device no longer leaves playback paused after reopening.
- `mx-play` takes several videos, and `--timing`.
- Picture sliders and plain colour filters run on the GPU unless a blur, layer effect or mask needs the CPU. The
  gradient background is worked out once and copied.

## Checked (Linux, Rust 1.91.1, software GPU)
- `cargo test --all`: 122 passed. fmt, clippy.
- Clippy for `x86_64-pc-windows-gnu` on `mx-play`, `mx-output`, `mx-media` (compiles `device.rs`; method as below).
- Old against new renderer, 138 frames: 126 identical, the rest at most 2/255.
- `mx-play` under Xvfb with two videos, `--proxy`, `--layers 8`, `--timing`.
- No `.wgsl` file changed. Not run: Windows, a real GPU or sound device (so device switching is untried), GitHub CI.

## Left in Phase 3
1. On the PC: `mx-play a.mp4 b.mp4 --proxy 540 --layers 8 --auto --timing`. Read the GPU line and the times. Confirm
   sound and sync, and switch the output device while playing. Compare with `MOOXEL_HWACCEL=auto`.
2. If a frame still takes over 33 ms: reuse textures and submit once a frame, guided by `--timing`. (On a software
   GPU "other CPU" also holds shader work, so those figures say nothing about the PC.)
3. Still on the CPU: shapes, layer effects, blur filters, masks, mattes.
4. Exit: smooth multi-layer playback, fps against the budgets.

---

# Mooxel port: Phase 3 handoff, fifth session (27 December 2026)

Phase 3 is **not finished**; do not start Phase 4. Attach `Mooxel_full_slim_17.zip`. Its changes are not pushed
(`phase3-media` was at d535c2f, PR #4).

## Owner's PC (build of d535c2f, proxy made)
`GPU: Intel RaptorLake-S Mobile Graphics (Vulkan)`, shown 1229, dropped 1035, 59.0 ms a frame. The screenshot shows
eight layers. Whether sound was heard and stayed in sync was not reported.

## Changed (`phase3-compose.patch`)
- A normal layer without a matte, on an opaque canvas, is drawn straight onto it, scissored to where it can reach
  (`Gpu::place_over`). Before: three whole-canvas passes a layer.
- `fit.wgsl` sample count follows the stored (proxy) size, not the original's.
- The `clip.wgsl` pass is skipped when it cannot cut anything.
- The high-performance GPU is asked for; `WGPU_POWER_PREF=low` for the other.
- `mx-play` prints the picture size with the frame time.

## Checked (Linux, Rust 1.100.1, software GPU, 2 cores)
`cargo test --all`, fmt, clippy. Old against new over 116 frames (sample projects and two video stacks): at most
2/255 apart. `mx-play --proxy 540 --auto`, 1280x720, same clip:

| layers | before | after |
|---|---|---|
| 1 | 110 ms | 52 ms |
| 8 | 531 ms | 190 ms |

Not run: Windows, a real GPU, GitHub CI.

## Left in Phase 3
1. Run the new build on the PC and read the GPU line and frame time. If still over 33 ms: time decode, upload and
   GPU work separately, then reuse textures and submit once a frame.
2. The eight test layers are one file, decoded once. Measure with different files.
3. Items 1 to 4 of the fourth session below.

---

# Mooxel port: Phase 3 handoff, fourth session (27 December 2026)

PR #4 (`phase3-media`) is pushed with CI green on Windows and Ubuntu at d535c2f. Phase 3 is still open: run `mx-play --proxy 540 --layers 8 --auto` on the owner's PC.

Phase 3 is **not finished**; do not start Phase 4. `main` was still at `1f2de7f`, nothing of Phase 3 is pushed.
Attach `Mooxel_full_slim_16.zip`.

## Proxies
`Media::with_proxies(tools, project, height)`, `mx-play --proxy 540`. Motion JPEG temp files, frames matched by number;
layout keeps the original size (`MediaSource::natural_size`). 4 s 4K H.264 on 1 core: in order 118 to 7 ms a frame,
seek 3.5 s to 0.18 s, proxy made in about 5 s. Made again on every run, while the program waits; alpha video is
not proxied.

## Since `mx-play`
- Each `ffmpeg` process now decodes ahead on its own thread (64 MB of frames, about eight at 1080p). In
  `--example wait` (1080p H.264, 30 ms of other work between frames, 1 core) waiting fell from about 6.5 ms to
  about 1 ms a frame. A seek still blocks until its first frame.
- `MOOXEL_HWACCEL` passes `-hwaccel` to FFmpeg. Off by default; not tried on a GPU.

## Added
- `Gpu::draw` (a frame that stays on the GPU), `Gpu::read`, `Gpu::with_window`, `Gpu::resize`, `Gpu::show`.
  `Gpu::render` is now `draw` + `read`.
- `mx-play`: playback loop and test window. Picture follows the sound device's clock; without one (Linux) the
  computer's clock. Play/pause, J/K/L, frame step, dropped-frame count. Reopens the sound device if it is lost.

## Checked (Linux, Rust 1.91.1)
`cargo test --all` 119 passed, fmt, clippy. Under Xvfb with a software GPU (1 core): 3 s 360p clip at 1280x720,
one layer: 88 ms to draw a frame, 34 shown, 54 dropped. Frame 30 on screen matches FFmpeg's (mean error 0.8%).
Not run: Windows, D3D12 (`screen.wgsl` not compiled with FXC), a real GPU or sound device, GitHub CI.

## Left in Phase 3
1. Measure `MOOXEL_HWACCEL` on a real GPU. Keep proxies between runs and make them in the background.
2. CPU-side shapes, layer effects, CSS filters, picture sliders, masks, mattes, gradients; reuse textures.
3. Without proxies, a slow seek still freezes the window until its first frame arrives.
4. `Player` still does not follow a change of default device (it reopens only after an error).
5. Exit: smooth multi-layer playback, fps measured on the owner's PC.

---

# Mooxel port: Phase 3 handoff, third session (27 December 2026)

Phase 3 is **not finished**. The Phase 2 exit test (frame comparisons) is also still not met.
Attach `Mooxel_full_slim_12.zip`. `repo/` holds all three Phase 3 sessions. GitHub `main` was still at `1f2de7f` and
had no `phase3-media` branch, so none of Phase 3 is pushed yet.

## Added in this session
- New crate `mx-output`: `Feed` (device rate and channels, and the time being heard, which the picture should follow)
  and `Player` (default device, WASAPI through `cpal`). Outside Windows `Player::open` fails, so Ubuntu CI needs no
  sound packages.
- The renderer keeps pictures on the GPU between passes and from layer to layer, with one readback a frame.
  Media fitting moved from the CPU to `fit.wgsl` and `clip.wgsl`. The `blend` pipeline is built once (it was rebuilt,
  shader and all, on every call). A still larger than the GPU's texture limit is halved until it fits.
- `cargo run --release -p mx-media --example fps -- video.mp4 [layers]` measures a machine.

## Measured (this sandbox: 2 cores, software GPU, 1080p H.264, video layers in 560x315 CSS px boxes)
| | before | after |
|---|---|---|
| 1 layer | 237 ms | 227 ms |
| 8 layers | 1693 ms | 733 ms |
| renderer's own CPU code, 1 layer (perf) | about 150 ms | about 4 ms |

What is left here is the software GPU running shaders. **No real GPU has been measured: run `fps` on the PC.**

## Checked
Linux, Rust 1.91.1: `cargo test --all` (115 passed), fmt, clippy, the C smoke test.
- Old against new renderer over 39 scenes: within 2/255, except blend modes that magnify a one-level input change
  (hue: up to 34 where the source is nearly grey; silhouette alpha: 5; dissolve: 2 pixels flip).
- `fit.wgsl` and `clip.wgsl` compile under Microsoft's `d3dcompiler_47.dll`.
- Windows target (`x86_64-pc-windows-gnu`, not CI's MSVC): clippy `-D warnings` on everything passes. `tone` under
  Wine with a virtual PulseAudio speaker: 2.000 s of 440 Hz recorded, no dropouts.
- Audio started as soon as the device opened lost its first 0.4 s there. Open the `Player` at app start-up.

Not checked: real Windows, a real sound device (also unplugging it or changing the default), GitHub CI.

## Left in Phase 3
1. Measure `MOOXEL_HWACCEL` on a real GPU. Keep proxies between runs and make them in the background. Decoding still goes through `ffmpeg` pipes into CPU memory.
2. A playback loop: `Player::time` choosing the frame to render, shown without reading it back. This needs a window
   surface, which comes with the Phase 4 shell, or a small test window before then.
3. Still on the CPU, so slow: shapes, layer effects, CSS filters, picture sliders, masks, mattes, gradient
   backgrounds. Textures and pipelines' inputs are allocated anew each frame.
4. Exit: smooth multi-layer playback, fps measured against the budgets.

`Player` does not yet follow a changed default device: `Player::error` reports a lost one, and the app opens another.

## Cross-checking Windows code here (Ubuntu's Rust has no Windows `std`)
Install `rust-1.91-src gcc-mingw-w64-x86-64`. Copy `rustlib/src/rust/library` elsewhere, add
`[target."cfg(windows)".dependencies.windows_targets] path = "../windows_targets", package = "windows-targets"`
to `std/Cargo.toml`, and set `__CARGO_TESTS_ONLY_SRC_ROOT` to the copy with `RUSTC_BOOTSTRAP=1` and `-Zbuild-std`.
To link, compile `rtstartup/rsbegin.rs` and `rsend.rs` with `--emit=obj` into
`<sysroot>/lib/rustlib/x86_64-pc-windows-gnu/lib/`.

---

# Earlier: Phase 3, second session (27 December 2026)

Phase 3 is **not finished**. The Phase 2 exit test (frame comparisons) is also still not met.
Attach `Mooxel_full_slim_11.zip`. `repo/` holds both Phase 3 sessions.

## Added in this session
- New crate `mx-audio`:
  - `dsp`: the editor's clip chain (de-hum, denoise, gate, EQ, compressor, limiter) and noise profile learning.
  - `loudness`: BS.1770 measurement, true peak, master limiter, ducking curve.
  - `mix`: offline mixdown from project data: clip times, speed with and without pitch kept, reverse, ramps, fades,
    volume and pan lines, track mute/solo/fader/pan, ducking, master, normalise.
  - `clock`: playback time counted in samples played; J/K/L shuttle. `waveform`: clip peaks.
- `mx_media::Media` is an `AudioSource`.
- Fixed: `decode_audio` lowered mono files by 3 dB. The editor does not.
- `mx_render::scene` now exports `clips`, `source_time` and `Clip`.

## Checked (Linux, Rust 1.91.1, FFmpeg present)
`cargo test --all` (107 passed), fmt and clippy. Not run on Windows or GitHub CI.
- `audio.json`: all cases, samples within 2e-6, loudness within 1e-4. `biquad.json`: within 1e-12.
- `mix.json` (`tools/mix_fixture.js`, the editor's own functions): retiming, gain, pan lines, ducking curve.
- Not compared with the editor: plain playback resampling and looping (Web Audio does it there), a whole-project mix,
  waveform peaks, shuttle. These have behaviour tests only (waveform and shuttle read from the editor's code).

## Left in Phase 3
1. **Audio device output (WASAPI).** A device callback should call `clock::Transport::fill`. Nothing is audible yet.
2. Keep decoded frames and passes on the GPU. Real-time playback depends on this.
3. Hardware decode and proxies.
4. Exit: smooth multi-layer playback, fps measured against the budgets.

Limits: the mix is prepared whole before playback (about 23 MB a minute, two hours at most), so a changed setting
needs a new mix; files with more than two channels are downmixed by FFmpeg, which may differ from the browser.

---

# Mooxel port: Phase 3 handoff (27 December 2026)

PR #3 is merged (all CI jobs passed at `348082c`). Phase 3 (media, playback, audio) has started on `phase3-media`.
**The Phase 2 exit test is still not met:** nothing has been compared with editor frames.

The app is for the owner and one friend only and will not be public. (The GitHub repository is public.)

## Done in this session (`crates/mx-media`)
- Probe, exact frame decoding (variable frame rate, rotation, pixel shape, VP8/VP9 alpha), audio decoding to 48 kHz
  stereo, a 512 MB frame cache, and `Media`, a `MediaSource` for embedded video. It supplies `duration`.
- Deviation from the plan: it runs the `ffmpeg` and `ffprobe` programs instead of linking the FFmpeg library.
- Tested on Linux with FFmpeg 6.1.1. **Not run on Windows or GitHub CI.** The media tests skip without FFmpeg unless
  `MOOXEL_REQUIRE_FFMPEG` is set; CI needs the `ci.yml` change from this package.
- Timing on one core with a software GPU, 1080p: decode about 61 fps; a one-layer render about 394 ms a frame.

## Not done, in suggested order
1. Keep decoded frames and passes on the GPU: every pass still reads back through the CPU, and media fitting is on
   the CPU. Real-time playback depends on this.
2. Audio mixer (clip times, fades, volume and pan lines, speed), then device output and the playback clock.
3. Hardware decode, proxies, J/K/L, waveforms, the audio DSP chain (`kit/tests/golden/fixtures/audio.json`).

Known limits: playing backwards starts a new process for nearly every uncached frame; a stalled `ffmpeg` is not
timed out; HDR is not handled; the colour matrix for untagged video is assumed (BT.709 from 720 lines up).

---

# Earlier: Phase 2 handoff

Phase 2 (renderer and colour). The code review is finished. **The exit test is not met:** nothing has been compared
with editor frames, and the owner has said not to capture them. Next session: ask the owner whether to allow frame
capture or to start Phase 3 with the exit test still open.
Repository: https://github.com/CarrotDev-glitch/mooxel (public: cloning works without a login, pushing does not).

## Start of the next session
Attach `Mooxel_full_slim_9.zip`.

GitHub `phase2-shapes` (PR #3) was still at `ccca5a6` on 27 December. `repo/` is that commit plus everything under
"Added after the Windows fix" and "Review finished". `phase2-next.patch` (zip root) holds the same changes. Tests,
clippy and fmt pass on Linux (Rust 1.91.1). They have not run on GitHub CI.

Owner actions pending:
1. Apply `phase2-next.patch` (or copy `repo/` over the checkout), push, read both CI jobs, then merge PR #3.
2. Decide on frame capture (see above).

## Review finished (27 December, against `app-original.html`, by reading, no frames)
| Found | Now |
|---|---|
| `transform-origin` (the editor's anchor point tool) was ignored, so such layers were misplaced | read, `%`, `px` and keywords |
| `inset(... round n%)` used circular corners | elliptical, as CSS |
| A matte source outside its clip gave an empty matte; the editor still draws it | drawn; `display: none` or hidden in the layer panel stays empty |
| A project input space also changed still images; the editor grades video only | video only |
| A project with no colour data used display grading; the editor opens it with its defaults | defaults |

Each has a test. `layer.wgsl` changed and has not been compiled with FXC: read the Windows job.
A matte video source outside its clip holds the frame of the nearer end; the editor shows whichever frame it last
decoded, so this cannot be matched exactly.
Filter matrices, filter order, `object-fit`, `object-position` and the 3D matrix order were read and left as they were.

Seen, not changed:
- `matrix()` in a layer's `transform` is not parsed (it is reported in `skipped`).
- **Possible fault in `editor-save-fix/save.js`:** reopening restores `imgProps` / `vidProps` as data but never applies
  them to the picture element, so fit, flip and the sliders may vanish in the editor. Read from the code, not run.
  Do not capture frames from a reopened project until this is checked.

Left in Phase 2: frame comparisons (exit test).
Then Phase 3 (media, playback, audio): see `kit/Mooxel_Native_Port_Plan.md`.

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

## Added after the Windows fix (27 December, on top of `ccca5a6`)
- `hsl()`/`hsla()`, `to <corner>` gradients and `red 10% 20%` stops are supported. Box gradients paint up to eight
  stops (was three). A stop position that is not a percentage or 0 is now reported instead of being spread evenly.
- `tests/scene.rs` shares one `Gpu`: it crashed once with SIGSEGV on the Linux `pull_request` job while the `push` job
  of the same code passed. The cause is a guess (many devices at once on Mesa) and was not reproduced.
- Windows CI passed at `ccca5a6`. `--no-fail-fast` is not in `ci.yml` there: the push login lacks `workflow` scope.
- `rects.wgsl` compiles under FXC. No editor frames were compared.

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
- **Exit (not met):** still frames, transitions included, match the HTML editor within tolerance, with CI passing
  (Windows passed at `ccca5a6`).

### Not drawn
Listed in `Rendered::skipped`: text, buttons and icons (Phase 6); 3D (Phase 9); video pictures until a `MediaSource`
supplies them (Phase 3); stabiliser; layer warp, puppet, mesh warp, liquify (Phase 8); groups, compositions, effect
layers, multicam; gradient stops after the eighth.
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

