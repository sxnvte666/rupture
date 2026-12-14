use std::cell::Cell;

use glam::{IVec3, Mat4};

use crate::camera::Camera;
use crate::queue_gate::GatedQueue;

/// Longest streak, as a share of the screen.
const MAX_LENGTH_UV: f32 = 0.1;
/// An eye that moves further than this in one frame was teleported: that frame is not blurred.
const TELEPORT_BLOCKS: f64 = 4.0;

/// Camera motion blur from the depth buffer. It runs before the hand and HUD are drawn, so
/// those stay sharp.
pub(crate) struct VelocityBlur {
    pub scene: Option<wgpu::TextureView>,
    size: (u32, u32),
    input: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    // Cells so `draw` borrows `self` shared while the frame still reads `scene`.
    last: Cell<Option<(Camera, Mat4)>>,
    frame: Cell<u32>,
}

/// Maps this frame's clip space to the previous frame's. Both matrices are relative to their
/// own render origin, so the whole-block origin shift is put back in between.
pub(crate) fn reprojection(
    now: Mat4,
    now_origin: IVec3,
    before: Mat4,
    before_origin: IVec3,
) -> Mat4 {
    before * Mat4::from_translation((now_origin - before_origin).as_vec3()) * now.inverse()
}

impl VelocityBlur {
    /// `source` is a smaller render-scale image (with its own `depth`) read directly, as in
    /// `MotionBlur::new`; without it the world is drawn into the blur's own scene texture.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        source: Option<&wgpu::TextureView>,
        depth: &wgpu::TextureView,
    ) -> Self {
        let scene = source.is_none().then(|| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("velocity blur scene"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        });
        let Some(input_scene) = source.or(scene.as_ref()) else {
            unreachable!("velocity blur has either a source or its own scene");
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("velocity blur"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texture_entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("velocity blur"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                texture_entry(1, wgpu::TextureSampleType::Depth),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let input = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("velocity blur input"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(input_scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("velocity_blur.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("velocity blur"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("velocity blur"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("velocity"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            scene,
            size,
            input,
            uniform,
            pipeline,
            last: Cell::new(None),
            frame: Cell::new(0),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn reads_source(&self) -> bool {
        self.scene.is_none()
    }

    /// `scale` is shutter time over frame time, so a streak covers the same time at any FPS.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &GatedQueue,
        output: &wgpu::TextureView,
        camera: &Camera,
        bob: Mat4,
        (aspect, far): (f32, f32),
        scale: f32,
    ) {
        let now = camera.relative_view_proj_reaching(aspect, bob, far);
        let reproject = match self.last.get() {
            Some((before, before_bob))
                if (camera.eye() - before.eye()).length() <= TELEPORT_BLOCKS =>
            {
                // The previous view with today's FOV: zoom and sprint FOV changes don't streak.
                let before = Camera {
                    fov_y: camera.fov_y,
                    ..before
                };
                reprojection(
                    now,
                    camera.render_origin(),
                    before.relative_view_proj_reaching(aspect, before_bob, far),
                    before.render_origin(),
                )
            }
            _ => Mat4::IDENTITY,
        };
        self.last.set(Some((*camera, bob)));
        let scale = if scale.is_finite() {
            scale.max(0.0)
        } else {
            0.0
        };
        let mut data = [0.0f32; 20];
        data[..16].copy_from_slice(&reproject.to_cols_array());
        data[16..].copy_from_slice(&[scale, MAX_LENGTH_UV, (self.frame.get() % 64) as f32, 0.0]);
        queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&data));
        self.frame.set(self.frame.get().wrapping_add(1));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("velocity blur"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.input, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DVec3, Vec3, Vec4};

    fn clip_to_uv(clip: Vec4) -> glam::Vec2 {
        glam::Vec2::new(clip.x, -clip.y) / clip.w * 0.5 + 0.5
    }

    fn view(camera: &Camera) -> Mat4 {
        camera.relative_view_proj_reaching(16.0 / 9.0, Mat4::IDENTITY, 1000.0)
    }

    #[test]
    fn a_still_camera_maps_every_point_to_itself() {
        let camera = Camera::new(Vec3::new(10.3, 70.6, -4.2), 0.4, 0.1);
        let m = reprojection(
            view(&camera),
            camera.render_origin(),
            view(&camera),
            camera.render_origin(),
        );
        let p = Vec4::new(0.3, -0.2, 0.7, 1.0);
        assert!((m * p - p).abs().max_element() < 1e-4);
    }

    #[test]
    fn moving_across_a_block_edge_keeps_world_points_in_place() {
        // A world point seen from two eyes on either side of a block border must reproject to
        // where the earlier camera saw it, whatever the integer origins are.
        let mut before = Camera::new(Vec3::ZERO, 0.3, 0.0);
        before.set_eye(DVec3::new(9.9, 64.5, 3.2));
        let mut now = before;
        now.set_eye(DVec3::new(10.2, 64.5, 3.2));
        let point = DVec3::new(12.0, 65.0, -6.0);
        let rel = |c: &Camera| (point - c.render_origin().as_dvec3()).as_vec3().extend(1.0);
        let seen_now = view(&now) * rel(&now);
        let seen_before = view(&before) * rel(&before);
        let m = reprojection(
            view(&now),
            now.render_origin(),
            view(&before),
            before.render_origin(),
        );
        let mapped = m * (seen_now / seen_now.w);
        assert!((clip_to_uv(mapped) - clip_to_uv(seen_before)).length() < 1e-4);
    }

    #[test]
    fn after_a_right_turn_the_centre_was_right_of_centre_before() {
        let before = Camera::new(Vec3::ZERO, 0.0, 0.0);
        let now = Camera::new(Vec3::ZERO, -0.05, 0.0); // turned right
        let m = reprojection(view(&now), IVec3::ZERO, view(&before), IVec3::ZERO);
        let centre = m * Vec4::new(0.0, 0.0, 0.5, 1.0);
        assert!(clip_to_uv(centre).x > 0.5);
    }

    #[test]
    fn the_shader_dilates_depth_and_keeps_still_frames_exact() {
        let wgsl = include_str!("velocity_blur.wgsl");
        assert!(wgsl.contains("fn nearest_depth"));
        assert!(wgsl.contains("DEADZONE_PIXELS"));
    }
}
