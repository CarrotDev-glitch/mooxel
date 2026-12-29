//! Layer headers on projects the HTML editor saved.
use mx_import::{export, import};
use mx_model::{Command, Edit, LayerId, Session, Trim};
use serde_json::Value;

const TWO: &str = include_str!("data/text_keys.mooxel.json");
const VIDEO: &str = include_str!("data/video.mooxel.json");

fn id(s: &str) -> LayerId {
    LayerId(s.into())
}

fn open(source: &str) -> Session {
    Session::new(import(source).unwrap())
}

fn run(s: &mut Session, edit: Edit) {
    s.execute(Command::Edit(edit)).unwrap();
}

fn saved(s: &Session) -> Value {
    export(s.project()).unwrap()
}

/// Kept for opening in the HTML editor.
fn keep(name: &str, s: &Session) {
    if let Ok(dir) = std::env::var("MX_KEEP") {
        std::fs::write(format!("{dir}/{name}.json"), saved(s).to_string()).unwrap();
    }
}

fn refused(s: &mut Session, edit: Edit) {
    let before = saved(s);
    assert!(s.execute(Command::Edit(edit)).is_err());
    assert_eq!(saved(s), before);
}

#[test]
fn headers_write_every_copy_and_undo() {
    let mut s = open(TWO);
    let original = saved(&s);
    keep("original", &s);
    let one = || id("el-new-1");

    run(
        &mut s,
        Edit::Rename {
            id: one(),
            name: "Title".into(),
        },
    );
    let doc = &saved(&s)["doc"];
    assert_eq!(doc["layers"][0]["data"]["layerName"], "Title");
    assert_eq!(doc["state"]["t"]["m"]["el-new-1"]["name"], "Title");
    assert_eq!(doc["state"]["t"]["m"]["el-new-1"]["renamed"], true);

    run(&mut s, Edit::Hide { id: one(), hidden: true });
    run(&mut s, Edit::Lock { id: one(), locked: true });
    let doc = &saved(&s)["doc"];
    assert_eq!(doc["state"]["t"]["m"]["el-new-1"]["visible"], false);
    assert_eq!(doc["state"]["t"]["m"]["el-new-1"]["locked"], true);
    assert_eq!(doc["layers"][0]["cls"], true);
    let classes = doc["layers"][0]["classes"].to_string();
    assert!(classes.contains("mf-hidden") && classes.contains("mf-locked"));

    run(&mut s, Edit::Reorder { id: one(), up: true });
    let doc = &saved(&s)["doc"];
    assert_eq!(doc["state"]["t"]["k"]["root"], serde_json::json!(["el-new-1", "el-new-2"]));
    assert_eq!(doc["layers"][1]["id"], "el-new-1");
    refused(&mut s, Edit::Reorder { id: one(), up: true });
    keep("edited", &s);

    for _ in 0..4 {
        s.undo().unwrap();
    }
    assert_eq!(saved(&s), original);
    for _ in 0..4 {
        s.redo().unwrap();
    }
    assert_eq!(saved(&s)["doc"]["layers"][1]["id"], "el-new-1");
}

#[test]
fn locked_clips_refuse_trim_split_and_delete() {
    let mut s = open(VIDEO);
    let one = || id("el-new-1");
    run(&mut s, Edit::Lock { id: one(), locked: true });
    for trim in [
        Trim::Start(2.0),
        Trim::End(3.0),
        Trim::DragEnd(3.0),
        Trim::Move(0.0),
        Trim::Slip(0.5),
    ] {
        assert!(s.project().trim(&one(), trim, &|_| None).is_err());
    }
    refused(&mut s, Edit::Split { ids: vec![one()], at: 3.0 });
    refused(&mut s, Edit::Split { ids: vec![], at: 3.0 });
    refused(
        &mut s,
        Edit::Delete {
            ids: vec![one()],
            ripple: false,
        },
    );
    run(&mut s, Edit::Lock { id: one(), locked: false });
    run(&mut s, Edit::Split { ids: vec![one()], at: 3.0 });
}

#[test]
fn a_split_track_is_one_header_and_the_copy_is_listed_above() {
    let mut s = open(TWO);
    let original = saved(&s);
    let at = {
        let r = s.project().rows()[&id("el-new-1")];
        (r.start + r.end) / 2.0
    };
    run(
        &mut s,
        Edit::Split {
            ids: vec![id("el-new-1")],
            at,
        },
    );
    let order = |s: &Session| saved(s)["doc"]["state"]["t"]["k"]["root"].clone();
    assert_eq!(order(&s), serde_json::json!(["el-new-2", "el-new-3", "el-new-1"]));
    run(
        &mut s,
        Edit::Lock {
            id: id("el-new-3"),
            locked: true,
        },
    );
    assert_eq!(saved(&s)["doc"]["state"]["t"]["m"]["el-new-1"]["locked"], true);
    run(
        &mut s,
        Edit::Reorder {
            id: id("el-new-1"),
            up: true,
        },
    );
    assert_eq!(order(&s), serde_json::json!(["el-new-3", "el-new-1", "el-new-2"]));
    keep("split", &s);
    for _ in 0..3 {
        s.undo().unwrap();
    }
    assert_eq!(saved(&s), original);
}
