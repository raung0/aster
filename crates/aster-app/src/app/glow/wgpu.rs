//! WGPU implementation of the focus glow callback and compute-field path.

use super::*;
use eframe::{egui_wgpu, wgpu};
use std::sync::{atomic::Ordering, Mutex};
use wgpu::util::DeviceExt;

#[path = "wgpu_field.rs"]
mod field;

const ID: &str = "wgpu-glow";

struct Renderer {
    state: egui_wgpu::RenderState,
    pipeline: wgpu::RenderPipeline,
    fields: Option<field::Fields>,
}

pub(crate) fn init(cc: &eframe::CreationContext<'_>) {
    let Some(state) = cc.wgpu_render_state.clone() else {
        return;
    };
    let device = &state.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Focus glow"),
        source: wgpu::ShaderSource::Wgsl(
            concat!(include_str!("glow.wgsl"), include_str!("color.wgsl")).into(),
        ),
    });
    // Match egui's texture layout so the glow can bind the existing mask directly.
    let mask_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Glow mask layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Focus glow layout"),
        bind_group_layouts: &[&mask_layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Focus glow"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: Glow::STRIDE as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4,
                    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
                ],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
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
    cc.egui_ctx.data_mut(|data| {
        let fields = field::Fields::new(&state);
        data.insert_temp(
            Id::new(ID),
            Arc::new(Renderer {
                state,
                pipeline,
                fields,
            }),
        );
    });
}

pub(super) fn callback(
    p: &Painter,
    rect: Rect,
    glow: Arc<Glow>,
    opacity: f32,
) -> Option<PaintCallback> {
    let renderer = p
        .ctx()
        .data(|data| data.get_temp::<Arc<Renderer>>(Id::new(ID)))?;
    // In prepare, egui already has exclusive access to its renderer.
    // Snapshot the mask handle here and verify it again in paint.
    let source = renderer.fields.as_ref().and_then(|_| {
        renderer
            .state
            .renderer
            .read()
            .texture(&glow.texture)?
            .texture
            .clone()
    });
    Some(egui_wgpu::Callback::new_paint_callback(
        rect,
        Draw {
            renderer,
            glow,
            opacity,
            source,
            frame: p.ctx().cumulative_pass_nr(),
            prepared: Mutex::new(None),
        },
    ))
}

struct Draw {
    renderer: Arc<Renderer>,
    glow: Arc<Glow>,
    opacity: f32,
    source: Option<wgpu::Texture>,
    frame: u64,
    prepared: Mutex<Option<Arc<field::Field>>>,
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &wgpu::Device,
        _: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let (Some(fields), Some(source)) = (&self.renderer.fields, &self.source) {
            *self.prepared.lock().unwrap() =
                fields.prepare(device, encoder, &self.glow, source, self.frame);
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        let Renderer {
            state,
            pipeline,
            fields,
        } = &*self.renderer;
        // Eframe uploads texture deltas before paint. This read runs on the render
        // thread under its shared render-pass lock, after the upload lock is released.
        let renderer = state.renderer.read();
        let Some(texture) = renderer.texture(&self.glow.texture) else {
            return;
        };
        let field = self.prepared.lock().unwrap();
        if let (Some(fields), Some(field)) = (fields, field.as_ref()) {
            // A texture ID may have been reused since prepare; only draw a cached
            // field when it still belongs to the exact source texture we sampled.
            if texture.texture.as_ref() == Some(&field.source) {
                let vertices = field::vertices(&self.glow, &info, self.opacity);
                let buffer = state
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Glow field quad"),
                        contents: vertex_bytes(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                pass.set_pipeline(&fields.pipeline);
                pass.set_bind_group(0, &field.bindings, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..6, 0..1);
                field.painted.store(true, Ordering::Relaxed);
                return;
            }
        }

        // Use the direct mask-sampling pipeline when compute fields are disabled,
        // unavailable for this texture, or no longer match the source.
        let vertices = self.glow.vertices(&info, self.opacity);
        if vertices.is_empty() {
            return;
        }
        let buffer = state
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Glow quads"),
                contents: vertex_bytes(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &texture.bind_group, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..(vertices.len() / Glow::VERTEX_FLOATS) as u32, 0..1);
    }
}
