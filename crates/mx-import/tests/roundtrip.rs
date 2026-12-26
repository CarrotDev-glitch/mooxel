use mx_import::{export, import};
use mx_model::{Asset, Command, Edit, Effect, Format, Geometry, Key, LayerId, Project, Session};
use proptest::prelude::*;
use serde_json::{json, Value};

fn files() -> Vec<(String, String)> {
    let mut v: Vec<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.display().to_string(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn every_sample_round_trips_losslessly() {
    let all = files();
    assert!(all.len() >= 50, "found {}", all.len());
    for (name, text) in all {
        let before: Value = serde_json::from_str(&text).unwrap();
        let after = export(&import(&text).unwrap_or_else(|e| panic!("{name}: {e}"))).unwrap();
        assert_eq!(before, after, "{name}");
    }
}

#[test]
fn deleting_a_layer_leaves_no_reference() {
    let (_, text) = files().into_iter().find(|f| f.0.ends_with("fx_mask.mooxel.json")).unwrap();
    let mut s = Session::new(import(&text).unwrap());
    let id = s.project().layers[0].id.clone();
    s.execute(Command::RemoveLayer { id: id.clone() }).unwrap();
    assert!(!export(s.project()).unwrap().to_string().contains(&format!("{}\"", id.0)));
    s.undo().unwrap();
    assert_eq!(export(s.project()).unwrap(), serde_json::from_str::<Value>(&text).unwrap());
}

#[test]
fn bad_input_is_refused() {
    for t in [
        "",
        "[]",
        "{}",
        r#"{"schema":"motionforge.template","version":3,"layers":[]}"#,
        r#"{"schema":"mooxel.project","version":1}"#,
    ] {
        assert!(import(t).is_err(), "{t}");
    }
}

#[test]
fn failed_commands_change_nothing() {
    let mut s = Session::new(import(&files()[0].1).unwrap());
    let before = s.project().clone();
    let bad = Command::Batch(vec![
        Command::SetDuration { seconds: Some(9.into()) },
        Command::RemoveLayer {
            id: LayerId("nope".into()),
        },
    ]);
    assert!(s.execute(bad).is_err());
    assert_eq!(&before, s.project());
}

/// Turn random numbers into an edit that refers to real layers.
fn edit(p: &Project, (kind, a, b): (u8, usize, usize)) -> Command {
    let ids = p.ids();
    if ids.is_empty() {
        return Command::SetDuration {
            seconds: Some((1 + b % 600).into()),
        };
    }
    let id = ids[a % ids.len()].clone();
    match kind % 12 {
        7 => Command::Edit(Edit::Style {
            id,
            property: if b % 2 == 0 { "color".into() } else { "opacity".into() },
            value: (b % 3 != 0).then(|| "0.5".into()),
        }),
        8 => Command::Edit(Edit::Effects {
            id,
            effects: (0..b % 3)
                .map(|i| Effect {
                    u: Some(format!("u{i}")),
                    id: "gblur".into(),
                    on: Some(true),
                    p: Default::default(),
                    extra: Default::default(),
                })
                .collect(),
        }),
        9 => Command::Edit(Edit::Blend {
            id,
            mode: (b % 2 == 0).then(|| "multiply".into()),
        }),
        10 => Command::Edit(Edit::Geometry {
            id,
            to: if p.format == Format::Template {
                Geometry::Relative {
                    x: 0.into(),
                    y: 1.into(),
                    w: 1.into(),
                    h: None,
                }
            } else {
                Geometry::Css {
                    left: format!("{b}px"),
                    top: "2px".into(),
                    width: "3px".into(),
                    height: String::new(),
                    transform: String::new(),
                    opacity: "1".into(),
                    translate: String::new(),
                }
            },
        }),
        11 => Command::Batch(vec![
            Command::AddAsset {
                index: 0,
                asset: Box::new(asset(b)),
            },
            Command::RemoveAsset {
                id: format!("as_{}", b.wrapping_add(a % 2)),
            },
        ]),
        0 => Command::RemoveLayer { id },
        1 => Command::MoveLayer {
            id,
            parent: None,
            index: b % (p.layers.len() + 1),
        },
        2 => Command::SetName {
            id,
            name: Some(format!("n{b}")),
        },
        3 => Command::SetField {
            id,
            field: "note".into(),
            value: Some(json!(b)),
        },
        4 => Command::SetKeys {
            id,
            prop: "opacity".into(),
            keys: Some(vec![Key {
                time: (b % 10).into(),
                value: 1.into(),
                ease: Some("ease".into()),
                extra: Default::default(),
            }]),
        },
        5 => {
            let mut layer = p.layer(&id).unwrap().clone();
            layer.id = LayerId(format!("new{a}-{b}"));
            layer.children = None;
            Command::AddLayer {
                parent: None,
                index: 0,
                layer: Box::new(layer),
            }
        }
        _ => Command::SetDuration {
            seconds: Some((1 + b % 600).into()),
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    #[test]
    fn undo_redo_and_recovery(file in 0usize..51, ops in prop::collection::vec((any::<u8>(), 0usize..64, 0usize..1000), 1..30)) {
        let all = files();
        let start = import(&all[file % all.len()].1).unwrap();
        let mut s = Session::new(start.clone());
        let snap = s.snapshot().unwrap();
        let mut done = 0;
        for op in ops {
            let c = edit(s.project(), op);
            if s.execute(c).is_ok() { done += 1; }
        }
        let end = s.project().clone();
        let journal = s.journal().unwrap();
        let back = Session::recover(&snap, &journal).unwrap();
        prop_assert_eq!(back.project(), &end);
        let torn = journal + "{\"Do";
        let ok = Session::recover(&snap, &torn).is_ok();
        prop_assert!(ok);
        for _ in 0..done { s.undo().unwrap(); }
        prop_assert_eq!(s.project(), &start);
        for _ in 0..done { s.redo().unwrap(); }
        prop_assert_eq!(s.project(), &end);
        // whatever was edited must still export and import again
        if end.layers.iter().all(|l| l.children.is_none() || end.format == mx_model::Format::Template) {
            let out = export(&end).unwrap();
            prop_assert_eq!(export(&import(&out.to_string()).unwrap()).unwrap(), out);
        }
    }
}

#[test]
fn compositions_move_and_reject_cycles() {
    let text = r#"{"schema":"motionforge.template","version":2,"name":"c","layers":[{"type":"comp","layers":[{"type":"comp","layers":[]}]},{"type":"text"}]}"#;
    let mut s = Session::new(import(text).unwrap());
    let ids = s.project().ids();
    let start = s.project().clone();
    let cycle = Command::MoveLayer {
        id: ids[0].clone(),
        parent: Some(ids[1].clone()),
        index: 0,
    };
    assert!(s.execute(cycle).is_err());
    assert_eq!(s.project(), &start);
    s.execute(Command::MoveLayer {
        id: ids[2].clone(),
        parent: Some(ids[1].clone()),
        index: 0,
    })
    .unwrap();
    s.undo().unwrap();
    assert_eq!(s.project(), &start);
}

fn asset(n: usize) -> Asset {
    Asset {
        id: format!("as_{n}"),
        name: "a".into(),
        kind: "image".into(),
        data: "data:image/png;base64,AAAA".into(),
        extra: Default::default(),
    }
}
