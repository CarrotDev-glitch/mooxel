//! Split, delete and duplicate on a project the HTML editor saved.
use mx_import::{export, import};
use mx_model::{Command, Edit, LayerId, Project, Session, Trim};
use serde_json::{json, Value};

const SOURCE: &str = include_str!("data/video.mooxel.json");

fn id(s: &str) -> LayerId {
    LayerId(s.into())
}

/// The fixture's clip runs from 1.24 s to 5.24 s of 6 s.
fn open() -> Session {
    Session::new(import(SOURCE).unwrap())
}

fn run(s: &mut Session, edit: Edit) {
    s.execute(Command::Edit(edit)).unwrap();
}

fn row(p: &Project, layer: &str) -> (f64, f64) {
    let r = p.rows()[&id(layer)];
    ((r.start * 1e3).round() / 1e3, (r.end * 1e3).round() / 1e3)
}

fn saved(s: &Session) -> Value {
    export(s.project()).unwrap()
}

/// Every edit undoes to the project as it was, and what is saved opens as what was saved.
fn check(s: &mut Session, edits: usize) {
    let text = saved(s).to_string();
    assert_eq!(export(&import(&text).unwrap()).unwrap(), saved(s));
    let done = s.project().clone();
    for _ in 0..edits {
        s.undo().unwrap();
    }
    assert_eq!(s.project(), open().project());
    for _ in 0..edits {
        s.redo().unwrap();
    }
    assert_eq!(s.project(), &done);
}

#[test]
fn split_cuts_the_footage_and_writes_every_copy() {
    let mut s = open();
    run(&mut s, Edit::Split { ids: vec![], at: 3.0 });
    let p = s.project();
    assert_eq!((row(p, "el-new-1"), row(p, "el-new-2")), ((1.24, 3.0), (3.0, 5.24)));
    assert_eq!(p.track(&id("el-new-2")), "el-new-1");
    let out = saved(&s);
    let state = &out["doc"]["state"];
    assert_eq!(state["v"]["ids"], json!(["el-new-1", "el-new-2"]));
    assert_eq!(state["v"]["d"]["el-new-1"]["m"]["vOut"], "1.76");
    let second = &state["v"]["d"]["el-new-2"];
    assert_eq!(
        (&second["m"]["vIn"], &second["m"]["vAnchor"], &second["m"]["vOut"]),
        (&json!("1.76"), &json!("3"), &json!("4"))
    );
    assert_eq!(
        (&second["s"], &second["op"], &second["r"]),
        (&json!("el-new-1"), &json!("1"), &json!([3, 5.24]))
    );
    assert_eq!(state["t"]["k"]["root"], json!(["el-new-1", "el-new-2"]));
    assert_eq!(state["t"]["m"]["el-new-2"]["id"], "el-new-2");
    assert_eq!(state["b"]["el-new-2"], state["b"]["el-new-1"]);
    assert_eq!(out["doc"]["p1"]["trk"]["el-new-2"], json!({"mute": false, "solo": false}));
    check(&mut s, 1);
}

#[test]
fn split_needs_the_playhead_inside() {
    let mut s = open();
    for at in [0.5, 1.26, 5.23] {
        let edit = Edit::Split {
            ids: vec![id("el-new-1")],
            at,
        };
        assert!(s.execute(Command::Edit(edit)).is_err());
    }
    assert_eq!(s.project(), open().project());
}

#[test]
fn delete_removes_every_reference_and_ripple_closes_the_gap() {
    let mut s = open();
    run(&mut s, Edit::Split { ids: vec![], at: 3.0 });
    run(
        &mut s,
        Edit::Delete {
            ids: vec![id("el-new-1")],
            ripple: true,
        },
    );
    // the second part moves back by the 1.76 s taken out, and is now a track of its own
    assert_eq!(row(s.project(), "el-new-2"), (1.24, 3.48));
    assert_eq!(s.project().track(&id("el-new-2")), "el-new-2");
    assert!(!saved(&s)["doc"].to_string().contains("el-new-1"));
    check(&mut s, 2);
}

#[test]
fn duplicate_goes_after_the_clip_and_lengthens_the_project() {
    let mut s = open();
    run(&mut s, Edit::Duplicate { ids: vec![id("el-new-1")] });
    let p = s.project();
    assert_eq!((p.length(), row(p, "el-new-2")), (9.24, (5.24, 9.24)));
    assert_eq!(row(p, "el-new-1"), (1.24, 5.24));
    let out = saved(&s);
    assert_eq!(out["doc"]["state"]["v"]["d"]["el-new-2"]["m"]["vAnchor"], "5.24");
    assert_eq!(out["doc"]["duration"], json!(9.24));
    // 230 px a second, as before
    assert_eq!(out["doc"]["state"]["c"][0]["width"], "2125.2px");
    check(&mut s, 1);
}

#[test]
fn a_trim_updates_the_range_the_editor_restores() {
    let mut s = open();
    let trim = s.project().trim(&id("el-new-1"), Trim::DragEnd(4.0), &|_| None).unwrap().unwrap();
    s.execute(trim).unwrap();
    assert_eq!(saved(&s)["doc"]["state"]["v"]["d"]["el-new-1"]["r"], json!([1.24, 4]));
    check(&mut s, 1);
}

#[test]
fn parts_of_a_split_clip_keep_one_set_of_keys() {
    let mut p = import(SOURCE).unwrap();
    let keys = json!([{"id": "k1", "time": 2, "value": 0, "ease": "linear"}, {"id": "k2", "time": 4, "value": 10}]);
    let keys = serde_json::from_value::<Vec<Value>>(keys).unwrap();
    let keys = keys
        .into_iter()
        .map(|k| mx_model::Key {
            time: k["time"].as_number().unwrap().clone(),
            value: k["value"].as_number().unwrap().clone(),
            ease: k["ease"].as_str().map(String::from),
            extra: [("id".to_string(), k["id"].clone())].into_iter().collect(),
        })
        .collect();
    p.layers[0].keys = Some([("posX".to_string(), keys)].into_iter().collect());
    let mut s = Session::new(p);
    let times = |s: &Session, layer: &str| -> Vec<f64> {
        let keys = &s.project().layer(&id(layer)).unwrap().keys.as_ref().unwrap()["posX"];
        keys.iter().map(|k| (k.time.as_f64().unwrap() * 100.0).round() / 100.0).collect()
    };
    run(&mut s, Edit::Split { ids: vec![], at: 3.0 });
    assert_eq!(times(&s, "el-new-2"), [2.0, 4.0]);
    // 1.24 to 3 is repeated at 3 to 4.76: the key at 2, with keys made at both edges
    run(&mut s, Edit::Duplicate { ids: vec![id("el-new-1")] });
    let all = times(&s, "el-new-1");
    assert_eq!(times(&s, "el-new-2"), all);
    assert_eq!(times(&s, "el-new-3"), all);
    assert_eq!(all, [2.0, 3.0, 3.76, 4.0]);
}

#[test]
fn a_locked_clip_is_not_deleted() {
    let text = SOURCE.replacen("\"cls\":false", "\"cls\":true", 1);
    let text = if text == SOURCE {
        SOURCE.replacen("\"cls\": false", "\"cls\": true", 1)
    } else {
        text
    };
    assert_ne!(text, SOURCE);
    let mut s = Session::new(import(&text).unwrap());
    let edit = Edit::Delete {
        ids: vec![id("el-new-1")],
        ripple: false,
    };
    assert!(s.execute(Command::Edit(edit)).is_err());
}
