//! Markers, in and out, moving clips and keyframes on projects the HTML editor saved.
use mx_import::{export, import};
use mx_model::{Command, Edit, LayerId, Session};
use serde_json::{json, Value};

const TWO: &str = include_str!("data/text_keys.mooxel.json");

fn saved(s: &Session) -> Value {
    export(s.project()).unwrap()
}

#[test]
fn every_clip_of_a_group_moves() {
    let mut s = Session::new(import(TWO).unwrap());
    let ids = [LayerId("el-new-1".into()), LayerId("el-new-2".into())];
    for id in &ids {
        let row = s.project().rows()[id];
        let trim = mx_model::Trim::DragEnd(row.start + 1.0);
        let command = s.project().trim(id, trim, &|_| None).unwrap().unwrap();
        s.execute(command).unwrap();
    }
    let before = ids.clone().map(|id| s.project().rows()[&id]);
    let edit = Edit::MoveClips {
        ids: ids.to_vec(),
        by: 0.5,
    };
    s.execute(Command::Edit(edit)).unwrap();
    for (id, was) in ids.iter().zip(before) {
        let now = s.project().rows()[id];
        assert!((now.start - was.start - 0.5).abs() < 1e-3, "{id:?} {was:?} {now:?}");
    }
    s.undo().unwrap();
    assert_eq!(ids.map(|id| s.project().rows()[&id]), before);
}

#[test]
fn marks_moves_and_keys_save_and_undo() {
    let mut s = Session::new(import(TWO).unwrap());
    let original = saved(&s);
    let run = |s: &mut Session, edit| s.execute(Command::Edit(edit)).unwrap();
    run(&mut s, Edit::Marker { at: 2.0 });
    run(&mut s, Edit::Marker { at: 1.0 });
    run(
        &mut s,
        Edit::InOut {
            mark_in: Some(1.0),
            mark_out: Some(2.5),
        },
    );
    assert_eq!(saved(&s)["doc"]["p1"]["markers"], json!([{"t": 1}, {"t": 2}]));
    assert_eq!(saved(&s)["doc"]["p1"]["io"], json!({"in": 1, "out": 2.5}));
    assert_eq!(s.project().markers(), [1.0, 2.0]);
    run(&mut s, Edit::Marker { at: 2.0 });
    assert_eq!(s.project().markers(), [1.0]);

    let ids = vec![LayerId("el-new-1".into()), LayerId("el-new-2".into())];
    let before = s.project().rows()[&ids[0]];
    run(
        &mut s,
        Edit::MoveClips {
            ids: ids.clone(),
            by: -100.0,
        },
    );
    let after = s.project().rows()[&ids[0]];
    assert!(after.start >= -1e-6 && after.start <= before.start);
    assert!((after.end - after.start - (before.end - before.start)).abs() < 1e-3);

    let keyed = |s: &Session| {
        s.project().layers.iter().find_map(|l| {
            let key = l.keys.iter().flatten().flat_map(|(_, k)| k).next()?;
            Some((l.id.clone(), key.time.as_f64()?))
        })
    };
    let (id, at) = keyed(&s).expect("the fixture has keyframes");
    let mut undone = 5;
    run(
        &mut s,
        Edit::Keys {
            id: id.clone(),
            from: at,
            to: Some(at + 0.5),
        },
    );
    assert!(s
        .project()
        .layer(&id)
        .unwrap()
        .keys
        .iter()
        .flatten()
        .any(|(_, k)| k.iter().any(|k| k.time.as_f64().is_some_and(|t| (t - at - 0.5).abs() < 1e-5))));
    run(
        &mut s,
        Edit::Keys {
            id: id.clone(),
            from: at + 0.5,
            to: None,
        },
    );
    undone += 2;
    run(
        &mut s,
        Edit::Lock {
            id: id.clone(),
            locked: true,
        },
    );
    assert!(s.execute(Command::Edit(Edit::MoveClips { ids: vec![id], by: 0.5 })).is_err());
    undone += 1;
    if let Ok(dir) = std::env::var("MX_KEEP") {
        std::fs::write(format!("{dir}/timeline.json"), saved(&s).to_string()).unwrap();
    }
    for _ in 0..undone {
        s.undo().unwrap();
    }
    assert_eq!(saved(&s), original);
}
