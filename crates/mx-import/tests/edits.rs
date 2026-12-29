use mx_import::{export, import};
use mx_model::{Command, Edit, Format, Geometry, Project, Session, Store, Trim};
use serde_json::{json, Value};
use std::path::PathBuf;

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn all() -> Vec<Project> {
    std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data"))
        .unwrap()
        .map(|e| import(&std::fs::read_to_string(e.unwrap().path()).unwrap()).unwrap())
        .collect()
}

fn open(name: &str) -> Session {
    Session::new(import(&read(name)).unwrap())
}

fn doc(s: &Session) -> Value {
    export(s.project()).unwrap()["doc"].clone()
}

#[test]
fn every_layer_of_every_sample_reads_as_typed_data() {
    let mut counts = [0; 6];
    for p in all() {
        for id in p.ids() {
            let found = [
                p.geometry(&id).unwrap().is_some(),
                !p.style(&id).unwrap().is_empty(),
                !p.effects(&id).unwrap().is_empty(),
                !p.masks(&id).unwrap().is_empty(),
                p.three_d(&id).unwrap().is_some(),
                p.media(&id).unwrap().is_some(),
            ];
            counts.iter_mut().zip(found).for_each(|(c, f)| *c += usize::from(f));
        }
        p.assets().unwrap();
    }
    assert!(counts.iter().all(|&c| c > 0), "{counts:?}");
}

/// Writing back what was read must leave every typed value as it was.
#[test]
fn rewriting_typed_values_changes_nothing_typed() {
    for p in all() {
        for id in p.ids() {
            let mut s = Session::new(p.clone());
            let read = |p: &Project| {
                (
                    p.geometry(&id).unwrap(),
                    p.style(&id).unwrap(),
                    p.effects(&id).unwrap(),
                    p.masks(&id).unwrap(),
                    p.three_d(&id).unwrap(),
                )
            };
            let before = read(&p);
            if let Some(to) = before.0.clone() {
                s.execute(Command::Edit(Edit::Geometry { id: id.clone(), to })).unwrap();
            }
            let effects = before.2.clone();
            s.execute(Command::Edit(Edit::Effects { id: id.clone(), effects })).unwrap();
            let masks = before.3.clone();
            s.execute(Command::Edit(Edit::Masks { id: id.clone(), masks })).unwrap();
            if let Some(to) = before.4.clone() {
                s.execute(Command::Edit(Edit::ThreeD { id: id.clone(), to })).unwrap();
            }
            assert_eq!(read(s.project()), before);
        }
    }
}

#[test]
fn removing_effects_and_masks_clears_every_copy() {
    let mut s = open("fx_mask.mooxel.json");
    let start = export(s.project()).unwrap();
    let id = s.project().layers[0].id.clone();
    assert_eq!(s.project().effects(&id).unwrap().len(), 1);
    s.execute(Command::Edit(Edit::Effects {
        id: id.clone(),
        effects: vec![],
    }))
    .unwrap();
    s.execute(Command::Edit(Edit::Masks {
        id: id.clone(),
        masks: vec![],
    }))
    .unwrap();
    let d = doc(&s);
    let i = &id.0;
    for gone in [
        format!("/state/x/{i}"),
        format!("/state/x/mm:{i}"),
        format!("/state/g/{i}/d/mfMasks"),
        format!("/p1/puppet/stacks/{i}"),
        "/layers/0/data/mfx".into(),
        "/layers/0/data/mfMasks".into(),
    ] {
        assert_eq!(d.pointer(&gone), None, "{gone}");
    }
    let css = d["layers"][0]["css"].as_str().unwrap();
    assert!(!css.contains("blur(") && !css.contains("mask-image"), "{css}");
    assert!(css.contains("width: 80px") && css.contains("border-top-left-radius"), "{css}");
    assert_eq!(d.pointer(&format!("/state/g/{i}")), None);
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(export(s.project()).unwrap(), start);
}

