//! Rectángulos con esquinas redondeadas, borde y sombra, suavizados en la GPU.

const SHADER: &str = r"
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) half: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) border: vec4<f32>,
    @location(4) style: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) i: u32,
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) border: vec4<f32>,
    @location(3) style: vec4<f32>,
    @location(4) screen: vec4<f32>,
) -> Out {
    // La sombra necesita sitio alrededor del rectángulo.
    let spread = style.z;
    let corner = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));
    let pixel = rect.xy - vec2<f32>(spread) + corner * (rect.zw + vec2<f32>(2.0 * spread));
    let ndc = vec2<f32>(pixel.x / screen.x * 2.0 - 1.0, 1.0 - pixel.y / screen.y * 2.0);
    let half = rect.zw * 0.5;
    return Out(vec4<f32>(ndc, 0.0, 1.0), pixel - (rect.xy + half), half, color, border, style.xyz);
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let radius = min(in.style.x, min(in.half.x, in.half.y));
    let q = abs(in.local) - in.half + vec2<f32>(radius);
    let distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    let spread = in.style.z;
    if (spread > 0.0) {
        let falloff = 1.0 - clamp(distance / spread, 0.0, 1.0);
        return vec4<f32>(in.color.rgb, in.color.a * falloff * falloff);
    }
    // Sin radio los bordes caen en píxeles enteros y no se suavizan.
    var cover = 1.0;
    if (radius > 0.0) {
        cover = clamp(0.5 - distance, 0.0, 1.0);
    }
    var color = in.color;
    if (in.style.y > 0.0) {
        let edge = clamp(distance + in.style.y + 0.5, 0.0, 1.0);
        let over = in.border.a * edge;
        let alpha = over + color.a * (1.0 - over);
        color = vec4<f32>((in.border.rgb * over + color.rgb * color.a * (1.0 - over)) / max(alpha, 0.0001), alpha);
    }
    return vec4<f32>(color.rgb, color.a * cover);
}
";

/// Un rectángulo en píxeles, con colores ya en el espacio del destino.
#[derive(Clone, Copy, Default)]
pub struct Instance {
    pub rect: [f32; 4],
    pub color: [f32; 4],
    pub border: [f32; 4],
    /// Radio, grosor del borde y extensión de la sombra.
    pub style: [f32; 4],
}

const STRIDE: u64 = 80;

pub struct Shapes {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    capacity: u64,
}

fn buffer(device: &wgpu::Device, instances: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("formas"),
        size: instances * STRIDE,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl Shapes {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("formas"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = wgpu::VertexBufferLayout {
            array_stride: STRIDE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("formas"),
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
        Self { pipeline, buffer: buffer(device, 512), capacity: 512 }
    }

    /// Sube las formas; los rangos de dibujo se eligen después.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[Instance], screen: (u32, u32)) {
        let needed = instances.len() as u64;
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.buffer = buffer(device, self.capacity);
        }
        let screen = [screen.0 as f32, screen.1 as f32, 0.0, 0.0];
        let bytes: Vec<u8> = instances
            .iter()
            .flat_map(|i| [i.rect, i.color, i.border, i.style, screen])
            .flatten()
            .flat_map(f32::to_ne_bytes)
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
