//! The portable device and S0 control. @ref LLP 1149 D5.1, D6.3, D11.
//!
//! A call encodes its commands and takes the next `Submission`. The queue gets them
//! at the next `flush`, every call's since the last in one submit. A wait for such a
//! call flushes, as do a readback, a presentation, a scanout and the end of a GPU
//! span, so a frame's passes are one submit.

use super::{check_region, texture_ids};
use super::{Device, Error, Format, GpuTime, Info, Result, Submission, TextureDesc};
use crate::instance::{flags, Batch, Bindings, Brush, Frame, Instance, Kind, TextureId};
use std::collections::{BTreeMap, HashMap};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

mod atlas;
mod cache;
mod mips;
#[cfg(any(target_os = "linux", test))]
mod panel_blit;
#[cfg(target_os = "macos")]
mod present;
mod programs;
#[cfg(target_os = "linux")]
pub mod scanout;
mod solid;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
mod timing;

const SHADER: &str = include_str!("../../shaders/ink.wgsl");
const ATTRIBUTES: [::wgpu::VertexAttribute; 12] = ::wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Uint32x4, 3 => Float32x4,
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Uint32x4,
    8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4
];

// The fixed instance ABI and bind group in ink.wgsl. Scene-sized allocations
// are checked separately when textures and buffers are made.
fn requested_limits(available: ::wgpu::Limits) -> Result<::wgpu::Limits> {
    let limits = ::wgpu::Limits::default().or_worse_values_from(&available);
    let needed = ::wgpu::Limits {
        max_texture_dimension_2d: 1,
        max_buffer_size: size_of::<Instance>() as u64,
        max_bind_groups: 1,
        max_bind_groups_plus_vertex_buffers: 2,
        max_bindings_per_bind_group: 9,
        max_sampled_textures_per_shader_stage: 7,
        max_samplers_per_shader_stage: 1,
        max_uniform_buffers_per_shader_stage: 1,
        max_uniform_buffer_binding_size: 16,
        max_vertex_buffers: 1,
        max_vertex_attributes: ATTRIBUTES.len() as u32,
        max_vertex_buffer_array_stride: size_of::<Instance>() as u32,
        max_inter_stage_shader_variables: 13,
        max_color_attachments: 1,
        max_color_attachment_bytes_per_sample: ::wgpu::TextureFormat::Rgba8Unorm
            .target_pixel_byte_cost()
            .unwrap(),
        ..limits.clone()
    };
    let mut error = None;
    needed.check_limits_with_fail_fn(&limits, true, |name, need, have| {
        error = Some(Error::Device(format!(
            "Ink needs {name} >= {need}, adapter offers {have}"
        )));
    });
    error.map_or(Ok(limits), Err)
}

struct Texture {
    raw: ::wgpu::Texture,
    view: ::wgpu::TextureView,
    desc: TextureDesc,
    last: Submission,
}

#[derive(Clone)]
pub struct Buffer {
    raw: ::wgpu::Buffer,
    last: Arc<AtomicU64>,
}

/// The instances and viewports of the passes one flush submits.
struct BufferSlot {
    buffer: Buffer,
    capacity: u64,
    /// The bytes of `buffer` that hold the unflushed passes' instances, each pass's
    /// after the last's.
    used: u64,
    /// One for each unflushed pass, kept for the next flush's.
    viewports: Vec<::wgpu::Buffer>,
    /// The unflushed passes that draw from this slot.
    passes: usize,
}

pub struct Wgpu {
    #[cfg(target_os = "macos")]
    instance: ::wgpu::Instance,
    #[cfg(target_os = "macos")]
    adapter: ::wgpu::Adapter,
    #[cfg(target_os = "macos")]
    window: Option<present::Window>,
    device: ::wgpu::Device,
    queue: ::wgpu::Queue,
    pipeline: ::wgpu::RenderPipeline,
    replace_pipeline: ::wgpu::RenderPipeline,
    solid_pipeline: ::wgpu::RenderPipeline,
    programs: Vec<::wgpu::RenderPipeline>,
    mip_pipeline: ::wgpu::RenderPipeline,
    #[cfg(test)]
    pub(super) general_only: bool,
    layout: ::wgpu::BindGroupLayout,
    sampler: ::wgpu::Sampler,
    repeat_sampler: ::wgpu::Sampler,
    buffers: [BufferSlot; 3],
    next_buffer: usize,
    white_alpha: Texture,
    white_color: Texture,
    textures: HashMap<TextureId, Texture>,
    next_texture: u64,
    /// The last call's number.
    submitted: Submission,
    /// The last call the queue has. The commands of those after it are in `batch`.
    flushed: Submission,
    batch: Vec<::wgpu::CommandBuffer>,
    #[cfg(test)]
    pub(super) submits: u32,
    done: Arc<AtomicU64>,
    pending: BTreeMap<u64, Pending>,
    retired_textures: Vec<(Submission, Texture)>,
    retired_buffers: Vec<(Submission, ::wgpu::Buffer)>,
    info: Info,
    errors: Arc<Mutex<Option<Error>>>,
    /// Made by the first `begin_gpu_span`.
    timing: Option<timing::Timing>,
}