#[test]
fn editing_a_layer_with_painted_output_folds_the_generic_copy_into_it() {
    let mut s = open("fx_mask.mooxel.json");
    let start = export(s.project()).unwrap();
    let id = s.project().layers[0].id.clone();
    let style = |property: &str| {
        Command::Edit(Edit::Style {
            id: id.clone(),
            property: property.into(),
            value: Some("90px".into()),
        })
    };
    assert!(s.execute(style("filter")).is_err());
    assert_eq!(export(s.project()).unwrap(), start);
    let before = s.project().style(&id).unwrap();
    s.execute(style("width")).unwrap();
    let after = s.project().style(&id).unwrap();
    assert_eq!(after["width"], "90px");
    assert_eq!(after["background-color"], before["background-color"]);
    assert_eq!(doc(&s).pointer(&format!("/state/g/{}", id.0)), None);
    s.undo().unwrap();
    assert_eq!(export(s.project()).unwrap(), start);
}

#[test]
fn style_and_position_reach_the_copies_the_editor_reads() {
    let mut s = open("text_keys.mooxel.json");
    let id = s.project().layers[0].id.clone();
    for (property, value) in [("color", "rgb(1, 2, 3)"), ("left", "7px")] {
        s.execute(Command::Edit(Edit::Style {
            id: id.clone(),
            property: property.into(),
            value: Some(value.into()),
        }))
        .unwrap();
    }
    s.execute(Command::Edit(Edit::Text {
        id: id.clone(),
        text: "a<b".into(),
    }))
    .unwrap();
    let d = doc(&s);
    let i = &id.0;
    let g = d["state"]["g"][i]["c"].as_str().unwrap();
    assert!(g.contains("color: rgb(1, 2, 3);"));
    assert!(!g.split("; ").any(|d| d.starts_with("left:")));
    assert_eq!(d["state"]["b"][i]["left"], "7px");
    assert_eq!(d["state"]["g"][i]["h"], "a&lt;b");
    assert_eq!(d["layers"][0]["html"], "a&lt;b");
    assert_eq!(s.project().style(&id).unwrap()["color"], "rgb(1, 2, 3)");
    match s.project().geometry(&id).unwrap().unwrap() {
        Geometry::Css { left, .. } => assert_eq!(left, "7px"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn media_settings_reach_the_video_state() {
    let mut s = open("video.mooxel.json");
    let id = s.project().layers[0].id.clone();
    let set = |key: &str, value: &str| {
        Command::Edit(Edit::MediaData {
            id: id.clone(),
            key: key.into(),
            value: Some(value.into()),
        })
    };
    s.execute(set("vMuted", "1")).unwrap();
    assert!(s.execute(set("vIn", "1")).is_err());
    assert!(s.execute(set("vGrade", "not json")).is_err());
    let d = doc(&s);
    assert_eq!(d["layers"][0]["media"]["data"]["vMuted"], "1");
    assert_eq!(d["state"]["v"]["d"][&id.0]["m"]["vMuted"], "1");
}

#[test]
fn added_layers_are_entered_in_the_editor_state() {
    let mut s = open("fx_mask.mooxel.json");
    let mut layer = s.project().layers[0].clone();
    layer.id.0 = "el-new-9".into();
    s.execute(Command::AddLayer {
        parent: None,
        index: 0,
        layer: Box::new(layer),
    })
    .unwrap();
    let d = doc(&s);
    assert!(d["state"]["v"]["ids"].as_array().unwrap().contains(&json!("el-new-9")));
    assert!(d["state"]["x"]["el-new-9"].is_string());
    assert!(d["state"]["x"]["mm:el-new-9"].is_string());
}

#[test]
fn unsafe_or_out_of_step_writes_are_refused() {
    let mut s = open("text_keys.mooxel.json");
    let before = s.project().clone();
    let id = before.layers[0].id.clone();
    for value in ["red; left: 0", "url(http://x)", "\"", ""] {
        let c = Command::Edit(Edit::Style {
            id: id.clone(),
            property: "color".into(),
            value: Some(value.into()),
        });
        assert!(s.execute(c).is_err(), "{value}");
    }
    for c in [
        Command::SetPath {
            path: vec!["doc".into()],
            value: None,
        },
        Command::Batch(vec![Command::SetField {
            id,
            field: "css".into(),
            value: None,
        }]),
    ] {
        assert!(s.execute(c).is_err());
    }
    assert_eq!(s.project(), &before);
    assert_eq!(before.format, Format::Project);
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mx-store-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn duration(n: u64) -> Command {
    Command::SetDuration { seconds: Some(n.into()) }
}

#[test]
fn saved_projects_reload_with_their_history() {
    let dir = folder("reload");
    let mut s = open("video.mooxel.json");
    let mut store = Store::create(&dir, &mut s).unwrap();
    assert!(Store::create(&dir, &mut s).is_err());
    s.execute(duration(8)).unwrap();
    store.sync(&mut s).unwrap();
    s.execute(duration(9)).unwrap();
    store.sync(&mut s).unwrap();
    drop(store);
    let (mut store, mut back) = Store::open(&dir).unwrap();
    assert_eq!(back.project(), s.project());
    store.checkpoint(&mut back).unwrap();
    back.undo().unwrap();
    store.sync(&mut back).unwrap();
    drop(store);
    let (_, last) = Store::open(&dir).unwrap();
    assert_eq!(last.project(), back.project());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_crash_while_writing_does_not_damage_the_project() {
    use std::io::Write;
    let dir = folder("crash");
    let mut s = open("text_keys.mooxel.json");
    let mut store = Store::create(&dir, &mut s).unwrap();
    s.execute(duration(8)).unwrap();
    store.sync(&mut s).unwrap();
    drop(store);
    // half a journal line (cut inside a character), and half a checkpoint
    let mut journal = std::fs::OpenOptions::new().append(true).open(dir.join("journal-1.log")).unwrap();
    journal.write_all(b"{\"Do\":\"\xe2").unwrap();
    std::fs::write(dir.join("snapshot-2.tmp"), "{").unwrap();
    std::fs::write(dir.join("journal-2.log"), "junk\n").unwrap();
    let (mut store, mut back) = Store::open(&dir).unwrap();
    assert_eq!(back.project(), s.project());
    // new entries must not be glued onto the torn line
    back.execute(duration(10)).unwrap();
    store.sync(&mut back).unwrap();
    store.checkpoint(&mut back).unwrap();
    drop(store);
    assert_eq!(Store::open(&dir).unwrap().1.project(), back.project());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The Phase 1 exit condition, for every sample.
#[test]
fn every_sample_saves_and_reloads_losslessly() {
    let dir = folder("all");
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data")).unwrap() {
        let path = entry.unwrap().path();
        let source: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut s = Session::new(import(&source.to_string()).unwrap());
        drop(Store::create(&dir, &mut s).unwrap());
        let back = Store::open(&dir).unwrap().1;
        assert_eq!(export(back.project()).unwrap(), source, "{}", path.display());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn a_trimmed_clip_is_the_same_after_saving_and_opening() {
    let mut s = open("video.mooxel.json");
    let id = s
        .project()
        .rows()
        .into_keys()
        .find(|id| s.project().layer(id).is_some_and(|l| l.extra.contains_key("media")))
        .expect("a video clip on the timeline");
    let row = s.project().rows()[&id];
    let middle = (row.start + row.end) / 2.0;
    for trim in [Trim::End(row.end - 0.25), Trim::RippleStart(middle)] {
        let command = s.project().trim(&id, trim, &|_| Some(30.0)).unwrap().expect("a change");
        s.execute(command).unwrap();
    }
    let saved = export(s.project()).unwrap().to_string();
    let reopened = import(&saved).unwrap();
    assert_eq!(reopened.rows(), s.project().rows());
    let data = |p: &Project| p.layer(&id).unwrap().extra["media"]["data"].clone();
    assert_eq!(data(&reopened), data(s.project()));
    assert_eq!(reopened.layer(&id).unwrap().keys, s.project().layer(&id).unwrap().keys);
}
