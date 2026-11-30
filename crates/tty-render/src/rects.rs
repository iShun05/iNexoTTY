//! Rectángulos de color: fondos de celda, selección, subrayado y cursor.

const SHADER: &str = r"
struct Out { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32> };

@vertex
fn vs_main(@builtin(vertex_index) i: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>) -> Out {
    let x = select(rect.x, rect.z, (i & 1u) == 1u);
    let y = select(rect.y, rect.w, (i & 2u) == 2u);
    return Out(vec4<f32>(x, y, 0.0, 1.0), color);
}

@fragment
fn fs_main(input: Out) -> @location(0) vec4<f32> { return input.color; }
";

/// Rectángulo ya en coordenadas de recorte y color en el espacio del destino.
#[derive(Clone, Copy)]
pub struct Instance {
    pub rect: [f32; 4],
    pub color: [f32; 4],
}

const STRIDE: u64 = 32;

pub struct Rects {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    capacity: u64,
}

fn buffer(device: &wgpu::Device, instances: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rectangulos"),
        size: instances * STRIDE,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Rects {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rectangulos"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = wgpu::VertexBufferLayout {
            array_stride: STRIDE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rectangulos"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(layout)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::default(),
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            cache: None,
            multiview_mask: None,
        });
        Self { pipeline, buffer: buffer(device, 256), capacity: 256 }
    }

    /// Sube los rectángulos; los rangos de dibujo se eligen después.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[Instance]) {
        let needed = instances.len() as u64;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.buffer = buffer(device, self.capacity);
        }
        let bytes: Vec<u8> = instances
            .iter()
            .flat_map(|i| i.rect.iter().chain(&i.color))
            .flat_map(|v| v.to_ne_bytes())
            .collect();
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, &bytes);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>) {
        if !range.is_empty() {
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..4, range);
        }
    }
}
