use crate::Frame;

pub fn max_channel_diff(a: &Frame, b: &Frame) -> Result<u8, String> {
    if (a.width, a.height) != (b.width, b.height) || a.rgba.len() != b.rgba.len() {
        return Err(format!("size mismatch: {}x{} and {}x{}", a.width, a.height, b.width, b.height));
    }
    Ok(a.rgba.iter().zip(&b.rgba).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0))
}
