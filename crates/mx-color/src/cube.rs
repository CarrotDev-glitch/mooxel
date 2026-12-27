//! `.cube` LUT files, 1D and 3D, read the way the editor reads them.

#[derive(Debug, Clone, PartialEq)]
pub struct Lut {
    pub title: Option<String>,
    /// 1 or 3.
    pub dimensions: u8,
    pub size: usize,
    pub domain_min: [f64; 3],
    pub domain_max: [f64; 3],
    pub width: usize,
    pub height: usize,
    /// Texture layout. A 1D LUT is `size` x 1. A 3D LUT is a strip with x = blue * size + red, y = green.
    pub rgba: Vec<f32>,
}

pub fn parse(text: &str) -> Result<Lut, String> {
    let (mut n1, mut n3) = (0usize, 0usize);
    let mut title = None;
    let (mut domain_min, mut domain_max) = ([0.0; 3], [1.0; 3]);
    let mut values: Vec<f32> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let size = || parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
            let triple = || std::array::from_fn(|i| parts.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN));
            match parts[0].to_ascii_uppercase().as_str() {
                "TITLE" => {
                    let quoted = line.split('"').collect::<Vec<_>>();
                    if quoted.len() >= 3 && !quoted[1].is_empty() {
                        title = Some(quoted[1].to_string());
                    }
                }
                "LUT_1D_SIZE" => n1 = size(),
                "LUT_3D_SIZE" => n3 = size(),
                "DOMAIN_MIN" => domain_min = triple(),
                "DOMAIN_MAX" => domain_max = triple(),
                _ => {}
            }
            continue;
        }
        if parts.len() < 3 {
            continue;
        }
        for part in &parts[..3] {
            match part.parse::<f32>() {
                Ok(v) if v.is_finite() => values.push(v),
                _ => return Err(format!("bad data line {}", number + 1)),
            }
        }
    }
    if (n1 > 0) == (n3 > 0) {
        return Err(if n1 > 0 {
            "file has both 1D and 3D sizes".into()
        } else {
            "missing LUT_1D_SIZE / LUT_3D_SIZE".into()
        });
    }
    let size = n1.max(n3);
    if size < 2 || size > if n1 > 0 { 16384 } else { 129 } {
        return Err(format!("unsupported LUT size {size}"));
    }
    let entries = if n1 > 0 { size } else { size * size * size };
    if values.len() != entries * 3 {
        return Err(format!("expected {entries} entries, found {}", values.len() / 3));
    }
    if (0..3).any(|i| domain_max[i].partial_cmp(&domain_min[i]) != Some(std::cmp::Ordering::Greater)) {
        return Err("bad DOMAIN".into());
    }
    let (width, height) = if n1 > 0 { (size, 1) } else { (size * size, size) };
    let mut rgba = vec![0.0; width * height * 4];
    for (i, rgb) in values.chunks(3).enumerate() {
        // A .cube file runs through red fastest, then green, then blue.
        let texel = if n1 > 0 {
            i
        } else {
            let (r, g, b) = (i % size, i / size % size, i / (size * size));
            g * width + b * size + r
        };
        rgba[texel * 4..texel * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 1.0]);
    }
    Ok(Lut {
        title,
        dimensions: if n1 > 0 { 1 } else { 3 },
        size,
        domain_min,
        domain_max,
        width,
        height,
        rgba,
    })
}
