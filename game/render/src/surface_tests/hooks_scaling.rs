//! Regression tests for `FrameView::tier`, dynamic `Hooks::render_scale`,
//! `HookGpu::pipeline_cache`, and pipeline-cache work accounting.
use super::*;
use crate::{
    FrameView, GpuTier, HookGpu, HookWork, Hooks, Needs, PostInputs, RenderWorld, SceneCopy,
};
use exact_game::{AmbientOcclusion, Environment, Material, Quality};

#[derive(Default, exact_game::Args)]
struct TierArgs {
    /// 0 Auto, 1 Low, 2 Mid, 3 High.
    q: u32,
}

struct TierGame;
impl Game for TierGame {
    const ID: &'static str = "hooks-tier-scaling";
    type Args = TierArgs;
    fn quality(args: &TierArgs) -> Quality {
        match args.q {
            1 => Quality::Low,
            2 => Quality::Mid,
            3 => Quality::High,
            _ => Quality::Auto,
        }
    }
    fn setup(w: &mut World, _: &TierArgs) {
        w.insert_resource(Environment {
            background: Some([0.1, 0.2, 0.3].into()),
            fog: None,
            ..Default::default()
        });
        w.insert_resource(AmbientOcclusion::default());
        w.spawn((
            Transform::default(),
            Mesh::cube(1.5),
            Material::rgb(0.8, 0.3, 0.2),
        ));
        w.spawn((
            Transform::at(0., 0., 5.).looking_at(Vec3::ZERO, Vec3::Y),
            Camera::default(),
        ));
    }
    fn tick(_: &mut World, _: &Input, _: &TierArgs) {}
    fn paused(_: &TierArgs) -> bool {
        true
    }
}

#[derive(Default)]
struct StageTierRecorder {
    /// Tiers observed across [prepare, compute, opaque, background, surface, post].
    stages: [Option<GpuTier>; 6],
    scale: Option<f32>,
    next_scale: Option<Option<f32>>,
    pixels: (u32, u32),
    capacity: (u32, u32),
    needs: Needs,
    saw_cache: Option<bool>,
    work: Option<HookWork>,
    not_drawable: bool,
    fail_compute: bool,
    built_pipelines: bool,
}

impl StageTierRecorder {
    fn reset_stages(&mut self) {
        self.stages = [None; 6];
    }
}

impl Hooks for StageTierRecorder {
    fn prepare(
        &mut self,
        gpu: &HookGpu<'_>,
        view: &FrameView<'_>,
        _: &RenderWorld<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[0] = Some(view.rung);
        self.pixels = view.pixels;
        self.capacity = view.capacity;
        self.saw_cache = Some(gpu.pipeline_cache().is_some());
        if !self.built_pipelines {
            let shader = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("hook cache test shader"),
                source: wgpu::ShaderSource::Wgsl(
                    "@compute @workgroup_size(1) fn cs() {} \
                     @vertex fn vs() -> @builtin(position) vec4f { return vec4f(0.0, 0.0, 0.0, 1.0); } \
                     @fragment fn fs() -> @location(0) vec4f { return vec4f(1.0); }"
                        .into(),
                ),
            });
            let _compute = gpu
                .device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("hook cache compute"),
                    layout: None,
                    module: &shader,
                    entry_point: Some("cs"),
                    compilation_options: Default::default(),
                    cache: gpu.pipeline_cache(),
                });
            let _render = gpu
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("hook cache render"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: view.color_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: gpu.pipeline_cache(),
                });
            self.built_pipelines = true;
        }
        if let Some(next) = self.next_scale.take() {
            self.scale = next;
        }
        Ok(())
    }

    fn needs(&self) -> Needs {
        self.needs
    }

    fn drawable(&self) -> bool {
        !self.not_drawable
    }

    fn device_lost(&mut self) {
        self.stages = [None; 6];
        self.saw_cache = None;
        self.built_pipelines = false;
    }

    fn work(&self) -> Option<HookWork> {
        self.work
    }

    fn render_scale(&self) -> Option<f32> {
        self.scale
    }

    fn compute(
        &mut self,
        _: &mut wgpu::CommandEncoder,
        view: &FrameView<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[1] = Some(view.rung);
        if self.fail_compute {
            return Err(crate::RenderError::Scene("injected compute failure".into()));
        }
        Ok(())
    }

    fn opaque(
        &mut self,
        _: &mut wgpu::RenderPass<'_>,
        view: &FrameView<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[2] = Some(view.rung);
        Ok(())
    }

    fn background(
        &mut self,
        _: &mut wgpu::RenderPass<'_>,
        view: &FrameView<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[3] = Some(view.rung);
        Ok(())
    }

    fn surface(
        &mut self,
        _: &mut wgpu::RenderPass<'_>,
        _: &SceneCopy<'_>,
        view: &FrameView<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[4] = Some(view.rung);
        Ok(())
    }

    fn post(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &PostInputs<'_>,
        view: &FrameView<'_>,
    ) -> Result<(), crate::RenderError> {
        self.stages[5] = Some(view.rung);
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hook post clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: inputs.output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.2,
                        g: 0.4,
                        b: 0.6,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        Ok(())
    }
}

