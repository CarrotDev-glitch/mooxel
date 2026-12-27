//! Grades as projects store them: serial nodes, packed LUTs and the built-in looks.

use crate::cube::Lut;
use crate::grade::{build, Prepared, Settings, Timeline};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The editor's built-in looks, generated from its `LOOKS` table.
const LOOKS: &str = include_str!("looks.json");

pub fn look_names() -> Vec<String> {
    serde_json::from_str::<Map<String, Value>>(LOOKS).map_or_else(|_| Vec::new(), |m| m.keys().cloned().collect())
}

/// Applies a look as the editor's button does: the look replaces the primaries and curves, and keeps the input
/// space, qualifier, LUT, window, bypass switches and extra nodes.
pub fn apply_look(current: &Settings, name: &str) -> Option<Settings> {
    let looks: Map<String, Value> = serde_json::from_str(LOOKS).ok()?;
    let mut new: Settings = serde_json::from_value(looks.get(name)?.clone()).ok()?;
    new.cs.clone_from(&current.cs);
    new.q.clone_from(&current.q);
    new.lut.clone_from(&current.lut);
    new.win.clone_from(&current.win);
    new.bp.clone_from(&current.bp);
    new.nx.clone_from(&current.nx);
    Some(new)
}

/// A LUT as stored in a project (`lutPack`): 16-bit values in strip layout, base64.
#[derive(Debug, Deserialize)]
struct Packed {
    id: String,
    kind: u8,
    n: usize,
    #[serde(default)]
    name: Option<String>,
    dmin: [f64; 3],
    dmax: [f64; 3],
    w: usize,
    h: usize,
    d: String,
}

pub fn base64(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("bad base64".into()),
        };
        bits = (bits << 6 | u32::from(v)) & 0x00ff_ffff;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Ok(out)
}

/// Reads one packed LUT. Sizes are checked: the file is not trusted.
pub fn unpack_lut(value: &Value) -> Result<(String, Lut), String> {
    let p = Packed::deserialize(value).map_err(|e| e.to_string())?;
    let entries = match p.kind {
        1 if (2..=16384).contains(&p.n) => p.n,
        2 if (2..=129).contains(&p.n) => p.n * p.n * p.n,
        _ => return Err("unsupported LUT kind or size".into()),
    };
    if p.w.checked_mul(p.h) != Some(entries) {
        return Err("LUT dimensions do not match its size".into());
    }
    let bytes = base64(&p.d)?;
    if bytes.len() != entries * 6 {
        return Err("LUT data has the wrong length".into());
    }
    let mut rgba = Vec::with_capacity(entries * 4);
    for texel in bytes.as_chunks::<6>().0 {
        for c in texel.as_chunks::<2>().0 {
            rgba.push(f32::from(u16::from_le_bytes([c[0], c[1]])) / 65535.0);
        }
        rgba.push(1.0);
    }
    let lut = Lut {
        title: p.name,
        dimensions: if p.kind == 1 { 1 } else { 3 },
        size: p.n,
        domain_min: p.dmin,
        domain_max: p.dmax,
        width: p.w,
        height: p.h,
        rgba,
    };
    Ok((p.id, lut))
}

/// The passes of a clip's grade, in order: node 1, then each extra node that is on and does something.
/// Tone and gamut mapping run once, in the last node. Also returns the ids of LUTs that are missing.
pub fn build_nodes(grade: &Settings, tl: &Timeline, luts: &HashMap<String, Lut>) -> Result<(Vec<Prepared>, Vec<String>), String> {
    let mut missing = Vec::new();
    if !grade.on {
        return Ok((Vec::new(), missing));
    }
    let mut lut_of = |g: &Settings| {
        let id = &g.lut.as_ref().filter(|_| !g.bp.lut)?.id;
        let found = luts.get(id);
        if found.is_none() && !id.is_empty() {
            missing.push(id.clone());
        }
        found
    };
    let extra: Vec<&Settings> = grade.nx.iter().take(7).filter(|n| n.on).collect();
    let flat = Timeline {
        tm: false,
        gm: false,
        ..tl.clone()
    };
    let lut = lut_of(grade);
    let mut out = vec![build(grade, if extra.is_empty() { tl } else { &flat }, lut)?];
    for (i, node) in extra.iter().enumerate() {
        // Each node reads the previous node's display output.
        let mut t = if i + 1 == extra.len() { tl.clone() } else { flat.clone() };
        t.dcs = "auto".into();
        let prepared = build(node, &t, lut_of(node))?;
        if !prepared.identity || node.win.is_some() {
            out.push(prepared);
        }
    }
    Ok((out, missing))
}
