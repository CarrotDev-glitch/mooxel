//! Runs a built grade on the GPU.

use crate::{Frame, Gpu};
use mx_color::grade::Prepared;

impl Gpu {
    pub fn grade(&self, frame: &Frame, grade: &Prepared) -> Result<Frame, String> {
        if grade.identity {
            return Ok(Frame {
                width: frame.width,
                height: frame.height,
                rgba: frame.rgba.clone(),
            });
        }
        let p: Vec<f32> = grade
            .uniforms
            .named()
            .iter()
            .flat_map(|(_, v)| v.iter().map(|x| *x as f32))
            .collect();
        let data: [&[f32]; 3] = [&p, &grade.curves, &grade.lut];
        self.pass(include_str!("grade.wgsl"), frame.width, frame.height, &[frame], &data)
    }
}