enum Pending {
    Submitted(::wgpu::SubmissionIndex),
    #[cfg(target_os = "macos")]
    Present(std::sync::mpsc::Receiver<Result<::wgpu::SubmissionIndex>>),
}

impl Pending {
    fn index(&mut self) -> Result<::wgpu::SubmissionIndex> {
        #[cfg(target_os = "macos")]
        if let Self::Present(receiver) = self {
            *self = Self::Submitted(
                receiver
                    .recv()
                    .map_err(|_| Error::DeviceLost("wgpu presentation stopped".into()))??,
            );
        }
        match self {
            Self::Submitted(index) => Ok(index.clone()),
            #[cfg(target_os = "macos")]
            Self::Present(_) => unreachable!(),
        }
    }
}

impl Wgpu {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new() -> Result<Self> {
        block_on(Self::open())
    }

    /// Browser callers await this without blocking the event loop.
    pub async fn open() -> Result<Self> {
        crate::counters::initialize();
        #[cfg(target_os = "macos")]
        let _trace = super::apple::Trace::new(c"boot wgpu constructor");
        let started = Instant::now();
        let instance = ::wgpu::Instance::new(::wgpu::InstanceDescriptor {
            // wgpu-types' environment helper is inert without its `std` feature.
            backends: std::env::var("WGPU_BACKEND")
                .map(|value| ::wgpu::Backends::from_comma_list(&value))
                .unwrap_or(::wgpu::Backends::PRIMARY),
            ..::wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = instance
            .request_adapter(&::wgpu::RequestAdapterOptions {
                power_preference: ::wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .map_err(|e| Error::NoAdapter(e.to_string()))?;
        let desc = Self::device_descriptor(&adapter)?;
        let (device, queue) = adapter
            .request_device(&desc)
            .await
            .map_err(|e| Error::Device(e.to_string()))?;
        Self::from_device(instance, adapter, device, queue, started).await
    }

    fn device_descriptor(adapter: &::wgpu::Adapter) -> Result<::wgpu::DeviceDescriptor<'static>> {
        Ok(::wgpu::DeviceDescriptor {
            label: Some("exact-ink"),
            required_limits: requested_limits(adapter.limits())?,
            // This allows timestamp queries and makes none: `begin_gpu_span` makes
            // the first.
            required_features: adapter.features()
                & (::wgpu::Features::PIPELINE_CACHE | ::wgpu::Features::TIMESTAMP_QUERY),
            ..Default::default()
        })
    }

    async fn from_device(
        _instance: ::wgpu::Instance,
        adapter: ::wgpu::Adapter,
        device: ::wgpu::Device,
        queue: ::wgpu::Queue,
        started: Instant,
    ) -> Result<Self> {
        let adapter_info = adapter.get_info();
        let caching = device.features().contains(::wgpu::Features::PIPELINE_CACHE);
        let failures = Arc::new(Mutex::new(None));
        let errors = failures.clone();
        device.on_uncaptured_error(Arc::new(move |error| {
            errors
                .lock()
                .unwrap()
                .get_or_insert_with(|| Error::Device(error.to_string()));
        }));
        let lost = failures.clone();
        device.set_device_lost_callback(move |reason, message| {
            *lost.lock().unwrap() = Some(Error::DeviceLost(format!("{reason:?}: {message}")));
        });
        let device_ms = started.elapsed().as_secs_f64() * 1000.;
        let started = Instant::now();
        let errors = device.push_error_scope(::wgpu::ErrorFilter::Validation);
        let path = caching
            .then(|| cache::path(&adapter_info, SHADER))
            .flatten();
        let data = path.as_ref().and_then(|p| std::fs::read(p).ok());
        let cache = caching.then(|| {
            // SAFETY: only bytes from this adapter's wgpu cache are supplied.
            // The key includes the driver and shader; fallback rejects stale headers.
            unsafe {
                device.create_pipeline_cache(&::wgpu::PipelineCacheDescriptor {
                    label: Some("exact-ink"),
                    data: data.as_deref(),
                    fallback: true,
                })
            }
        });
        let shader = device.create_shader_module(::wgpu::ShaderModuleDescriptor {
            label: Some("ink.wgsl"),
            source: ::wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let mut entries = vec![::wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: ::wgpu::ShaderStages::VERTEX,
            ty: ::wgpu::BindingType::Buffer {
                ty: ::wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: ::wgpu::BufferSize::new(16),
            },
            count: None,
        }];
        for binding in [1, 2, 3, 4, 5, 7, 8] {
            entries.push(::wgpu::BindGroupLayoutEntry {
                binding,
                visibility: ::wgpu::ShaderStages::FRAGMENT,
                ty: ::wgpu::BindingType::Texture {
                    sample_type: ::wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: ::wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
        entries.push(::wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: ::wgpu::ShaderStages::FRAGMENT,
            ty: ::wgpu::BindingType::Sampler(::wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let layout = device.create_bind_group_layout(&::wgpu::BindGroupLayoutDescriptor {
            label: Some("ink"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&::wgpu::PipelineLayoutDescriptor {
            label: Some("ink"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make_pipeline = |entry, blend, constants: &[(&str, f64)]| {
            device.create_render_pipeline(&::wgpu::RenderPipelineDescriptor {
                label: Some("ink"),
                layout: Some(&pipeline_layout),
                vertex: ::wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(::wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: ::wgpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    })],
                },
                primitive: ::wgpu::PrimitiveState {
                    topology: ::wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(::wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: ::wgpu::PipelineCompilationOptions {
                        constants,
                        ..Default::default()
                    },
                    targets: &[Some(::wgpu::ColorTargetState {
                        format: ::wgpu::TextureFormat::Rgba8Unorm,
                        blend,
                        write_mask: ::wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: cache.as_ref(),
            })
        };
        let pipeline = make_pipeline(
            "fs_main",
            Some(::wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            &[],
        );
        let replace_pipeline = make_pipeline("fs_main", None, &[]);
        let solid_pipeline = make_pipeline(
            "fs_flat_fill",
            Some(::wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            &[],
        );
        let programs = programs::CLASSES
            .iter()
            .map(|class| {
                make_pipeline(
                    "fs_main",
                    Some(::wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    &class.constants(),
                )
            })
            .collect();
        let mip_pipeline = mips::pipeline(&device, &shader, cache.as_ref());
        if let Some(e) = errors.pop().await {
            return Err(Error::Device(e.to_string()));
        }
        let shaders_ms = started.elapsed().as_secs_f64() * 1000.;
        if let (Some(cache), Some(path)) = (cache.as_ref(), path) {
            if let Some(bytes) = cache.get_data() {
                cache::save(&path, &bytes, data.as_deref());
            }
        }
        let sampler = device.create_sampler(&::wgpu::SamplerDescriptor {
            label: Some("ink"),
            mag_filter: ::wgpu::FilterMode::Linear,
            min_filter: ::wgpu::FilterMode::Linear,
            mipmap_filter: ::wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let repeat_sampler = device.create_sampler(&::wgpu::SamplerDescriptor {
            label: Some("ink pattern"),
            address_mode_u: ::wgpu::AddressMode::Repeat,
            address_mode_v: ::wgpu::AddressMode::Repeat,
            mag_filter: ::wgpu::FilterMode::Linear,
            min_filter: ::wgpu::FilterMode::Linear,
            mipmap_filter: ::wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let mut initial = Vec::new();
        for _ in 0..3 {
            initial.push(BufferSlot {
                buffer: instance_buffer(&device, &failures, 192)?,
                capacity: 192,
                used: 0,
                viewports: Vec::new(),
                passes: 0,
            });
        }
        let buffers = initial.try_into().ok().unwrap();
        let white_alpha = allocate_texture(
            &device,
            &failures,
            TextureDesc {
                width: 1,
                height: 1,
                format: Format::Alpha,
                mipmapped: false,
            },
        )?;
        let white_color = allocate_texture(&device, &failures, TextureDesc::rgba(1, 1))?;
        upload(&queue, &white_alpha, [0, 0], [1, 1], &[255]);
        upload(&queue, &white_color, [0, 0], [1, 1], &[255; 4]);
        Ok(Self {
            #[cfg(target_os = "macos")]
            instance: _instance,
            #[cfg(target_os = "macos")]
            adapter,
            #[cfg(target_os = "macos")]
            window: None,
            device,
            queue,
            pipeline,
            replace_pipeline,
            solid_pipeline,
            programs,
            mip_pipeline,
            #[cfg(test)]
            general_only: false,
            layout,
            sampler,
            repeat_sampler,
            buffers,
            next_buffer: 0,
            white_alpha,
            white_color,
            textures: HashMap::new(),
            next_texture: 1,
            submitted: Submission(0),
            flushed: Submission(0),
            batch: Vec::new(),
            #[cfg(test)]
            submits: 0,
            done: Arc::new(AtomicU64::new(0)),
            pending: BTreeMap::new(),
            retired_textures: Vec::new(),
            retired_buffers: Vec::new(),
            errors: failures,
            timing: None,
            info: Info {
                adapter: adapter_info.name,
                api: format!("wgpu {:?}", adapter_info.backend),
                device_ms,
                shaders_ms,
                cached: data.is_some(),
            },
        })
    }

    fn texture(&self, id: TextureId) -> Result<&Texture> {
        failure(&self.errors)?;
        self.textures
            .get(&id)
            .ok_or_else(|| Error::Invalid(format!("unknown texture {}", id.0)))
    }

    fn slot(&self, id: TextureId, format: Format) -> Result<&::wgpu::TextureView> {
        let texture = if id.0 == 0 {
            if format == Format::Alpha {
                &self.white_alpha
            } else {
                &self.white_color
            }
        } else {
            self.texture(id)?
        };
        if texture.desc.format != format {
            return Err(Error::Invalid("texture slot format".into()));
        }
        Ok(&texture.view)
    }

    fn bindings(&self, b: Bindings, uniform: &::wgpu::Buffer) -> Result<::wgpu::BindGroup> {
        let views = [
            self.slot(b.glyph, Format::Alpha)?,
            self.slot(b.color, Format::Rgba)?,
            self.slot(b.path, Format::Alpha)?,
            self.slot(b.ramp, Format::Rgba)?,
            self.slot(b.image, Format::Rgba)?,
        ];
        let mut entries = vec![::wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        for (i, view) in views.into_iter().enumerate() {
            entries.push(::wgpu::BindGroupEntry {
                binding: i as u32 + 1,
                resource: ::wgpu::BindingResource::TextureView(view),
            });
        }
        for (binding, id, format) in [(7, b.mask, Format::Alpha), (8, b.destination, Format::Rgba)]
        {
            entries.push(::wgpu::BindGroupEntry {
                binding,
                resource: ::wgpu::BindingResource::TextureView(if binding == 7 && id.0 != 0 {
                    &self.texture(id)?.view
                } else {
                    self.slot(id, format)?
                }),
            });
        }
        entries.push(::wgpu::BindGroupEntry {
            binding: 6,
            resource: ::wgpu::BindingResource::Sampler(if b.repeat {
                &self.repeat_sampler
            } else {
                &self.sampler
            }),
        });
        Ok(self.device.create_bind_group(&::wgpu::BindGroupDescriptor {
            label: Some("ink"),
            layout: &self.layout,
            entries: &entries,
        }))
    }

    /// Number a call and keep its `commands` for the next flush. A call that only
    /// wrote through the queue has none.
    ///
    /// The queue runs a write just before the commands of the next submit, so before
    /// every unflushed command, whichever was issued first:
    /// <https://docs.rs/wgpu/30.0.2/wgpu/struct.Queue.html#method.write_buffer>.
    /// A call therefore writes through the queue only to what no unflushed call
    /// uses: a pass to its own part of a slot, an upload to a texture whose last use
    /// is flushed.
    fn defer(
        &mut self,
        commands: impl IntoIterator<Item = ::wgpu::CommandBuffer>,
    ) -> Result<Submission> {
        failure(&self.errors)?;
        self.submitted.0 += 1;
        self.batch.extend(commands);
        Ok(self.submitted)
    }

    /// Submit the unflushed calls' commands in their order. The calls complete
    /// together, as the last of them.
    fn flush(&mut self) -> Result<()> {
        if self.flushed == self.submitted {
            return Ok(());
        }
        failure(&self.errors)?;
        let id = self.submitted;
        self.flushed = id;
        let commands = std::mem::take(&mut self.batch);
        let slot = &mut self.buffers[self.next_buffer];
        if slot.passes > 0 {
            (slot.passes, slot.used) = (0, 0);
            self.next_buffer = (self.next_buffer + 1) % self.buffers.len();
        }
        crate::counters::add(crate::counters::Counter::QueueSubmits, 1);
        #[cfg(test)]
        {
            self.submits += 1;
        }
        let done = self.done.clone();
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window {
            let queue = self.queue.clone();
            let receipt = window.thread.send(move || {
                let index = queue.submit(commands);
                queue.on_submitted_work_done(move || {
                    done.fetch_max(id.0, Ordering::Release);
                });
                Ok(index)
            })?;
            self.pending.insert(id.0, Pending::Present(receipt));
            return Ok(());
        }
        let index = self.queue.submit(commands);
        failure(&self.errors)?;
        self.pending.insert(id.0, Pending::Submitted(index));
        self.queue.on_submitted_work_done(move || {
            done.fetch_max(id.0, Ordering::Release);
        });
        Ok(())
    }

    fn write_buffer(&self, buffer: &::wgpu::Buffer, offset: u64, bytes: &[u8]) -> Result<()> {
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window {
            let (queue, buffer, bytes) = (self.queue.clone(), buffer.clone(), bytes.to_vec());
            window
                .thread
                .send(move || queue.write_buffer(&buffer, offset, &bytes))?;
            return Ok(());
        }
        self.queue.write_buffer(buffer, offset, bytes);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_pass(
        &self,
        encoder: &mut ::wgpu::CommandEncoder,
        target: &::wgpu::TextureView,
        buffer: ::wgpu::BufferSlice<'_>,
        instances: &[Instance],
        batches: &[Batch],
        groups: &[::wgpu::BindGroup],
        clear: Option<[f64; 4]>,
        timed: Option<u32>,
    ) {
        let load = match clear {
            Some([r, g, b, a]) => ::wgpu::LoadOp::Clear(::wgpu::Color { r, g, b, a }),
            None => ::wgpu::LoadOp::Load,
        };
        let attachments = [Some(::wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: ::wgpu::Operations {
                load,
                store: ::wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&::wgpu::RenderPassDescriptor {
            label: Some("ink"),
            color_attachments: &attachments,
            timestamp_writes: (timed.zip(self.timing.as_ref())).map(|(pass, t)| t.writes(pass)),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, buffer);
        for (batch, bindings) in batches.iter().zip(groups) {
            let s = batch.scissor;
            if s.width == 0 || s.height == 0 || batch.instances.is_empty() {
                continue;
            }
            pass.set_pipeline(if batch.replace {
                &self.replace_pipeline
            } else {
                &self.pipeline
            });
            pass.set_scissor_rect(s.x, s.y, s.width, s.height);
            pass.set_bind_group(0, bindings, &[]);
            let class = |i: &Instance| {
                #[cfg(test)]
                if self.general_only {
                    return None;
                }
                (!batch.replace).then(|| programs::class(i)).flatten()
            };
            let mut start = batch.instances.start;
            for run in instances[start as usize..batch.instances.end as usize]
                .chunk_by(|a, b| class(a) == class(b))
            {
                let selected = class(&run[0]);
                let pipeline = selected.map_or_else(
                    || {
                        if batch.replace {
                            &self.replace_pipeline
                        } else {
                            &self.pipeline
                        }
                    },
                    |index| &self.programs[index],
                );
                pass.set_pipeline(pipeline);
                let end = start + run.len() as u32;
                if selected.is_some()
                    && run[0].kind_brush == Kind::RoundedRect as u32
                    && run[0].flags == 0
                {
                    solid::draw(&mut pass, pipeline, &self.solid_pipeline, s, start, run);
                } else if selected.is_some()
                    && run[0].kind_brush == (Kind::Shadow as u32 | ((Brush::Solid as u32) << 16))
                {
                    solid::draw_shadow(&mut pass, s, start, run);
                } else {
                    pass.draw(0..4, start..end);
                }
                start = end;
            }
        }
    }

    /// Tight rows, with no GPU copy alignment padding. Alpha textures return
    /// one byte per pixel; RGBA textures return four premultiplied bytes.
    pub async fn readback_async(&mut self, id: TextureId, level: u32) -> Result<Vec<u8>> {
        let texture = self.texture(id)?;
        if level >= texture.desc.levels() {
            return Err(Error::Invalid("mip level".into()));
        }
        let width = (texture.desc.width >> level).max(1);
        let height = (texture.desc.height >> level).max(1);
        let row = width * texture.desc.format.channels();
        let padded = row.div_ceil(::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * ::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = checked(&self.device, &self.errors, || {
            self.device.create_buffer(&::wgpu::BufferDescriptor {
                label: Some("ink readback"),
                size: u64::from(padded) * u64::from(height),
                usage: ::wgpu::BufferUsages::COPY_DST | ::wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        })?;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            ::wgpu::TexelCopyTextureInfo {
                texture: &texture.raw,
                mip_level: level,
                origin: ::wgpu::Origin3d::ZERO,
                aspect: ::wgpu::TextureAspect::All,
            },
            ::wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: ::wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: None,
                },
            },
            extent([width, height]),
        );
        #[derive(Default)]
        struct Mapped {
            result: Option<std::result::Result<(), ::wgpu::BufferAsyncError>>,
            waker: Option<std::task::Waker>,
        }
        let state = Arc::new(Mutex::new(Mapped::default()));
        let callback = state.clone();
        // The worker may not have submitted this copy when the main thread
        // returns. Mapping belongs to that submission, after its copy.
        encoder.map_buffer_on_submit(&buffer, ::wgpu::MapMode::Read, .., move |result| {
            let waker = {
                let mut s = callback.lock().unwrap();
                s.result = Some(result);
                s.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        let submitted = self.defer([encoder.finish()])?;
        self.textures.get_mut(&id).unwrap().last = submitted;
        #[cfg(not(target_arch = "wasm32"))]
        self.wait(submitted)?;
        #[cfg(target_arch = "wasm32")]
        self.flush()?;
        std::future::poll_fn(|cx| {
            let mut s = state.lock().unwrap();
            match s.result.take() {
                Some(result) => std::task::Poll::Ready(result),
                None => {
                    s.waker = Some(cx.waker().clone());
                    std::task::Poll::Pending
                }
            }
        })
        .await
        .map_err(|e| Error::Device(e.to_string()))?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| Error::Device(e.to_string()))?;
        let mut pixels = vec![0; row as usize * height as usize];
        for (dst, src) in pixels
            .chunks_exact_mut(row as usize)
            .zip(mapped.chunks_exact(padded as usize))
        {
            dst.copy_from_slice(&src[..row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        failure(&self.errors)?;
        Ok(pixels)
    }
}

impl Device for Wgpu {
    type Buffer = Buffer;
    fn info(&self) -> &Info {
        &self.info
    }

    fn create_buffer(&self, bytes: u64) -> Result<Self::Buffer> {
        if bytes == 0 || bytes > self.device.limits().max_buffer_size {
            return Err(Error::Invalid("instance buffer size".into()));
        }
        instance_buffer(&self.device, &self.errors, bytes)
    }

    fn upload_buffer(
        &mut self,
        buffer: &Self::Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<Submission> {
        if !offset.is_multiple_of(4)
            || !data.len().is_multiple_of(4)
            || offset
                .checked_add(data.len() as u64)
                .is_none_or(|end| end > buffer.raw.size())
        {
            return Err(Error::Invalid(
                "instance buffer upload bounds or alignment".into(),
            ));
        }
        self.wait(Submission(buffer.last.load(Ordering::Acquire)))?;
        self.write_buffer(&buffer.raw, offset, data)?;
        let submission = self.defer([])?;
        buffer.last.store(submission.0, Ordering::Release);
        Ok(submission)
    }

    fn max_texture_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }
    fn create_texture(&mut self, desc: TextureDesc) -> Result<TextureId> {
        let limit = self.device.limits().max_texture_dimension_2d;
        if desc.width == 0 || desc.height == 0 || desc.width > limit || desc.height > limit {
            return Err(Error::Invalid("texture dimensions".into()));
        }
        if desc.mipmapped && desc.format == Format::Alpha {
            return Err(Error::Unsupported("mip chains are RGBA image textures"));
        }
        let id = TextureId(self.next_texture);
        self.next_texture += 1;
        self.textures
            .insert(id, allocate_texture(&self.device, &self.errors, desc)?);
        Ok(id)
    }

    fn upload_texture(
        &mut self,
        id: TextureId,
        origin: [u32; 2],
        size: [u32; 2],
        data: &[u8],
    ) -> Result<Submission> {
        let last = self.last_use(id)?;
        let desc = self.texture(id)?.desc;
        check_region(desc, origin, size)?;
        let bytes = u64::from(size[0]) * u64::from(size[1]) * u64::from(desc.format.channels());
        if data.len() as u64 != bytes {
            return Err(Error::Invalid("texture upload length".into()));
        }
        if last > self.flushed {
            // An unflushed call uses the texture, and a queue write would run
            // before it. A copy among the commands runs in its turn.
            return self.upload_atlas(&[super::TextureUpload {
                texture: id,
                origin,
                size,
                data: data.to_vec(),
            }]);
        }
        self.wait(last)?;
        let texture = self.texture(id)?;
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window {
            let (queue, raw, desc, data) = (
                self.queue.clone(),
                texture.raw.clone(),
                texture.desc,
                data.to_vec(),
            );
            window.thread.send(move || {
                upload_raw(&queue, &raw, desc, origin, size, &data);
            })?;
        } else {
            upload(&self.queue, texture, origin, size, data);
        }
        #[cfg(not(target_os = "macos"))]
        upload(&self.queue, texture, origin, size, data);
        let submission = self.defer([])?;
        self.textures.get_mut(&id).unwrap().last = submission;
        Ok(submission)
    }

    fn upload_textures(&mut self, uploads: &[super::TextureUpload]) -> Result<Submission> {
        self.upload_atlas(uploads)
    }
    fn last_use(&self, id: TextureId) -> Result<Submission> {
        Ok(self.texture(id)?.last)
    }

    fn orders_upload(&self, id: TextureId) -> Result<bool> {
        Ok(self.texture(id)?.last > self.flushed)
    }

    fn generate_mips(&mut self, id: TextureId) -> Result<Submission> {
        self.completed()?;
        let texture = self.texture(id)?;
        if texture.desc.format != Format::Rgba {
            return Err(Error::Unsupported("alpha mip chain"));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        mips::encode(&self.device, &self.mip_pipeline, &mut encoder, texture);
        let submission = self.defer([encoder.finish()])?;
        self.textures.get_mut(&id).unwrap().last = submission;
        Ok(submission)
    }

    fn resize_target(&mut self, id: TextureId, width: u32, height: u32) -> Result<TextureId> {
        let old = self.texture(id)?.desc;
        if old.format != Format::Rgba || old.mipmapped {
            return Err(Error::Invalid("resize requires a target".into()));
        }
        if old.width == width && old.height == height {
            return Ok(id);
        }
        let next = self.create_target(width, height)?;
        self.retire_texture(id)?;
        Ok(next)
    }

    fn copy_region(
        &mut self,
        source: TextureId,
        origin: [u32; 2],
        target: TextureId,
        dst: [u32; 2],
        size: [u32; 2],
    ) -> Result<Submission> {
        let from = self.texture(source)?;
        let to = self.texture(target)?;
        check_region(from.desc, origin, size)?;
        check_region(to.desc, dst, size)?;
        if source == target || from.desc.format != to.desc.format {
            return Err(Error::Invalid(
                "copy requires distinct textures of one format".into(),
            ));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(
            ::wgpu::TexelCopyTextureInfo {
                origin: point(origin),
                ..from.raw.as_image_copy()
            },
            ::wgpu::TexelCopyTextureInfo {
                origin: point(dst),
                ..to.raw.as_image_copy()
            },
            extent(size),
        );
        let submission = self.defer([encoder.finish()])?;
        for id in [source, target] {
            self.textures.get_mut(&id).unwrap().last = submission;
        }
        Ok(submission)
    }

    fn render(
        &mut self,
        frame: &Frame,
        target: TextureId,
        clear: Option<[f64; 4]>,
    ) -> Result<Submission> {
        self.completed()?;
        let desc = self.texture(target)?.desc;
        if desc.format != Format::Rgba || desc.mipmapped {
            return Err(Error::Invalid(
                "render target must be single-level RGBA".into(),
            ));
        }
        if frame
            .instances
            .iter()
            .any(|i| i.kind_brush & 65535 == Kind::Shadow as u32 && i.flags & flags::CLIP1 == 0)
        {
            return Err(Error::Invalid(
                "a shadow requires its border box in clip1".into(),
            ));
        }
        for batch in &frame.batches {
            if batch.instances.start > batch.instances.end
                || batch.instances.end as usize > frame.instances.len()
            {
                return Err(Error::Invalid("batch instance range".into()));
            }
            if batch.scissor.width != 0 && batch.scissor.height != 0 {
                check_region(
                    desc,
                    [batch.scissor.x, batch.scissor.y],
                    [batch.scissor.width, batch.scissor.height],
                )?;
            }
            let b = batch.bindings;
            if texture_ids(b).contains(&target) {
                return Err(Error::Invalid(
                    "a render target cannot sample itself".into(),
                ));
            }
        }
        // The unflushed passes share a slot. Each has its own viewport and its own
        // part of the instance buffer, so its queue writes reach no other pass.
        let slot = self.next_buffer;
        let pass = self.buffers[slot].passes;
        if pass == 0 {
            self.wait(Submission(
                self.buffers[slot].buffer.last.load(Ordering::Acquire),
            ))?;
        }
        let bytes: &[u8] = bytemuck::cast_slice(&frame.instances);
        let mut offset = 0;
        if !bytes.is_empty() {
            offset = self.buffers[slot].used;
            if offset + bytes.len() as u64 > self.buffers[slot].capacity {
                // The earlier passes draw from the buffer they were encoded with.
                let capacity = (offset + bytes.len() as u64).next_power_of_two();
                let buffer = self.create_buffer(capacity)?;
                let old = std::mem::replace(&mut self.buffers[slot].buffer, buffer);
                self.buffers[slot].capacity = capacity;
                self.retired_buffers.push((self.submitted, old.raw));
                offset = 0;
            }
            self.buffers[slot].used = offset + bytes.len() as u64;
            self.write_buffer(&self.buffers[slot].buffer.raw, offset, bytes)?;
        }
        if pass == self.buffers[slot].viewports.len() {
            let viewport = checked(&self.device, &self.errors, || {
                self.device.create_buffer(&::wgpu::BufferDescriptor {
                    label: Some("ink viewport"),
                    size: 16,
                    usage: ::wgpu::BufferUsages::UNIFORM | ::wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?;
            self.buffers[slot].viewports.push(viewport);
        }
        self.buffers[slot].passes += 1;
        let viewport = &self.buffers[slot].viewports[pass];
        self.write_buffer(
            viewport,
            0,
            bytemuck::cast_slice(&[desc.width as f32, desc.height as f32, 0., 0.]),
        )?;
        let groups = frame
            .batches
            .iter()
            .map(|b| self.bindings(b.bindings, viewport))
            .collect::<Result<Vec<_>>>()?;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let timed = self.timing.as_mut().and_then(timing::Timing::pass);
        self.encode_pass(
            &mut encoder,
            &self.texture(target)?.view,
            self.buffers[slot].buffer.raw.slice(offset..),
            &frame.instances,
            &frame.batches,
            &groups,
            clear,
            timed,
        );
        let submission = self.defer([encoder.finish()])?;
        self.buffers[slot]
            .buffer
            .last
            .store(submission.0, Ordering::Release);
        self.textures.get_mut(&target).unwrap().last = submission;
        for batch in &frame.batches {
            let b = batch.bindings;
            for id in texture_ids(b) {
                if id.0 != 0 {
                    self.textures.get_mut(&id).unwrap().last = submission;
                }
            }
        }
        Ok(submission)
    }

    fn readback(&mut self, texture: TextureId) -> Result<Vec<u8>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            block_on(self.readback_async(texture, 0))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = texture;
            Err(Error::Unsupported(
                "synchronous WebGPU readback; await readback_async",
            ))
        }
    }

    fn wait(&mut self, submission: Submission) -> Result<()> {
        failure(&self.errors)?;
        if submission > self.submitted {
            return Err(Error::Invalid("unknown submission".into()));
        }
        if submission > self.flushed {
            self.flush()?;
        }
        if submission.0 <= self.done.load(Ordering::Acquire) {
            return Ok(());
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(Error::Unsupported("blocking the WebGPU event loop"))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let polled = self.device.poll(::wgpu::PollType::Wait {
                // Its flush is the first whose last call is not before it.
                submission_index: (self.pending.range_mut(submission.0..).next())
                    .map(|(_, flush)| flush.index())
                    .transpose()?,
                timeout: Some(std::time::Duration::from_secs(30)),
            });
            if polled.is_err() {
                // A lost device takes a submit, refuses the wait for it, and
                // reports its loss to a poll that waits for nothing.
                let _ = self.device.poll(::wgpu::PollType::Poll);
            }
            failure(&self.errors)?;
            polled.map_err(|e| Error::Device(e.to_string()))?;
            self.completed()?;
            Ok(())
        }
    }

    fn completed(&mut self) -> Result<Submission> {
        failure(&self.errors)?;
        let polled = self.device.poll(::wgpu::PollType::Poll);
        failure(&self.errors)?;
        polled.map_err(|e| Error::Device(e.to_string()))?;
        let done = Submission(self.done.load(Ordering::Acquire));
        self.pending.retain(|id, _| *id > done.0);
        self.retired_textures.retain(|(last, _)| *last > done);
        self.retired_buffers.retain(|(last, _)| *last > done);
        Ok(done)
    }

    fn retire_texture(&mut self, texture: TextureId) -> Result<()> {
        let texture = self
            .textures
            .remove(&texture)
            .ok_or_else(|| Error::Invalid("retired texture".into()))?;
        self.retired_textures.push((texture.last, texture));
        self.completed()?;
        Ok(())
    }

    fn trim(&mut self) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        self.wait(self.submitted)?;
        self.completed()?;
        for slot in &mut self.buffers {
            slot.viewports.truncate(1);
            if slot.capacity > 192 {
                let old = std::mem::replace(
                    &mut slot.buffer,
                    instance_buffer(&self.device, &self.errors, 192)?,
                );
                slot.buffer
                    .last
                    .store(old.last.load(Ordering::Acquire), Ordering::Release);
                slot.capacity = 192;
                self.retired_buffers
                    .push((Submission(old.last.load(Ordering::Acquire)), old.raw));
            }
        }
        self.completed()?;
        Ok(())
    }

    fn begin_gpu_span(&mut self) -> Result<()> {
        if self.timing.is_none() {
            self.timing = Some(timing::Timing::new(&self.device, &self.queue)?);
        }
        self.timing.as_mut().unwrap().begin()
    }

    fn end_gpu_span(&mut self) -> Result<()> {
        // The span's time can arrive only once its passes are submitted.
        self.flush()?;
        let timing = self.timing.as_mut();
        let timing = timing.ok_or_else(|| Error::Invalid("no GPU span is open".into()))?;
        timing.end(self.submitted)
    }

    fn gpu_times(&mut self) -> Result<Vec<Option<GpuTime>>> {
        let done = self.completed()?;
        let Some(timing) = &mut self.timing else {
            return Ok(Vec::new());
        };
        let (times, commands) = timing.times(&self.device, done)?;
        if !commands.is_empty() {
            self.defer(commands)?;
            self.flush()?;
        }
        Ok(times)
    }
}

fn instance_buffer(
    device: &::wgpu::Device,
    failures: &Arc<Mutex<Option<Error>>>,
    size: u64,
) -> Result<Buffer> {
    let raw = checked(device, failures, || {
        device.create_buffer(&::wgpu::BufferDescriptor {
            label: Some("ink instances"),
            size,
            usage: ::wgpu::BufferUsages::VERTEX | ::wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    })?;
    Ok(Buffer {
        raw,
        last: Arc::new(AtomicU64::new(0)),
    })
}

fn allocate_texture(
    device: &::wgpu::Device,
    failures: &Arc<Mutex<Option<Error>>>,
    desc: TextureDesc,
) -> Result<Texture> {
    let raw = checked(device, failures, || {
        device.create_texture(&::wgpu::TextureDescriptor {
            label: Some("ink"),
            size: extent([desc.width, desc.height]),
            mip_level_count: desc.levels(),
            sample_count: 1,
            dimension: ::wgpu::TextureDimension::D2,
            format: if desc.format == Format::Alpha {
                ::wgpu::TextureFormat::R8Unorm
            } else {
                ::wgpu::TextureFormat::Rgba8Unorm
            },
            usage: ::wgpu::TextureUsages::TEXTURE_BINDING
                | ::wgpu::TextureUsages::COPY_DST
                | ::wgpu::TextureUsages::COPY_SRC
                | ::wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    })?;
    let view = raw.create_view(&Default::default());
    Ok(Texture {
        raw,
        view,
        desc,
        last: Submission(0),
    })
}

fn extent([width, height]: [u32; 2]) -> ::wgpu::Extent3d {
    ::wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}
fn point([x, y]: [u32; 2]) -> ::wgpu::Origin3d {
    ::wgpu::Origin3d { x, y, z: 0 }
}
fn upload(queue: &::wgpu::Queue, texture: &Texture, origin: [u32; 2], size: [u32; 2], data: &[u8]) {
    upload_raw(queue, &texture.raw, texture.desc, origin, size, data);
}
fn upload_raw(
    queue: &::wgpu::Queue,
    texture: &::wgpu::Texture,
    desc: TextureDesc,
    origin: [u32; 2],
    size: [u32; 2],
    data: &[u8],
) {
    queue.write_texture(
        ::wgpu::TexelCopyTextureInfo {
            origin: point(origin),
            ..texture.as_image_copy()
        },
        data,
        ::wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size[0] * desc.format.channels()),
            rows_per_image: None,
        },
        extent(size),
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct Wake(std::thread::Thread);
    impl std::task::Wake for Wake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(Wake(std::thread::current())));
    let mut context = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::park(),
        }
    }
}

fn checked<T>(
    device: &::wgpu::Device,
    failures: &Arc<Mutex<Option<Error>>>,
    make: impl FnOnce() -> T,
) -> Result<T> {
    failure(failures)?;
    let scopes = [
        ::wgpu::ErrorFilter::OutOfMemory,
        ::wgpu::ErrorFilter::Internal,
        ::wgpu::ErrorFilter::Validation,
    ]
    .map(|filter| device.push_error_scope(filter));
    let value = make();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut failure = None;
        for scope in scopes.into_iter().rev() {
            if let Some(error) = block_on(scope.pop()) {
                failure = Some(Error::Device(error.to_string()));
            }
        }
        if let Some(lost) = failures.lock().unwrap().clone() {
            return Err(lost);
        }
        if let Some(error) = failure {
            return Err(error);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        // WebGPU reports scopes asynchronously; completion/readback observes the latch.
        for scope in scopes.into_iter().rev() {
            let future = scope.pop();
            let failures = failures.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Some(error) = future.await {
                    failures
                        .lock()
                        .unwrap()
                        .get_or_insert_with(|| Error::Device(error.to_string()));
                }
            });
        }
    }
    Ok(value)
}

fn failure(failures: &Mutex<Option<Error>>) -> Result<()> {
    match failures.lock().unwrap().clone() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
