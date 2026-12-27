//! Cached compute-generated glow fields for large or repeatedly drawn masks.

use super::*;
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

const CACHE_BYTES: u64 = 8 * 1024 * 1024;
const CACHE_ENTRIES: usize = 128;
const MAX_FIELD_BYTES: u64 = 512 * 1024;

// Reuse compute results across frames while bounding memory for many masks.
pub(super) struct Fields {
    compute: [wgpu::ComputePipeline; 3],
    compute_layout: wgpu::BindGroupLayout,
    draw_layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    cache: Mutex<VecDeque<Entry>>,
}

struct Entry {
    // Texture ids can be recycled, so `source` is checked through the field too.
    texture_id: TextureId,
    shape: Vec<u32>,
    field: Arc<Field>,
    bytes: u64,
    frame: u64,
}

pub(super) struct Field {
    pub(super) source: wgpu::Texture,
    pub(super) bindings: wgpu::BindGroup,
    // Set after draw submission so a prepared but skipped field is not reused.
    pub(super) painted: AtomicBool,
}

fn entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn buffer(kind: wgpu::BufferBindingType) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: kind,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

impl Fields {
    pub(super) fn new(state: &egui_wgpu::RenderState) -> Option<Self> {
        use wgpu::{BufferBindingType as Buffer, ShaderStages as Stage};
        let capabilities = state.adapter.get_downlevel_capabilities().flags;
        if !capabilities.contains(
            wgpu::DownlevelFlags::COMPUTE_SHADERS | wgpu::DownlevelFlags::FRAGMENT_STORAGE,
        ) || state.device.limits().max_storage_buffers_per_shader_stage < 3
        {
            return None;
        }
        let device = &state.device;
        let compute_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Glow field compute inputs"),
            entries: &[
                entry(
                    0,
                    Stage::COMPUTE,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    Stage::COMPUTE,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(2, Stage::COMPUTE, buffer(Buffer::Uniform)),
                entry(
                    3,
                    Stage::COMPUTE,
                    buffer(Buffer::Storage { read_only: true }),
                ),
                entry(
                    4,
                    Stage::COMPUTE,
                    buffer(Buffer::Storage { read_only: false }),
                ),
                entry(
                    5,
                    Stage::COMPUTE,
                    buffer(Buffer::Storage { read_only: false }),
                ),
            ],
        });
        let compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Glow field compute layout"),
                bind_group_layouts: &[&compute_layout],
                push_constant_ranges: &[],
            });
        let field_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Glow field preparation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("field.wgsl").into()),
        });
        let compute = ["spread", "blur_horizontal", "blur_vertical"].map(|entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&compute_pipeline_layout),
                module: &field_shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Glow field draw inputs"),
            entries: &[
                entry(
                    0,
                    Stage::FRAGMENT,
                    buffer(Buffer::Storage { read_only: true }),
                ),
                entry(1, Stage::FRAGMENT, buffer(Buffer::Uniform)),
            ],
        });
        let draw_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Glow field draw layout"),
            bind_group_layouts: &[&draw_layout],
            push_constant_ranges: &[],
        });
        let draw_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Glow field display"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("field_draw.wgsl"), include_str!("color.wgsl")).into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Glow field display"),
            layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &draw_shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 7 * size_of::<f32>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x2,
                        2 => Float32x3
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &draw_shader,
                entry_point: Some(if state.target_format.is_srgb() {
                    "linear"
                } else {
                    "gamma"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: state.target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Some(Self {
            compute,
            compute_layout,
            draw_layout,
            pipeline,
            sampler,
            cache: Default::default(),
        })
    }

    pub(super) fn prepare(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        glow: &Glow,
        source: &wgpu::Texture,
        frame: u64,
    ) -> Option<Arc<Field>> {
        let grid_step = glow.blur_step * 0.5;
        let size = (glow.bounds.size() / grid_step).ceil();
        let (width, height) = (size.x as u32, size.y as u32);
        let bytes = u64::from(width.checked_mul(height)?) * size_of::<f32>() as u64;
        if bytes == 0 || bytes > MAX_FIELD_BYTES {
            return None;
        }
        let mut glyphs = Vec::new();
        for glyph in glow.rows.iter().flatten() {
            let rect = glyph.rect.translate(-glow.bounds.min.to_vec2());
            glyphs.extend([
                rect.min.x,
                rect.min.y,
                rect.max.x,
                rect.max.y,
                glyph.uv.min.x,
                glyph.uv.min.y,
                glyph.uv.max.x,
                glyph.uv.max.y,
            ]);
        }
        let params = [
            width as f32,
            height as f32,
            (glyphs.len() / 8) as f32,
            if glow.font_mask { 1. } else { 0. },
            grid_step,
            glow.spread,
            0.,
            0.,
        ];
        // Bitwise float keys avoid approximate equality when matching cached layouts.
        let shape: Vec<_> = params
            .iter()
            .chain(&glyphs)
            .map(|value| value.to_bits())
            .collect();
        let mut cache = self.cache.lock().unwrap();
        cache.retain(|entry| entry.texture_id != glow.texture || entry.field.source == *source);
        if let Some(position) = cache
            .iter()
            .position(|entry| entry.texture_id == glow.texture && entry.shape == shape)
        {
            let entry = cache.remove(position)?;
            // Eframe can skip submission after prepare if surface acquisition fails.
            if entry.frame == frame || entry.field.painted.load(Ordering::Relaxed) {
                let field = entry.field.clone();
                cache.push_back(entry);
                return Some(field);
            }
        }

        let glyph_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Glow glyphs"),
            contents: vertex_bytes(&glyphs),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Glow field dimensions"),
            contents: vertex_bytes(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let coverage = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Cached glow coverage"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let horizontal = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Glow horizontal blur scratch"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let view = source.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Glow field inputs"),
            layout: &self.compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: glyph_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: coverage.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: horizontal.as_entire_binding(),
                },
            ],
        });
        // The separable passes execute before egui's paint pass on this same frame.
        for pipeline in &self.compute {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }

        let field = Arc::new(Field {
            source: source.clone(),
            painted: AtomicBool::new(false),
            bindings: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Cached glow coverage"),
                layout: &self.draw_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: coverage.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            }),
        });
        let mut occupied: u64 = cache.iter().map(|entry| entry.bytes).sum();
        while occupied + bytes > CACHE_BYTES || cache.len() >= CACHE_ENTRIES {
            occupied -= cache.pop_front()?.bytes;
        }
        cache.push_back(Entry {
            texture_id: glow.texture,
            shape,
            field: field.clone(),
            bytes,
            frame,
        });
        Some(field)
    }
}

