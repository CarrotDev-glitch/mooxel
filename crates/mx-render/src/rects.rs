use crate::{Frame, Gpu};

const MAX: usize = 16;

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub radians: f32,
    pub color: [f32; 4],
    pub style: Style,
}

/// CSS-like paint beyond a plain fill. Lengths are in output pixels.
#[derive(Debug, Clone, Copy, Default)]
pub struct Style {
    /// Corner radii: top left, top right, bottom right, bottom left.
    pub radii: [f32; 4],
    pub ellipse: bool,
    /// 0 solid, 1 linear, 2 radial circle, 3 radial ellipse (both to the farthest corner). `color` is the first stop.
    pub gradient: u8,
    pub angle: f32,
    pub color1: [f32; 4],
    pub color2: [f32; 4],
    pub stops: [f32; 3],
    /// Stops four to eight. With a gradient, unused ones repeat the last stop.
    pub more_colors: [[f32; 4]; 5],
    pub more_stops: [f32; 5],
    /// Offset x, offset y, standard deviation.
    pub shadow: [f32; 3],
    pub shadow_color: [f32; 4],
    pub border: f32,
    pub border_color: [f32; 4],
    /// 1.0 minus the layer opacity, so that the default is opaque.
    pub transparency: f32,
}

impl Gpu {
    pub fn rects(&self, width: u32, height: u32, rects: &[Rect]) -> Result<Frame, String> {
        if rects.len() > MAX {
            return Err("too many layers".into());
        }
        let mut data = vec![rects.len() as f32, 0.0, 0.0, 0.0];
        for r in rects {
            let (sin, cos) = r.radians.sin_cos();
            data.extend([r.center[0], r.center[1], r.half[0], r.half[1]]);
            let y = &r.style;
            data.extend([cos, sin, f32::from(u8::from(y.ellipse)), y.angle]);
            data.extend(r.color);
            data.extend(y.radii);
            data.extend(y.color1);
            data.extend(y.color2);
            data.extend([y.stops[0], y.stops[1], y.stops[2], f32::from(y.gradient)]);
            data.extend([y.shadow[0], y.shadow[1], y.shadow[2], 0.0]);
            data.extend(y.shadow_color);
            data.extend([1.0 - y.transparency, y.border, 0.0, 0.0]);
            data.extend(y.border_color);
            data.extend(y.more_colors.iter().flatten());
            data.extend(y.more_stops);
            data.extend([0.0; 3]);
        }
        data.resize(4 + MAX * 72, 0.0);
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&uniform, 0, &bytes);

        let module = self.device.create_shader_module(wgpu::include_wgsl!("rects.wgsl"));
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.read_back(encoder, &target, size)
    }
}
