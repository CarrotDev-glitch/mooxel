# Mooxel engine

    cargo test --all

| Crate | Contents |
|---|---|
| `mx-model` | project model, typed reads and edits, undo/redo, journal, storage on disk |
| `mx-import` | lossless read and write of `motionforge.template` and `mooxel.project` v1 |
| `mx-ffi` | C interface (`include/mx.h`) |
| `mx-media` | video and audio decoding through the `ffmpeg` and `ffprobe` programs (on `PATH`, or `MOOXEL_FFMPEG` / `MOOXEL_FFPROBE`) |
| `mx-render` | the renderer: a project and a time give a frame (wgpu) |
| `mx-color` | colour spaces, curves, LUTs, grading |
| `mx-audio` | clip effects, loudness, mixdown, playback clock, waveforms |
| `mx-output` | sound output (Windows) |
| `mx-play` | a test window that plays a project or video, picture following sound |

Measure speed on your machine, and check the sound:

    cargo run --release -p mx-media --example fps -- video.mp4 8
    cargo run --release -p mx-output --example tone

`--proxy 540` first makes small preview copies of video taller than 540 pixels.

The high-performance GPU is used; `WGPU_POWER_PREF=low` picks the other.

Set `MOOXEL_HWACCEL=auto` (or `d3d11va`) to have FFmpeg try hardware decoding.

Play something (Space, J K L, arrows, Home; `--auto` plays once, then prints frames shown and dropped):

    cargo run --release -p mx-play -- video.mp4 --layers 8 --auto

## Data model
The source JSON is stored as it is. `Project::geometry`, `style`, `effects`, `masks`, `blend`, `three_d`, `media` and `assets`
read typed values from it, and `Command::Edit` writes them back. Unedited data is never rewritten.

`mooxel.project` holds many values more than once (`state.g`, `state.b`, `state.x`, `state.v`, `p1`), and the HTML editor
applies those copies over the layer. Typed edits write all of them, so use them: `SetField` refuses `css`, `data`, `html`
and `media` in that format. When a layer with effects or masks is edited, its `state.g` entry is merged into the layer and
removed, because the editor would otherwise apply old painted CSS over the new result.

## Saving
`Store` keeps `snapshot-N.json` and `journal-N.log` in a folder. `sync` appends new edits; `checkpoint` starts a new pair.
C: `mx_save_as`, `mx_save` after each edit, `mx_load`.

## Not done yet
- Clip timing (`vIn`, `vOut`, `vAnchor`), background, canvas, captions, mixer, markers, cut-out, roto, puppet and
  tracking data have no typed edit.
- Layer references inside JSON stored as strings are not pruned when a layer is deleted.
- Nothing stops two processes using one project folder.
- A `Store` snapshot contains the embedded media and the whole undo history, so it grows with both.
- `live`, `shp`, `sp` are preserved, although the HTML editor's template loader drops them.