pub(super) fn vertices(glow: &Glow, info: &PaintCallbackInfo, opacity: f32) -> [f32; 42] {
    let viewport = info.viewport_in_pixels();
    let top_left = pos2(viewport.left_px as f32, viewport.top_px as f32);
    let viewport_size = vec2(viewport.width_px as f32, viewport.height_px as f32);
    let clip_axes = vec2(2., -2.) / viewport_size;
    let clip_min =
        (info.viewport.min * info.pixels_per_point - top_left) * clip_axes + vec2(-1., 1.);
    let clip_size = info.viewport.size() * info.pixels_per_point * clip_axes;
    let grid_size = glow.bounds.size() / (glow.blur_step * 0.5);
    let mut vertices = [0.; 42];
    for (out, corner) in vertices.chunks_exact_mut(7).zip([
        vec2(0., 0.),
        vec2(1., 0.),
        vec2(0., 1.),
        vec2(0., 1.),
        vec2(1., 0.),
        vec2(1., 1.),
    ]) {
        let clip = clip_min + clip_size * corner;
        let uv = grid_size * corner;
        out.copy_from_slice(&[
            clip.x,
            clip.y,
            uv.x,
            uv.y,
            glow.mask_strength,
            glow.alpha,
            glow.painter_opacity * opacity,
        ]);
    }
    vertices
}
