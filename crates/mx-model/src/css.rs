//! Just enough CSS to change one declaration of an inline style and leave the others as they were.

/// Split an inline style into `(name, value)` pairs. `;` inside quotes or brackets does not split.
pub fn declarations(style: &str) -> Vec<(String, String)> {
    let (mut out, mut start, mut depth, mut quote, mut escaped) = (Vec::new(), 0, 0u32, None, false);
    for (i, c) in style.char_indices().chain([(style.len(), ';')]) {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, c) {
            (_, '\\') => escaped = true,
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ';') if depth == 0 => {
                if let Some((n, v)) = style[start..i].split_once(':') {
                    out.push((n.trim().to_string(), v.trim().to_string()));
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

/// Is `name` set by the declaration `by` (itself, or a longhand of a shorthand)?
fn covered(name: &str, by: &str) -> bool {
    if name == by {
        return true;
    }
    match by {
        "background" | "font" | "padding" | "margin" | "mask" | "text-decoration" => {
            name.strip_prefix(by).is_some_and(|r| r.starts_with('-'))
        }
        "border" => name.starts_with("border-") && !name.ends_with("radius"),
        "border-radius" => name.starts_with("border-") && name.ends_with("-radius"),
        _ => false,
    }
}

/// Set (at the end, so it wins) or remove one property.
pub fn set(style: &str, name: &str, value: Option<&str>) -> String {
    let mut list = declarations(style);
    list.retain(|(n, _)| !covered(n, name));
    if let Some(v) = value {
        list.push((name.to_string(), v.to_string()));
    }
    list.iter().map(|(n, v)| format!("{n}: {v};")).collect::<Vec<_>>().join(" ")
}

/// Refuse anything that could become a second declaration, markup or a web request.
pub fn check(name: &str, value: &str) -> bool {
    let name_ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    let low = value.to_ascii_lowercase();
    name_ok
        && !value.trim().is_empty()
        && !low.contains("url(")
        && !value.contains(['<', '{', '}', '\\'])
        && declarations(&format!("{name}: {value}")).len() == 1
        && declarations(&format!("{name}: {value}; z: 1")).len() == 2
}
