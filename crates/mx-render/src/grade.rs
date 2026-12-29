//! Runs a built grade on the GPU.

use crate::pass::Image;
use crate::{Frame, Gpu};
use mx_color::grade::Prepared;

impl Gpu {
    pub fn grade(&self, frame: &Frame, grade: &Prepared) -> Result<Frame, String> {
        self.download(&self.grade_image(&self.upload(frame)?, grade)?)
    }

    pub(crate) fn grade_image(&self, image: &Image, grade: &Prepared) -> Result<Image, String> {
        if grade.identity {
            return Ok(image.clone());
        }
        let p: Vec<f32> = grade
            .uniforms
            .named()
            .iter()
            .flat_map(|(_, v)| v.iter().map(|x| *x as f32))
            .collect();
        let data: [&[f32]; 3] = [&p, &grade.curves, &grade.lut];
        self.run(include_str!("grade.wgsl"), image.width, image.height, &[image], &data)
    }
}