#[test]
fn frame_view_exposes_resolved_rung_across_stages_retier_look_and_default() {
    let Some(gpu) = gpu() else { return };

    // Auto follows thread tier across all six hook stages, and explicit Quality overrides it.
    for (q, device_tier, expected) in [
        (0, GpuTier::Low, GpuTier::Low),
        (0, GpuTier::Mid, GpuTier::Mid),
        (0, GpuTier::High, GpuTier::High),
        (1, GpuTier::High, GpuTier::Low),
        (3, GpuTier::Low, GpuTier::High),
    ] {
        exact_gpu::set_thread_tier(Some(device_tier));
        let mut s = WorldSurface::<TierGame, (), false, StageTierRecorder>::default();
        s.bind(&[Value::Number(q.into())], None).unwrap();
        exact_gpu::set_thread_tier(None);
        s.hooks.needs = Needs::SCENE_COPY | Needs::HDR_POST | Needs::FINAL_DEPTH;
        fixture::render(&gpu, &mut s, &frame(0.)).unwrap();
        assert!(s.error().is_none(), "{:?}", s.error());
        assert_eq!(
            s.render_hooks().stages,
            [Some(expected); 6],
            "q={q}, device_tier={device_tier:?}"
        );
    }

    // Retier updates FrameView::tier on live frames and look frames.
    exact_gpu::set_thread_tier(Some(GpuTier::High));
    let mut s = WorldSurface::<TierGame, (), false, StageTierRecorder>::default();
    s.bind(&[Value::Number(0.)], None).unwrap();
    fixture::render(&gpu, &mut s, &frame(0.)).unwrap();
    assert_eq!(s.render_hooks().stages[0], Some(GpuTier::High));

    exact_gpu::set_thread_tier(Some(GpuTier::Low));
    assert!(s.retier());
    exact_gpu::set_thread_tier(None);
    fixture::render(&gpu, &mut s, &frame(16.)).unwrap();
    assert_eq!(s.render_hooks().stages[0], Some(GpuTier::Low));

    s.hooks.reset_stages();
    let look: serde_json::Value = serde_json::from_str(
        &s.agent(r#"{"op":"screenshot","form":"look","width":64,"height":64}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(look["width"], 32);
    assert_eq!(s.render_hooks().stages[0], Some(GpuTier::Low));

    // Direct Renderer::encode_hooked without a rung defaults FrameView::tier to High.
    let mut renderer =
        crate::Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm);
    let world = World::new(60, 0);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("default tier check"),
        size: wgpu::Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&Default::default());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let mut hook = StageTierRecorder::default();
    renderer
        .encode_hooked(
            &mut encoder,
            &target,
            (32, 32),
            &crate::FrameInput::default(),
            &mut hook,
            Some(&world),
            crate::HookTime::default(),
            &Default::default(),
            None,
        )
        .unwrap();
    gpu.queue.submit([encoder.finish()]);
    renderer.submitted();
    assert_eq!(hook.stages[0], Some(GpuTier::High));
}

#[test]
fn dynamic_hook_render_scale_resizes_targets_wakes_resting_and_keeps_perf_honest() {
    let Some(gpu) = gpu() else { return };
    exact_gpu::set_thread_tier(Some(GpuTier::High));
    let mut s = WorldSurface::<TierGame, (), false, StageTierRecorder>::default();
    s.bind(&[Value::Number(0.)], None).unwrap();
    exact_gpu::set_thread_tier(None);
    s.hooks.needs = Needs::SCENE_COPY | Needs::HDR_POST | Needs::FINAL_DEPTH;

    let dpr = 2.0_f32;
    let render_scaled = |s: &mut WorldSurface<TierGame, (), false, StageTierRecorder>,
                         now_ms: f64| {
        let rs = exact_gpu::Surface::render_scale(s);
        let f = Frame {
            width: 100.,
            height: 100.,
            scale: dpr * rs,
            now_ms,
            seekable: true,
            period_ms: 0.,
            children_generation: 0,
            shader_generation: 0,
            headroom: 1.,
        };
        fixture::render(&gpu, s, &f).unwrap()
    };

    // Start at 0.5 (100x100 px -> 128x128 capacity), then scale up to 1.0 (200x200 px -> 256x256),
    // then shrink back to 0.5 (100x100 px, capacity stays 256x256), then 0.75 (150x150 px).
    for (i, (req, expected_scale, expected_px, expected_cap)) in [
        (Some(0.5), 0.5, (100, 100), (128, 128)),
        (Some(1.0), 1.0, (200, 200), (256, 256)),
        (Some(0.5), 0.5, (100, 100), (256, 256)),
        (Some(0.75), 0.75, (150, 150), (256, 256)),
        (Some(f32::NAN), 1.0, (200, 200), (256, 256)),
        (Some(0.0), 1.0, (200, 200), (256, 256)),
        (Some(-0.25), 1.0, (200, 200), (256, 256)),
        (Some(2.0), 1.0, (200, 200), (256, 256)),
        (None, 1.0, (200, 200), (256, 256)),
    ]
    .into_iter()
    .enumerate()
    {
        s.hooks.scale = req;
        assert_eq!(exact_gpu::Surface::render_scale(&s), expected_scale);
        let (pixels, wants) = render_scaled(&mut s, i as f64 * 16.);
        assert!(s.error().is_none(), "step {i}: {:?}", s.error());
        assert!(!wants, "step {i}: unchanged scale on paused world rests");
        assert_eq!((pixels.width, pixels.height), expected_px);
        assert_eq!(s.render_hooks().pixels, expected_px);
        assert_eq!(s.render_hooks().capacity, expected_cap);
        assert!(
            pixels.count(|p| p[2] > 50) > 0,
            "step {i}: post output drawn"
        );
        let state: serde_json::Value =
            serde_json::from_str(&s.agent(r#"{"op":"state"}"#).unwrap()).unwrap();
        assert_eq!(
            state["world"]["quality"]["scale"].as_f64(),
            Some(f64::from(expected_scale))
        );
    }

    // Look frame respects Hooks::render_scale.
    s.hooks.scale = Some(0.5);
    let look: serde_json::Value = serde_json::from_str(
        &s.agent(r#"{"op":"screenshot","form":"look","width":64,"height":64}"#)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(look["width"], 32);

    // Changing Hooks::render_scale inside prepare on a paused surface requests a follow-up frame
    // and records the rendered (pre-prepare) scale in performance snapshots.
    s.hooks.scale = Some(1.0);
    s.set_performance_reporting(true);
    s.hooks.next_scale = Some(Some(0.5));
    let (_, wants) = render_scaled(&mut s, 200.);
    assert!(wants, "scale change in prepare must schedule a redraw");
    assert_eq!(exact_gpu::Surface::render_scale(&s), 0.5);
    let perf: serde_json::Value = serde_json::from_str(&s.take_performance(200.).unwrap()).unwrap();
    assert_eq!(perf["renderScale"], 1.0);
    assert_eq!(perf["effectivePixelRatio"], 2.0);
    assert_eq!(perf["devicePixelRatio"], 2.0);

    // Next frame renders at 0.5, rests, and reports renderScale=0.5 with DPR still 2.0.
    let (pixels, wants) = render_scaled(&mut s, 216.);
    assert!(!wants, "settled at new scale");
    assert_eq!((pixels.width, pixels.height), (100, 100));
    let perf: serde_json::Value = serde_json::from_str(&s.take_performance(216.).unwrap()).unwrap();
    assert_eq!(perf["renderScale"], 0.5);
    assert_eq!(perf["effectivePixelRatio"], 1.0);
    assert_eq!(perf["devicePixelRatio"], 2.0);

    // Setting an invalid scale inside prepare leaves effective scale unchanged and does not wake.
    s.hooks.scale = Some(1.0);
    render_scaled(&mut s, 232.);
    s.hooks.next_scale = Some(Some(f32::NAN));
    let (_, wants) = render_scaled(&mut s, 248.);
    assert!(!wants, "invalid scale resolves to the same 1.0 and rests");

    // Live (unpaused) render_idle path: changing Hooks::render_scale in prepare wakes
    // a resting surface with draw_reason "hook-render-scale" and rests once drawn.
    struct LiveIdleGame;
    impl Game for LiveIdleGame {
        const ID: &'static str = "hooks-live-idle-scale";
        type Args = ();
        fn setup(w: &mut World, _: &()) {
            w.spawn((Transform::default(), Mesh::cube(1.0)));
            w.spawn((Transform::at(0., 0., 4.), Camera::default()));
        }
        fn tick(_: &mut World, _: &Input, _: &()) {}
        fn render_idle(_: &World, _: &()) -> bool {
            true
        }
    }
    let live_frame = |now_ms: f64, rs: f32| Frame {
        width: 100.,
        height: 100.,
        scale: dpr * rs,
        now_ms,
        seekable: false,
        period_ms: 16.,
        children_generation: 0,
        shader_generation: 0,
        headroom: 1.,
    };
    let mut live = WorldSurface::<LiveIdleGame, (), false, StageTierRecorder>::default();
    live.clock(false);
    live.bind(&[], None).unwrap();
    // Frame 0 primes the first idle tick; Frame 1 would normally rest, so changing
    // Hooks::render_scale inside Frame 1's prepare keeps it awake as "hook-render-scale".
    let rs = exact_gpu::Surface::render_scale(&live);
    let (_, wants) = fixture::render(&gpu, &mut live, &live_frame(0.0, rs)).unwrap();
    assert!(wants && !live.resting, "first live frame settles");

    live.hooks.next_scale = Some(Some(0.5));
    let rs = exact_gpu::Surface::render_scale(&live);
    let (_, wants) = fixture::render(&gpu, &mut live, &live_frame(16.0, rs)).unwrap();
    assert!(
        wants,
        "live hook render_scale change keeps idle canvas awake"
    );
    assert!(!live.resting && !live.still);
    let mut reasons = Vec::new();
    live.draw_reasons(true, &mut |r| reasons.push(r.to_owned()));
    assert_eq!(reasons, ["hook-render-scale"]);

    // Follow-up live frame renders at 0.5 and settles to rest.
    let rs = exact_gpu::Surface::render_scale(&live);
    assert_eq!(rs, 0.5);
    let (pixels, wants) = fixture::render(&gpu, &mut live, &live_frame(32.0, rs)).unwrap();
    assert_eq!((pixels.width, pixels.height), (100, 100));
    assert!(
        !wants && live.resting && live.still,
        "live canvas rests at new scale"
    );
}

#[test]
fn hook_gpu_exposes_pipeline_cache_and_accumulates_hook_pipeline_work() {
    let Some(gpu) = gpu() else { return };
    let mut s = WorldSurface::<TierGame, (), false, StageTierRecorder>::default();
    s.bind(&[Value::Number(0.)], None).unwrap();

    // Frame 1: no reported hook work yet.
    fixture::render(&gpu, &mut s, &frame(0.)).unwrap();
    assert!(s.error().is_none(), "{:?}", s.error());
    let has_cache = s
        .renderer_for_test()
        .unwrap()
        .pipelines
        .cache
        .handle
        .is_some();
    assert_eq!(s.render_hooks().saw_cache, Some(has_cache));
    if !gpu
        .device
        .features()
        .contains(wgpu::Features::PIPELINE_CACHE)
    {
        assert!(!has_cache);
    }
    let base = s
        .renderer_for_test()
        .unwrap()
        .residency_work()
        .pipeline_creations;
    assert_eq!(s.renderer_for_test().unwrap().pipeline_cache_work(), base);

    // Frame 2: hook reports 2 created pipelines -> cache work increases by 2, residency unchanged.
    s.hooks.work = Some(HookWork {
        pipelines: 2,
        ..Default::default()
    });
    fixture::render(&gpu, &mut s, &frame(16.)).unwrap();
    let r = s.renderer_for_test().unwrap();
    assert_eq!(r.residency_work().pipeline_creations, base);
    assert_eq!(r.pipeline_cache_work(), base + 2);

    // Frame 3: unchanged count does not double-count.
    fixture::render(&gpu, &mut s, &frame(32.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 2
    );

    // Frame 4: one more pipeline created on a non-drawable frame still increments cache work.
    s.hooks.not_drawable = true;
    s.hooks.work = Some(HookWork {
        pipelines: 3,
        ..Default::default()
    });
    fixture::render(&gpu, &mut s, &frame(48.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 3
    );

    // Frame 5: returning None never lowers cache work.
    s.hooks.not_drawable = false;
    s.hooks.work = None;
    fixture::render(&gpu, &mut s, &frame(64.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 3
    );

    // Frame 6-7: counter reset to 0 then 2 new pipelines never decreases and adds 2.
    s.hooks.work = Some(HookWork {
        pipelines: 0,
        ..Default::default()
    });
    fixture::render(&gpu, &mut s, &frame(80.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 3
    );

    s.hooks.work = Some(HookWork {
        pipelines: 2,
        ..Default::default()
    });
    fixture::render(&gpu, &mut s, &frame(96.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 5
    );

    // Frame 8: non-zero drop (2 -> 1, e.g. hot reload recreating 1 pipeline) adds 1.
    s.hooks.work = Some(HookWork {
        pipelines: 1,
        ..Default::default()
    });
    fixture::render(&gpu, &mut s, &frame(112.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 6
    );

    // Frame 9: HDR_POST alone builds no depth-resolve pipeline (even with AO retaining depth).
    s.hooks.needs = Needs::HDR_POST;
    fixture::render(&gpu, &mut s, &frame(128.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 6
    );

    // Frame 10: adding FINAL_DEPTH builds the depth-resolve pipeline and counts it.
    s.hooks.needs = Needs::HDR_POST | Needs::FINAL_DEPTH;
    fixture::render(&gpu, &mut s, &frame(144.)).unwrap();
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 7
    );

    // Frame 11: a hook pipeline created before a stage failure is still recorded.
    s.hooks.work = Some(HookWork {
        pipelines: 2,
        ..Default::default()
    });
    s.hooks.fail_compute = true;
    fixture::render(&gpu, &mut s, &frame(160.)).unwrap();
    assert!(s.error().is_some());
    assert_eq!(
        s.renderer_for_test().unwrap().pipeline_cache_work(),
        base + 8
    );
}

#[test]
fn custom_material_pipelines_increment_pipeline_cache_work_without_hook_work() {
    struct MatGame;
    impl Game for MatGame {
        const ID: &'static str = "custom-mat-cache-work";
        type Args = ();
        fn setup(w: &mut World, _: &()) {
            let mesh = w
                .generated(
                    "panel.model",
                    exact_game::asset::MeshData {
                        positions: vec![-0.5, -0.5, 0., 0.5, -0.5, 0., 0.5, 0.5, 0.],
                        normals: [0., 0., 1.].repeat(3),
                        uvs: vec![0.; 6],
                        indices: vec![0, 1, 2],
                        bounds: [-0.5, -0.5, 0., 0.5, 0.5, 0.],
                        ..Default::default()
                    },
                )
                .unwrap();
            w.spawn((Transform::default(), mesh));
            w.spawn((Transform::at(0., 0., 4.), Camera::default()));
        }
        fn tick(_: &mut World, _: &Input, _: &()) {}
        fn paused(_: &()) -> bool {
            true
        }
    }

    #[derive(Default)]
    struct MatHooks(Vec<crate::hooks::CustomMaterial>);
    impl Hooks for MatHooks {
        fn prepare(
            &mut self,
            gpu: &HookGpu<'_>,
            _: &FrameView<'_>,
            _: &RenderWorld<'_>,
        ) -> Result<(), crate::RenderError> {
            if !self.0.is_empty() {
                return Ok(());
            }
            let Some(mats) = gpu.materials.as_ref() else {
                return Ok(());
            };
            let Some(material) = mats.material("panel.model", 0) else {
                return Ok(());
            };
            let forward = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("mat cache forward"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n@vertex fn vs(@location(0) p:vec3f,@location(1) n:vec3f,@builtin(instance_index) i:u32)->Varying {{ return instance_transform(p,n,i,vec4f(1.0)); }}\n@fragment fn fs()->@location(0) vec4f {{ return vec4f(0.0,1.0,0.0,1.0); }}",
                        crate::hooks::MATERIAL_WGSL
                    )
                    .into(),
                ),
            });
            let shadow = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("mat cache shadow"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n@group(1) @binding(0) var<uniform> light:mat4x4f;\n@vertex fn vs(@location(0) p:vec3f,@location(1) n:vec3f,@builtin(instance_index) i:u32)->@builtin(position) vec4f {{ let v=instance_transform(p,n,i,vec4f(1.0)); return light*vec4f(v.world,1.0); }}",
                        crate::hooks::MATERIAL_WGSL
                    )
                    .into(),
                ),
            });
            let layout = gpu
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: None,
                    entries: &[],
                });
            self.0.push(crate::hooks::CustomMaterial {
                material,
                forward: mats.pipeline(&forward, &layout, "vs", Some("fs"), false),
                shadow: mats.pipeline(&shadow, &layout, "vs", None, true),
                resources: gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &[],
                }),
            });
            Ok(())
        }
        fn materials(&self) -> &[crate::hooks::CustomMaterial] {
            &self.0
        }
    }

    let Some(gpu) = gpu() else { return };
    let mut s = WorldSurface::<MatGame, crate::ModelExecutor, true, MatHooks>::default();
    s.device_ready(wgpu::Features::empty(), wgpu::Limits::downlevel_defaults());
    s.bind(&[], None).unwrap();
    fixture::render(&gpu, &mut s, &frame(0.)).unwrap();
    assert!(s.error().is_none(), "{:?}", s.error());
    let r = s.renderer_for_test().unwrap();
    assert_eq!(
        r.custom_material_pipelines
            .load(std::sync::atomic::Ordering::Relaxed),
        2
    );
    assert!(
        r.pipeline_cache_work() >= r.residency_work().pipeline_creations + 2,
        "custom material pipelines contribute to cache save work"
    );
}
