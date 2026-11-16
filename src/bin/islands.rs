//! Islands (Rust port) - base game: window, world streaming, third-person player.
use glam::{Mat4, Vec3};
use islands::assets::Assets;
use islands::biomes::BiomeDatabase;
use islands::mapgen::MapGenConfig;
use islands::mesher::{mesh_chunk, Vertex};
use islands::player::{Player, FIXED_DT, MOVE_SPEED};
use islands::store::World;
use islands::daynight::ClockRole;
use islands::sky::SkyState;
use islands::text;
use islands::flora::{explain_candidate, load_all_protos, trees_for_chunk, FloraProto};
use islands::chat::{Chat, ChatEnv, Effect};
use islands::chat_view;
use islands::grass::{instances_for_chunk, load_grass_protos, GRASS_ATLAS_PNG, GRASS_RADIUS, INSTANCE_FLOATS};
use islands::chunk::{DEPTH, WIDTH};
use islands::structures::{structures_for_chunk, Occupancy};
use islands::tree_visual::{instance_batches, load_all_visuals, LocalMesh, MatKind, TreeBatch};
use islands::animator::{quadrant_from_yaw, Animator, Facing};
use islands::weather::NetRole;
use islands::world::WorldGenConfig;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

const BIOMES_JSON: &str = include_str!("../../data/biomes.json");
const MAPGEN_JSON: &str = include_str!("../../data/mapgen.json");
const WORLDGEN_JSON: &str = include_str!("../../data/worldgen.json");
const ATLAS_PNG: &[u8] = include_bytes!("../../data/blocks_atlas.png");
/// PlayerController.runSpeed of the Unity project (Velocity = speed / RUN_SPEED).
const RUN_SPEED: f32 = 5.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    fog: [f32; 4],
    sun_dir: [f32; 4],
    /// x = time (s), yz = viewport size (px), w = dither on
    misc: [f32; 4],
}

struct GpuChunk {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    index_count: u32,
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    globals_buf: wgpu::Buffer,
    depth: wgpu::TextureView,
    sprite: SpriteGpu,
    char_atlas: Option<AtlasGpu>,
    overlay: Option<OverlayGpu>,
    tree: Option<TreeGfx>,
    grass: Option<GrassGfx>,
    chat: Option<ChatGfx>,
}

/// Screen-space HUD text: one pre-rasterised texture drawn as a quad in the top-left corner.
struct OverlayGpu {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    vb: wgpu::Buffer,
    tex_w: u32,
    tex_h: u32,
}

/// Text shown in the HUD (Russian first, English second). Kept short so it fits a 1280-px window.
const HUD_LINES: &[&str] = &[
    "Islands - Rust Edition v0.2.1",
    "Оригинал: Islands 0.5.4 Alpha (Unity)",
    "WASD - ходьба   Space - прыжок   Esc - выход",
    "ЛКМ / ПКМ - камера   Колесо - приближение",
];
const HUD_PIXEL_SIZE: f32 = 16.0;
const HUD_SCALE: f32 = 2.0;
const HUD_MARGIN: f32 = 16.0;

const CHAT_MAX_FLORA_LINES: usize = 40;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SVert {
    pivot: [f32; 3],
    off: [f32; 2],
    texel: [f32; 2],
    light: f32,
}

struct SpriteGpu {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
}

struct AtlasGpu {
    bind_group: wgpu::BindGroup,
    png: String,
}

struct Request {
    cx: i32,
    cz: i32,
}

struct Built {
    cx: i32,
    cz: i32,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    trees: Vec<TreeBatch>,
    /// grass instances, `INSTANCE_FLOATS` floats each
    grass: Vec<f32>,
}

/// Grass instances of one chunk uploaded to the GPU.
struct GrassGpuChunk {
    vb: wgpu::Buffer,
    count: u32,
}

/// Grass pipeline, the atlas bind group and the quad that every grass instance is drawn with.
struct GrassGfx {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    quad_vb: wgpu::Buffer,
    quad_ib: wgpu::Buffer,
}

/// Tree batch uploaded to the GPU for one chunk.
struct TreeGpuBatch {
    texture: String,
    kind: MatKind,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    count: u32,
}

/// Billboard pipelines (TreeMat and DefBillboardMat) and one bind group per texture.
struct TreeGfx {
    tree_pipe: wgpu::RenderPipeline,
    struct_pipe: wgpu::RenderPipeline,
    binds: HashMap<String, wgpu::BindGroup>,
}

struct App {
    gfx: Option<Gfx>,
    world: Arc<World>,
    player: Player,
    chunks: HashMap<(i32, i32), GpuChunk>,
    tree_chunks: HashMap<(i32, i32), Vec<TreeGpuBatch>>,
    grass_chunks: HashMap<(i32, i32), GrassGpuChunk>,
    pending: HashSet<(i32, i32)>,
    req_tx: Sender<Request>,
    built_rx: Receiver<Built>,
    keys: HashSet<KeyCode>,
    yaw: f32,
    pitch: f32,
    radius: f32,
    dragging: bool,
    last_cursor: Option<(f64, f64)>,
    accum: f32,
    last_frame: Instant,
    fps_timer: Instant,
    frames: u32,
    draw_dist: i32,
    vsync: bool,
    jump_pressed: bool,
    last_stream_chunk: (i32, i32),
    start: Instant,
    player_buf: Option<GpuChunk>,
    assets: Option<Assets>,
    facing: f32,
    /// `>rust` chat: log, input line, history (T opens, Enter sends, Esc closes).
    chat: Chat,
    flora_protos: Vec<FloraProto>,
    /// Animator of the character (Sprite.controller) and its facing (PlayerSpriteManager).
    anim: Option<Animator>,
    face: Facing,
    anim_time: f32,
    autoquit: Option<f32>,
    total_frames: u64,
    quit: bool,
    min_fps: f32,
    /// Day/night clock, sky colours, fog (`sky.rs`); advanced once per frame.
    sky: SkyState,
    /// xorshift state for the weather `roll` callback.
    weather_rng: u32,
}

fn arg_value(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn has_flag(name: &str) -> bool {
    std::env::args().any(|x| x == name)
}

impl App {
    fn new() -> Self {
        let db: BiomeDatabase = serde_json::from_str(BIOMES_JSON).expect("biomes");
        let mg: MapGenConfig = serde_json::from_str(MAPGEN_JSON).expect("mapgen");
        let wg: WorldGenConfig = serde_json::from_str(WORLDGEN_JSON).expect("worldgen");
        let seed: i32 = arg_value("--seed").and_then(|s| s.parse().ok()).unwrap_or_else(|| {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
            (t as u32 & 0x7FFF_FFFF) as i32
        });
        let t = Instant::now();
        let world = Arc::new(World::new(seed, &db, &mg, &wg));
        println!("world seed {seed}: {} islands in {:.1} ms", world.island_count(), t.elapsed().as_secs_f64() * 1000.0);

        // spawn on top of the central island
        let (sx, sz) = arg_value("--spawn").and_then(|s| { let mut it = s.split(","); Some((it.next()?.trim().parse::<i32>().ok()?, it.next()?.trim().parse::<i32>().ok()?)) }).unwrap_or((0, 0));
        let sy = world.surface_y(sx, sz).unwrap_or(64);
        let player = Player::new([sx as f32 + 0.5, sy as f32 + 1.0, sz as f32 + 0.5]);

        // worker threads
        let (req_tx, req_rx) = channel::<Request>();
        let (built_tx, built_rx) = channel::<Built>();
        let visuals = Arc::new(load_all_visuals());
        let protos = Arc::new(load_all_protos(include_str!("../../data/flora_protos.json")));
        let grass_protos = Arc::new(load_grass_protos(include_str!("../../data/flora_protos.json"), include_str!("../../data/grass_protos.json")));
        let req_rx = Arc::new(Mutex::new(req_rx));
        let workers = std::thread::available_parallelism().map(|n| n.get().saturating_sub(1).max(1)).unwrap_or(2);
        for _ in 0..workers {
            let rx = req_rx.clone();
            let tx = built_tx.clone();
            let w = world.clone();
            let vis = visuals.clone();
            let pro = protos.clone();
            let gpro = grass_protos.clone();
            std::thread::spawn(move || loop {
                let r = { rx.lock().unwrap().recv() };
                let r = match r { Ok(r) => r, Err(_) => break };
                let (vertices, indices) = match w.chunk(r.cx, r.cz) {
                    Some(c) => {
                        let m = mesh_chunk(&c.types, r.cx, r.cz, |x, y, z| w.block(x, y, z));
                        (m.vertices, m.indices)
                    }
                    None => (Vec::new(), Vec::new()),
                };
                let trees = tree_batches_for(&w, &pro, &vis, r.cx, r.cz);
                let grass = instances_for_chunk(&w, &gpro, r.cx, r.cz, w.seed);
                if tx.send(Built { cx: r.cx, cz: r.cz, vertices, indices, trees, grass }).is_err() {
                    break;
                }
            });
        }

        App {
            gfx: None,
            world,
            player,
            chunks: HashMap::new(),
            tree_chunks: HashMap::new(),
            grass_chunks: HashMap::new(),
            pending: HashSet::new(),
            req_tx,
            built_rx,
            keys: if has_flag("--autowalk") { [KeyCode::KeyW].into_iter().collect() } else { HashSet::new() },
            yaw: 0.0,
            pitch: 16.7_f32.to_radians(),
            radius: (10.0f32 * 10.0 + 30.0 * 30.0).sqrt(),
            dragging: false,
            last_cursor: None,
            accum: 0.0,
            last_frame: Instant::now(),
            fps_timer: Instant::now(),
            frames: 0,
            draw_dist: arg_value("--draw").and_then(|s| s.parse().ok()).unwrap_or(8),
            vsync: !has_flag("--novsync"),
            jump_pressed: false,
            last_stream_chunk: (i32::MIN, i32::MIN),
            start: Instant::now(),
            player_buf: None,
            assets: Assets::locate().and_then(|d| Assets::load(&d)),
            facing: 0.0,
            chat: Chat::new(),
            flora_protos: load_all_protos(include_str!("../../data/flora_protos.json")),
            anim: None,
            face: Facing::new(),
            anim_time: 0.0,
            autoquit: arg_value("--autoquit").and_then(|s| s.parse().ok()),
            total_frames: 0,
            quit: false,
            min_fps: f32::MAX,
            sky: SkyState::scene_default(NetRole::OFFLINE),
            weather_rng: 0x2545_F491,
        }
    }

    fn init_gfx(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("Islands (Rust)")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .expect("adapter");
        println!("GPU: {:?}", adapter.get_info().name);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let present_mode = if self.vsync { wgpu::PresentMode::Fifo } else if caps.present_modes.contains(&wgpu::PresentMode::Immediate) { wgpu::PresentMode::Immediate } else { wgpu::PresentMode::Mailbox };
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        config.format = format;
        config.present_mode = present_mode;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&device, &config);

        let (pipeline, bind_group, globals_buf) = create_pipeline_resources(&device, &queue, format);
        let depth = make_depth(&device, config.width, config.height);
        let sprite = create_sprite_pipeline(&device, format);
        let char_atlas = self.assets.as_ref().and_then(|a| load_atlas(&device, &queue, &sprite, &globals_buf, a, "Art_Sprites_Player_CharFullSprite.png"));

        let overlay = build_overlay(&device, &queue, format);
        let tree = build_tree_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let grass = build_grass_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let chat = build_chat_gfx(&device, format);
        self.gfx = Some(Gfx { window, surface, device, queue, config, pipeline, bind_group, globals_buf, depth, sprite, char_atlas, overlay, tree, grass, chat: Some(chat) });
    }

    fn stream_chunks(&mut self) {
        let pcx = (self.player.pos[0].floor() as i32).div_euclid(16);
        let pcz = (self.player.pos[2].floor() as i32).div_euclid(16);
        if (pcx, pcz) != self.last_stream_chunk {
            self.last_stream_chunk = (pcx, pcz);
            let r = self.draw_dist;
            // request nearest first
            let mut wanted: Vec<(i32, i32, i32)> = Vec::new();
            for dz in -r..=r {
                for dx in -r..=r {
                    let d2 = dx * dx + dz * dz;
                    if d2 > r * r {
                        continue;
                    }
                    let key = (pcx + dx, pcz + dz);
                    if self.chunks.contains_key(&key) || self.pending.contains(&key) {
                        continue;
                    }
                    wanted.push((d2, key.0, key.1));
                }
            }
            wanted.sort();
            for (_, cx, cz) in wanted {
                self.pending.insert((cx, cz));
                let _ = self.req_tx.send(Request { cx, cz });
            }
            // unload far chunks
            let keep = r + 2;
            self.chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);
            self.tree_chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);
            self.grass_chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);
            self.world.forget_far(pcx, pcz, keep + 2);
        }
    }

    fn upload_built(&mut self) {
        let gfx = match &self.gfx { Some(g) => g, None => return };
        let mut n = 0;
        while let Ok(b) = self.built_rx.try_recv() {
            self.pending.remove(&(b.cx, b.cz));
            let mut tb = Vec::new();
            for t in &b.trees {
                if t.idx.is_empty() {
                    continue;
                }
                let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.verts), usage: wgpu::BufferUsages::VERTEX });
                let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.idx), usage: wgpu::BufferUsages::INDEX });
                tb.push(TreeGpuBatch { texture: t.texture.clone(), kind: t.kind, vb, ib, count: t.idx.len() as u32 });
            }
            self.tree_chunks.insert((b.cx, b.cz), tb);
            if b.grass.is_empty() {
                self.grass_chunks.remove(&(b.cx, b.cz));
            } else {
                let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("grass chunk"), contents: bytemuck::cast_slice(&b.grass), usage: wgpu::BufferUsages::VERTEX });
                self.grass_chunks.insert((b.cx, b.cz), GrassGpuChunk { vb, count: (b.grass.len() / INSTANCE_FLOATS) as u32 });
            }
            if !b.indices.is_empty() {
                let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&b.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: None,
                    contents: bytemuck::cast_slice(&b.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                self.chunks.insert((b.cx, b.cz), GpuChunk { vb, ib, index_count: b.indices.len() as u32 });
            } else {
                // empty chunk marker so it is not requested again
                self.chunks.remove(&(b.cx, b.cz));
            }
            n += 1;
            if n >= 16 { break; }
        }
    }

    fn physics(&mut self, dt: f32) {
        self.chat.tick(dt);
        self.accum += dt.min(0.1);
        let fwd = (self.keys.contains(&KeyCode::KeyW) as i32 - self.keys.contains(&KeyCode::KeyS) as i32) as f32;
        let right = (self.keys.contains(&KeyCode::KeyD) as i32 - self.keys.contains(&KeyCode::KeyA) as i32) as f32;
        let (sy, cy) = self.yaw.sin_cos();
        let mut wish = [fwd * sy + right * cy, fwd * cy - right * sy];
        let len = (wish[0] * wish[0] + wish[1] * wish[1]).sqrt();
        if len > 1.0 { wish[0] /= len; wish[1] /= len; }
        wish = [wish[0] * MOVE_SPEED, wish[1] * MOVE_SPEED];
        let jump = self.keys.contains(&KeyCode::Space) || self.jump_pressed;
        let jumped = jump && self.player.grounded;
        while self.accum >= FIXED_DT {
            self.accum -= FIXED_DT;
            self.player.step(&self.world, wish, jump);
        }
        self.jump_pressed = false;
        if wish[0] != 0.0 || wish[1] != 0.0 {
            self.facing = wish[0].atan2(wish[1]);
        }
        self.anim_time += dt;
        if self.anim.is_none() {
            self.anim = self.assets.as_ref().map(Animator::new);
        }
        if let Some(anim) = self.anim.as_mut() {
            // PlayerSpriteManager: SetVelocity, SetWorldMoveDir, ForceSetFall and the jump pulse
            let hv = [self.player.vel[0], self.player.vel[2]];
            let speed = (hv[0] * hv[0] + hv[1] * hv[1]).sqrt();
            anim.set("Velocity", (speed / RUN_SPEED).clamp(0.0, 1.0));
            anim.set("isWalk", if speed > 0.05 { 1.0 } else { 0.0 });
            self.face.update(hv, quadrant_from_yaw(self.yaw));
            anim.set("Side", self.face.visual as f32 / 4.0);
            anim.set("isFall", if self.player.grounded { 0.0 } else { 1.0 });
            if jumped { anim.set("isJump", 1.0); }
            anim.update(dt);
            anim.set("isJump", 0.0);
        }
        if self.player.pos[1] < -50.0 {
            // fell off the world: back to the spawn island
            let sy = self.world.surface_y(0, 0).unwrap_or(64);
            self.player = Player::new([0.5, sy as f32 + 1.0, 0.5]);
        }
    }

    fn render(&mut self) {
        let (w, h) = match &self.gfx { Some(g) => (g.config.width, g.config.height), None => return };
        if w == 0 || h == 0 { return; }
        self.prepare_chat(w, h);

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.physics(dt);
        self.stream_chunks();
        self.upload_built();

        // day/night + sky (offline clock, no weather roll sources beyond a xorshift)
        let mut rs = self.weather_rng;
        let mut roll = move || {
            rs ^= rs << 13;
            rs ^= rs >> 17;
            rs ^= rs << 5;
            rs as f32 / u32::MAX as f32
        };
        self.sky.update(dt, dt, ClockRole::Authoritative, None, self.player.pos, &mut roll);
        self.weather_rng = rs;
        let sky = self.sky.frame();
        // ambient term of the shader: 0.15 at night, ~0.5 at full sun
        let ambient = (sky.ambient_intensity * 0.3).clamp(0.15, 0.6);

        // camera (left-handed like Unity)
        let target = Vec3::new(self.player.pos[0], self.player.pos[1] + 1.0, self.player.pos[2]);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let fwd = Vec3::new(sy, 0.0, cy);
        let cam = target - fwd * (cp * self.radius) + Vec3::new(0.0, sp * self.radius, 0.0);
        let view = glam::camera::lh::view::look_at_mat4(cam, target, Vec3::Y);
        let proj = glam::camera::lh::proj::directx::perspective(45.0_f32.to_radians(), w as f32 / h as f32, 0.3, 1000.0);
        let vp = proj * view;

        // player marker
        self.update_player_marker();
        let sprite_vb = self.build_player_sprite();

        let gfx = self.gfx.as_ref().unwrap();
        let globals = Globals {
            view_proj: vp.to_cols_array_2d(),
            cam_pos: [cam.x, cam.y, cam.z, 1.0],
            fog: [sky.fog_color[0], sky.fog_color[1], sky.fog_color[2], sky.fog_density],
            sun_dir: [sky.sun_dir[0], sky.sun_dir[1], sky.sun_dir[2], ambient],
            misc: [self.anim_time, w as f32, h as f32, 1.0],
        };
        gfx.queue.write_buffer(&gfx.globals_buf, 0, bytemuck::bytes_of(&globals));
        if let Some(ov) = &gfx.overlay {
            gfx.queue.write_buffer(&ov.vb, 0, bytemuck::cast_slice(&overlay_quad(w, h, ov.tex_w, ov.tex_h)));
        }

        let frame = match gfx.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                gfx.surface.configure(&gfx.device, &gfx.config);
                return;
            }
        };
        let view_tex = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut enc = gfx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_tex,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: sky.sky_color[0].clamp(0.0, 1.0) as f64,
                            g: sky.sky_color[1].clamp(0.0, 1.0) as f64,
                            b: sky.sky_color[2].clamp(0.0, 1.0) as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gfx.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gfx.pipeline);
            pass.set_bind_group(0, &gfx.bind_group, &[]);
            for c in self.chunks.values() {
                pass.set_vertex_buffer(0, c.vb.slice(..));
                pass.set_index_buffer(c.ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..c.index_count, 0, 0..1);
            }
            if let Some(tg) = &gfx.tree {
                for batches in self.tree_chunks.values() {
                    for b in batches {
                        if let Some(bg) = tg.binds.get(&b.texture) {
                            pass.set_pipeline(match b.kind {
                                MatKind::Tree => &tg.tree_pipe,
                                MatKind::Billboard => &tg.struct_pipe,
                            });
                            pass.set_bind_group(0, bg, &[]);
                            pass.set_vertex_buffer(0, b.vb.slice(..));
                            pass.set_index_buffer(b.ib.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..b.count, 0, 0..1);
                        }
                    }
                }
            }
            if let Some(gg) = &gfx.grass {
                pass.set_pipeline(&gg.pipe);
                pass.set_bind_group(0, &gg.bind, &[]);
                pass.set_vertex_buffer(0, gg.quad_vb.slice(..));
                pass.set_index_buffer(gg.quad_ib.slice(..), wgpu::IndexFormat::Uint32);
                let (px, pz) = (self.player.pos[0], self.player.pos[2]);
                let r2 = GRASS_RADIUS * GRASS_RADIUS;
                for (&(cx, cz), c) in &self.grass_chunks {
                    // GrassGPUManager: chunk centre within the view distance of the player
                    let dx = (cx as f32 + 0.5) * WIDTH as f32 - px;
                    let dz = (cz as f32 + 0.5) * DEPTH as f32 - pz;
                    if dx * dx + dz * dz > r2 {
                        continue;
                    }
                    pass.set_vertex_buffer(1, c.vb.slice(..));
                    pass.draw_indexed(0..6, 0, 0..c.count);
                }
            }
            if let (Some(sv), Some(at)) = (&sprite_vb, &gfx.char_atlas) {
                pass.set_pipeline(&gfx.sprite.pipeline);
                pass.set_bind_group(0, &at.bind_group, &[]);
                pass.set_vertex_buffer(0, sv.slice(..));
                pass.draw(0..6, 0..1);
            } else if let Some(p) = &self.player_buf {
                pass.set_vertex_buffer(0, p.vb.slice(..));
                pass.set_index_buffer(p.ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..p.index_count, 0, 0..1);
            }
            if let Some(ov) = &gfx.overlay {
                pass.set_pipeline(&ov.pipeline);
                pass.set_bind_group(0, &ov.bind_group, &[]);
                pass.set_vertex_buffer(0, ov.vb.slice(..));
                pass.draw(0..6, 0..1);
            }
            if let Some(cg) = &gfx.chat {
                if let Some(bg) = &cg.bind_group {
                    pass.set_pipeline(&cg.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, cg.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
        }
        gfx.queue.submit(Some(enc.finish()));
        gfx.window.pre_present_notify();
        gfx.queue.present(frame);

        self.frames += 1;
        self.total_frames += 1;
        if let Some(limit) = self.autoquit {
            if self.start.elapsed().as_secs_f32() >= limit {
                let secs = self.start.elapsed().as_secs_f32();
                println!("autoquit after {:.1}s: {} frames, avg {:.0} FPS, min 0.5s-window {:.0} FPS, chunks {} (+{} pending), tree batches {} ({} indices), player pos {:.1} {:.1} {:.1}, grounded={}",
                    secs, self.total_frames, self.total_frames as f32 / secs, self.min_fps, self.chunks.len(), self.pending.len(), self.tree_chunks.values().map(|v| v.len()).sum::<usize>(), self.tree_chunks.values().flat_map(|v| v.iter()).map(|b| b.count as usize).sum::<usize>(),
                    self.player.pos[0], self.player.pos[1], self.player.pos[2], self.player.grounded);
                self.quit = true;
            }
        }
        if self.fps_timer.elapsed().as_secs_f32() >= 0.5 {
            let fps = self.frames as f32 / self.fps_timer.elapsed().as_secs_f32();
            if self.start.elapsed().as_secs_f32() > 2.0 && fps < self.min_fps { self.min_fps = fps; }
            self.frames = 0;
            self.fps_timer = Instant::now();
            gfx.window.set_title(&format!(
                "Islands (Rust) | {:.0} FPS | chunks {} (+{} loading) | pos {:.1} {:.1} {:.1} | seed {}",
                fps, self.chunks.len(), self.pending.len(), self.player.pos[0], self.player.pos[1], self.player.pos[2], self.world.seed
            ));
        }
    }

    /// Billboard quad (6 vertices) for the player sprite, or None when assets are missing.
    fn build_player_sprite(&mut self) -> Option<wgpu::Buffer> {
        if has_flag("--box") { return None; }
        let gfx = self.gfx.as_ref()?;
        gfx.char_atlas.as_ref()?;
        let verts = player_sprite_verts(self.assets.as_ref()?, self.anim.as_ref()?, &self.player, self.face.flip_x)?;
        Some(gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX }))
    }

    /// Keys while the chat is open: typing goes to the input line, movement keys stay released.
    fn chat_key(&mut self, event: &winit::event::KeyEvent) {
        if let PhysicalKey::Code(code) = event.physical_key {
            if event.state == ElementState::Released {
                self.keys.remove(&code);
                return;
            }
        }
        if event.state != ElementState::Pressed {
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.chat.close(),
            Key::Named(NamedKey::Enter) => self.chat_submit(),
            Key::Named(NamedKey::Backspace) => self.chat.backspace(),
            Key::Named(NamedKey::ArrowUp) => self.chat.history_up(),
            Key::Named(NamedKey::ArrowDown) => self.chat.history_down(),
            Key::Named(NamedKey::Tab) => self.chat.tab(),
            _ => {
                if let Some(text) = &event.text {
                    for c in text.chars() {
                        self.chat.type_char(c);
                    }
                }
            }
        }
    }

    /// Enter: sends the line (a `/rust` command or a local message) and applies the command's effects.
    fn chat_submit(&mut self) {
        let Some(text) = self.chat.submit() else { return };
        let mut chat = std::mem::take(&mut self.chat);
        let effects = chat.handle(&text, &*self);
        self.chat = chat;
        for fx in effects {
            self.apply_effect(fx);
        }
    }

    fn apply_effect(&mut self, fx: Effect) {
        match fx {
            Effect::Teleport { x, z, y } => {
                let y = y.unwrap_or_else(|| {
                    self.world.surface_y(x.floor() as i32, z.floor() as i32).map_or(80.0, |s| s as f32 + 1.0)
                });
                self.player = Player::new([x, y, z]);
            }
            Effect::SetTime(t) => self.sky.daynight.set_time_external01(t),
            Effect::ClearLog => self.chat.lines.clear(),
        }
    }

    /// Lays out the chat (log or feed) when its state changed and places it at the top centre of the screen.
    fn prepare_chat(&mut self, win_w: u32, win_h: u32) {
        let key = format!(
            "{}|{}|{}|{:?}|{}|{:?}",
            win_w,
            self.chat.open,
            self.chat.input,
            self.chat.suggestions(),
            self.chat.visible_texts().join("
"),
            self.chat.tab_index()
        );
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(cg) = gfx.chat.as_mut() else { return };
        if key != cg.key {
            cg.key = key;
            cg.bind_group = None;
            cg.tex_w = 0;
            cg.tex_h = 0;
            let bitmap = match cg.font.as_ref() {
                Some(font) => chat_view::build(&self.chat, font, &mut cg.cache, win_w),
                None => None,
            };
            if let Some(bmp) = bitmap {
                let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
                let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("chat"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                gfx.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &bmp.rgba,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bmp.width * 4), rows_per_image: Some(bmp.height) },
                    size,
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                cg.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("chat bg"),
                    layout: &cg.bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&cg.sampler) },
                    ],
                }));
                cg.tex_w = bmp.width;
                cg.tex_h = bmp.height;
            }
        }
        if cg.bind_group.is_some() {
            let (x, y) = chat_view::origin(win_w, cg.tex_w);
            let quad = pixel_quad(win_w, win_h, x, y, cg.tex_w as f32, cg.tex_h as f32);
            gfx.queue.write_buffer(&cg.vb, 0, bytemuck::cast_slice(&quad));
        }
    }

    fn update_player_marker(&mut self) {
        // simple wooden box where the player stands (placeholder for the character sprite)
        let gfx = match &self.gfx { Some(g) => g, None => return };
        let p = self.player.pos;
        let (x0, x1) = (p[0] - 0.4, p[0] + 0.4);
        let (y0, y1) = (p[1], p[1] + 2.0);
        let (z0, z1) = (p[2] - 0.4, p[2] + 0.4);
        let tile = [4.0f32, 0.0]; // OakBoards column
        let mut verts: Vec<Vertex> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let faces: [([[f32; 3]; 4], f32); 6] = [
            ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], 0.0),
            ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], 1.0),
            ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], 2.0),
            ([[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]], 3.0),
            ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], 4.0),
            ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], 5.0),
        ];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (quad, face) in faces.iter() {
            let base = verts.len() as u32;
            for k in 0..4 {
                verts.push(Vertex { pos: quad[k], face: *face, uv: uvs[k], tile: [tile[0], tile[1] + 0.0] });
            }
            idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
        let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&idx), usage: wgpu::BufferUsages::INDEX });
        self.player_buf = Some(GpuChunk { vb, ib, index_count: idx.len() as u32 });
    }
}

fn create_pipeline_resources(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> (wgpu::RenderPipeline, wgpu::BindGroup, wgpu::Buffer) {
        // atlas
        let decoder = png::Decoder::new(std::io::Cursor::new(ATLAS_PNG));
        let mut reader = decoder.read_info().expect("png");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png size")];
        let info = reader.next_frame(&mut buf).expect("png frame");
        let (aw, ah) = (info.width, info.height);
        let atlas = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("atlas"),
                size: wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &buf[..(aw * ah * 4) as usize],
        );
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());

        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shader.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x2, 3 => Float32x2],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
    (pipeline, bind_group, globals_buf)
}

fn player_sprite_verts(assets: &Assets, anim: &Animator, player: &Player, flip: bool) -> Option<[SVert; 6]> {
    let tex = assets.texture_by_png("Art_Sprites_Player_CharFullSprite.png")?;
    // the Animator picks the clip (state, Side blend) and the frame; flip comes from the facing
    let name = anim.sprite()?;
    let sp = tex.sprites.iter().find(|s| s.name == name)?;

    let (x0, x1) = (-sp.px / sp.ppu, (sp.w - sp.px) / sp.ppu);
    let (y0, y1) = (-sp.py / sp.ppu, (sp.h - sp.py) / sp.ppu);
    let (u0, u1) = if flip { (sp.x + sp.w, sp.x) } else { (sp.x, sp.x + sp.w) };
    let (v0, v1) = (sp.y, sp.y + sp.h);
    let pivot = [player.pos[0], player.pos[1], player.pos[2]];
    let c = |ox: f32, oy: f32, u: f32, v: f32| SVert { pivot, off: [ox, oy], texel: [u, v], light: 1.0 };
    Some([
        c(x0, y0, u0, v0), c(x1, y0, u1, v0), c(x1, y1, u1, v1),
        c(x0, y0, u0, v0), c(x1, y1, u1, v1), c(x0, y1, u0, v1),
    ])
}

/// Loads `Fixedsys.ttf` from `assets/` next to the exe (release), or from the crate (dev runs).
fn load_hud_font() -> Option<fontdue::Font> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("Fixedsys.ttf"));
        }
    }
    candidates.push(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Fixedsys.ttf")));
    for p in candidates {
        if let Ok(bytes) = std::fs::read(&p) {
            match text::load_font(&bytes) {
                Ok(f) => return Some(f),
                Err(e) => eprintln!("font {}: {e}", p.display()),
            }
        }
    }
    eprintln!("HUD font not found, HUD text disabled");
    None
}

/// Rasterises HUD text once and uploads it as an RGBA texture with its own pipeline.
fn build_overlay(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Option<OverlayGpu> {
    let font = load_hud_font()?;
    let bmp = text::rasterize_lines(&font, HUD_PIXEL_SIZE, HUD_LINES, 4);
    let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hud text"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        &bmp.rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bmp.width * 4), rows_per_image: Some(bmp.height) },
        size,
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hud bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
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
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hud bg"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("overlay"), source: wgpu::ShaderSource::Wgsl(include_str!("../overlay.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("overlay pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        // the HUD is drawn inside the world pass: always pass the depth test, never write depth
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let vb = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hud quad"),
        size: (6 * 16) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    Some(OverlayGpu { pipeline, bind_group, vb, tex_w: bmp.width, tex_h: bmp.height })
}

/// Two triangles covering the HUD texture at the top-left corner, in NDC (x right, y up).
/// Each vertex is [x, y, u, v].
fn overlay_quad(win_w: u32, win_h: u32, tex_w: u32, tex_h: u32) -> [[f32; 4]; 6] {
    let (ww, wh) = (win_w as f32, win_h as f32);
    let x0 = HUD_MARGIN;
    let y0 = HUD_MARGIN;
    let x1 = x0 + tex_w as f32 * HUD_SCALE;
    let y1 = y0 + tex_h as f32 * HUD_SCALE;
    let nx = |px: f32| px / ww * 2.0 - 1.0;
    let ny = |py: f32| 1.0 - py / wh * 2.0;
    let (l, r, t, b) = (nx(x0), nx(x1), ny(y0), ny(y1));
    [
        [l, t, 0.0, 0.0],
        [r, t, 1.0, 0.0],
        [l, b, 0.0, 1.0],
        [r, t, 1.0, 0.0],
        [r, b, 1.0, 1.0],
        [l, b, 0.0, 1.0],
    ]
}

/// Trees of chunk (cx, cz) as world-space batches. Occupancy is per chunk: a column belongs to one chunk,
/// so the result does not depend on the order in which chunks are generated.
fn tree_batches_for(world: &World, protos: &[FloraProto], visuals: &HashMap<String, Vec<LocalMesh>>, cx: i32, cz: i32) -> Vec<TreeBatch> {
    // one occupancy for the chunk: trees first, then structures (as in the game)
    let mut occ = Occupancy::new();
    let trees = trees_for_chunk(world, protos, &mut occ, cx, cz, world.seed);
    let structs = structures_for_chunk(world, protos, &mut occ, cx, cz, world.seed);
    let placed: Vec<(usize, [f32; 3], f32, f32)> = trees
        .iter()
        .map(|s| (s.proto_index, s.pos, s.rot_y, s.scale))
        .chain(structs.iter().map(|s| (s.proto_index, s.pos, s.rot_y, s.scale)))
        .collect();
    let mut out: Vec<TreeBatch> = Vec::new();
    for (pi, pos, rot_y, scale) in placed {
        let meshes = match visuals.get(&protos[pi].id) {
            Some(m) => m,
            None => continue,
        };
        for b in instance_batches(meshes, pos, rot_y, scale) {
            match out.iter_mut().find(|o| o.texture == b.texture && o.kind == b.kind) {
                Some(o) => {
                    let base = o.verts.len() as u32;
                    o.verts.extend(b.verts);
                    o.idx.extend(b.idx.iter().map(|i| i + base));
                }
                None => out.push(b),
            }
        }
    }
    out
}
/// Loads a tree texture (by asset path) into a bind group of the sprite layout.
fn load_tree_texture(device: &wgpu::Device, queue: &wgpu::Queue, bgl: &wgpu::BindGroupLayout, globals_buf: &wgpu::Buffer, assets: &Assets, path: &str) -> Option<wgpu::BindGroup> {
    let entry = assets.textures.iter().find(|t| t.path == path)?;
    load_texture_entry_bind(device, queue, bgl, globals_buf, assets, entry)
}

/// Uploads one exported texture and binds it with the globals (layout of the sprite, tree and grass pipelines).
fn load_texture_entry_bind(device: &wgpu::Device, queue: &wgpu::Queue, bgl: &wgpu::BindGroupLayout, globals_buf: &wgpu::Buffer, assets: &Assets, entry: &islands::assets::TextureEntry) -> Option<wgpu::BindGroup> {
    let path = entry.path.as_str();
    let file = std::fs::File::open(assets.texture_path(entry)).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(path),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &buf[..(w * h * 4) as usize],
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
        ],
    }))
}

/// Grass pipeline: the grass billboards (`grass.wgsl`) with the atlas, and the shared quad.
fn build_grass_gfx(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, globals_buf: &wgpu::Buffer, sprite: &SpriteGpu, assets: Option<&Assets>) -> Option<GrassGfx> {
    let assets = assets?;
    let entry = assets.texture_by_png(GRASS_ATLAS_PNG)?;
    let bind = load_texture_entry_bind(device, queue, &sprite.bgl, globals_buf, assets, entry)?;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("grass"), source: wgpu::ShaderSource::Wgsl(include_str!("../grass.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sprite.bgl)], immediate_size: 0 });
    // buffer 0: quad corner (3) and uv (2); buffer 1: per instance origin, basis columns, atlas rect (16 floats)
    let quad_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
    let inst_attrs = wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x3, 6 => Float32x4];
    let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("grass pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &quad_attrs }),
                Some(wgpu::VertexBufferLayout { array_stride: (INSTANCE_FLOATS * 4) as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &inst_attrs }),
            ],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_grass"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    // unit quad centred on the origin, as Unity's built-in Quad (the billboard pivot is its centre)
    let quad: [f32; 20] = [-0.5, -0.5, 0.0, 0.0, 0.0, 0.5, -0.5, 0.0, 1.0, 0.0, -0.5, 0.5, 0.0, 0.0, 1.0, 0.5, 0.5, 0.0, 1.0, 1.0];
    let quad_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("grass quad"), contents: bytemuck::cast_slice(&quad), usage: wgpu::BufferUsages::VERTEX });
    let quad_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("grass quad indices"), contents: bytemuck::cast_slice(&[0u32, 1, 2, 2, 1, 3]), usage: wgpu::BufferUsages::INDEX });
    Some(GrassGfx { pipe, bind, quad_vb, quad_ib })
}

/// Tree pipeline (textured sprite quads in world space, alpha cut, fog) and the tree textures.
fn build_tree_gfx(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, globals_buf: &wgpu::Buffer, sprite: &SpriteGpu, assets: Option<&Assets>) -> Option<TreeGfx> {
    let assets = assets?;
    let visuals = load_all_visuals();
    let mut paths: Vec<String> = visuals.values().flat_map(|v| v.iter().map(|m| m.texture.clone())).collect();
    paths.sort();
    paths.dedup();
    let mut binds = HashMap::new();
    for p in paths {
        if let Some(bg) = load_tree_texture(device, queue, &sprite.bgl, globals_buf, assets, &p) {
            binds.insert(p, bg);
        }
    }
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("billboard"), source: wgpu::ShaderSource::Wgsl(include_str!("../tree.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sprite.bgl)], immediate_size: 0 });
    // per vertex: v, origin, c0, c1, c2, uv (see tree_visual::VERT_FLOATS)
    let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x2];
    let make = |label: &str, fs: &str| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (islands::tree_visual::VERT_FLOATS * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    let tree_pipe = make("tree pipeline", "fs_tree");
    let struct_pipe = make("structure pipeline", "fs_struct");
    Some(TreeGfx { tree_pipe, struct_pipe, binds })
}
fn create_sprite_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> SpriteGpu {
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            },
        ],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("sprite"), source: wgpu::ShaderSource::Wgsl(include_str!("../sprite.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprite pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SVert>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Float32],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    SpriteGpu { pipeline, bgl }
}

fn load_atlas(device: &wgpu::Device, queue: &wgpu::Queue, sprite: &SpriteGpu, globals_buf: &wgpu::Buffer, assets: &Assets, png_name: &str) -> Option<AtlasGpu> {
    let entry = assets.texture_by_png(png_name)?;
    let file = std::fs::File::open(assets.texture_path(entry)).ok()?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(png_name),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &buf[..(w * h * 4) as usize],
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &sprite.bgl,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
        ],
    });
    Some(AtlasGpu { bind_group, png: png_name.to_string() })
}

fn make_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_none() {
            self.init_gfx(event_loop);
            self.last_frame = Instant::now();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(g) = &mut self.gfx {
                    g.config.width = size.width.max(1);
                    g.config.height = size.height.max(1);
                    g.surface.configure(&g.device, &g.config);
                    g.depth = make_depth(&g.device, g.config.width, g.config.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if self.chat.open {
                    self.chat_key(&event);
                } else if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape { event_loop.exit(); }
                            if code == KeyCode::KeyT && !event.repeat {
                                self.chat.open();
                                self.keys.clear();
                            } else {
                                if code == KeyCode::Space && !event.repeat { self.jump_pressed = true; }
                                self.keys.insert(code);
                            }
                        }
                        ElementState::Released => { self.keys.remove(&code); }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Right || button == MouseButton::Left {
                    self.dragging = state == ElementState::Pressed;
                    if !self.dragging { self.last_cursor = None; }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.dragging {
                    if let Some((lx, ly)) = self.last_cursor {
                        self.yaw += ((position.x - lx) as f32) * 0.005;
                        self.pitch = (self.pitch + ((position.y - ly) as f32) * 0.005).clamp(-0.2, 1.45);
                    }
                    self.last_cursor = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta { MouseScrollDelta::LineDelta(_, y) => y, MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0 };
                self.radius = (self.radius - d * 2.0).clamp(4.0, 80.0);
            }
            WindowEvent::RedrawRequested => {
                self.render();
                if let Some(g) = &self.gfx { g.window.request_redraw(); }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.quit { event_loop.exit(); return; }
        if let Some(g) = &self.gfx { g.window.request_redraw(); }
    }
}

fn compute_globals(player: &Player, yaw: f32, pitch: f32, radius: f32, w: u32, h: u32) -> (Globals, Vec3) {
    let target = Vec3::new(player.pos[0], player.pos[1] + 1.0, player.pos[2]);
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let fwd = Vec3::new(sy, 0.0, cy);
    let cam = target - fwd * (cp * radius) + Vec3::new(0.0, sp * radius, 0.0);
    let view = glam::camera::lh::view::look_at_mat4(cam, target, Vec3::Y);
    let proj = glam::camera::lh::proj::directx::perspective(45.0_f32.to_radians(), w as f32 / h as f32, 0.3, 1000.0);
    let vp = proj * view;
    (
        Globals {
            view_proj: vp.to_cols_array_2d(),
            cam_pos: [cam.x, cam.y, cam.z, 1.0],
            fog: [0.62, 0.74, 0.88, 0.0025],
            sun_dir: [0.35, 0.85, 0.40, 0.45],
            misc: [0.0, w as f32, h as f32, 1.0],
        },
        cam,
    )
}

/// Renders one frame without a window and writes it as PNG (used for automated visual checks).
fn screenshot(path: &str) {
    let app = App::new();
    let (w, h) = (1280u32, 720u32);
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .expect("adapter");
    println!("GPU: {:?}", adapter.get_info().name);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let (pipeline, bind_group, globals_buf) = create_pipeline_resources(&device, &queue, format);
    let depth = make_depth(&device, w, h);
    let sprite_gpu = create_sprite_pipeline(&device, format);
    let char_atlas = app.assets.as_ref().and_then(|a| load_atlas(&device, &queue, &sprite_gpu, &globals_buf, a, "Art_Sprites_Player_CharFullSprite.png"));

    // build all chunks around the player synchronously
    let pcx = (app.player.pos[0].floor() as i32).div_euclid(16);
    let pcz = (app.player.pos[2].floor() as i32).div_euclid(16);
    let r = app.draw_dist;
    let t = Instant::now();
    let mut gpu: Vec<GpuChunk> = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            if dx * dx + dz * dz > r * r { continue; }
            let (cx, cz) = (pcx + dx, pcz + dz);
            if let Some(c) = app.world.chunk(cx, cz) {
                let m = mesh_chunk(&c.types, cx, cz, |x, y, z| app.world.block(x, y, z));
                if m.indices.is_empty() { continue; }
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&m.vertices), usage: wgpu::BufferUsages::VERTEX });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&m.indices), usage: wgpu::BufferUsages::INDEX });
                gpu.push(GpuChunk { vb, ib, index_count: m.indices.len() as u32 });
            }
        }
    }
    println!("meshed {} chunks in {:.1} ms (single thread)", gpu.len(), t.elapsed().as_secs_f64() * 1000.0);

    let yaw: f32 = arg_value("--yaw").and_then(|s| s.parse().ok()).unwrap_or(0.4);
    let pitch: f32 = arg_value("--pitch").and_then(|s| s.parse().ok()).unwrap_or(16.7_f32.to_radians());
    let radius: f32 = arg_value("--radius").and_then(|s| s.parse().ok()).unwrap_or((10.0f32 * 10.0 + 30.0 * 30.0).sqrt());
    let (globals, _cam) = compute_globals(&app.player, yaw, pitch, radius, w, h);
    queue.write_buffer(&globals_buf, 0, bytemuck::bytes_of(&globals));

    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let cview = color.create_view(&wgpu::TextureViewDescriptor::default());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &cview,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.30, g: 0.50, b: 0.80, a: 1.0 }), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        for c in &gpu {
            pass.set_vertex_buffer(0, c.vb.slice(..));
            pass.set_index_buffer(c.ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..c.index_count, 0, 0..1);
        }
        if let (Some(at), Some(assets)) = (&char_atlas, &app.assets) {
            let t: f32 = arg_value("--animt").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let mut pl = Player::new(app.player.pos);
            if has_flag("--walk") { pl.vel = [1.0, 0.0, 1.0]; pl.grounded = true; }
            let mut anim = Animator::new(assets);
            let mut face = Facing::new();
            let hv = [pl.vel[0], pl.vel[2]];
            let speed = (hv[0] * hv[0] + hv[1] * hv[1]).sqrt();
            anim.set("Velocity", (speed / RUN_SPEED).clamp(0.0, 1.0));
            anim.set("isWalk", if speed > 0.05 { 1.0 } else { 0.0 });
            anim.set("isFall", if pl.grounded { 0.0 } else { 1.0 });
            face.update(hv, quadrant_from_yaw(yaw));
            anim.set("Side", face.visual as f32 / 4.0);
            anim.update(0.0);
            anim.update(t);
            let vv = player_sprite_verts(assets, &anim, &pl, face.flip_x);
            println!("sprite verts: {:?}", vv.as_ref().map(|v| (v[0].pivot, v[0].off, v[0].texel, v[2].off, v[2].texel)));
            if let Some(v) = vv {
                let svb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&v), usage: wgpu::BufferUsages::VERTEX });
                pass.set_pipeline(&sprite_gpu.pipeline);
                pass.set_bind_group(0, &at.bind_group, &[]);
                pass.set_vertex_buffer(0, svb.slice(..));
                pass.draw(0..6, 0..1);
            }
        }
    }
    let bytes_per_row = w * 4;
    let readback = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bytes_per_row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &color, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(Some(enc.finish()));
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("map").to_vec();
    let file = std::fs::File::create(path).expect("png file");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&data).unwrap();
    println!("saved {path}");
}

impl ChatEnv for App {
    fn status(&self) -> Vec<String> {
        let p = self.player.pos;
        let v = self.player.vel;
        let speed = (v[0] * v[0] + v[2] * v[2]).sqrt();
        let (cx, cz) = ((p[0].floor() as i32).div_euclid(16), (p[2].floor() as i32).div_euclid(16));
        let mut out = vec![
            format!("pos {:.2} {:.2} {:.2}  chunk {cx} {cz}", p[0], p[1], p[2]),
            format!("vel {:.2} {:.2} {:.2}  speed {:.2}  grounded {}", v[0], v[1], v[2], speed, self.player.grounded),
            format!("facing: world side {}  view {}  flipX {}", self.face.world_side, self.face.visual, self.face.flip_x),
        ];
        if let Some(a) = &self.anim {
            out.push(format!("anim: state {}  Velocity {:.2}  Side {:.2}  isFall {}", a.current_state(), a.get("Velocity"), a.get("Side"), a.get("isFall") > 0.5));
        }
        out
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u8 {
        self.world.block(x, y, z)
    }

    fn surface_y(&self, x: i32, z: i32) -> Option<i32> {
        self.world.surface_y(x, z)
    }

    fn seed(&self) -> i32 {
        self.world.seed
    }

    fn time01(&self) -> f32 {
        self.sky.daynight.time01
    }

    fn streaming(&self) -> Vec<String> {
        vec![
            format!("chunks loaded {}  pending {}  islands {}", self.chunks.len(), self.pending.len(), self.world.island_count()),
            format!("chunks with tree batches {}", self.tree_chunks.len()),
        ]
    }

    fn flora(&self, x: i32, z: i32) -> Vec<String> {
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let mut out = vec![format!("column {x} {z} in chunk {cx} {cz}")];
        for proto in &self.flora_protos {
            let lines = explain_candidate(&self.world, proto, cx, cz, self.world.seed, x, z);
            if lines.is_empty() {
                continue;
            }
            out.push(format!("{}:", proto.id));
            out.extend(lines.into_iter().map(|l| format!("  {l}")));
            if out.len() > CHAT_MAX_FLORA_LINES {
                out.push("  ...".into());
                break;
            }
        }
        out
    }
}

/// Chat pipeline (same overlay shader as the HUD) and its text texture, rebuilt when the text changes.
struct ChatGfx {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    vb: wgpu::Buffer,
    font: Option<fontdue::Font>,
    cache: chat_view::GlyphCache,
    key: String,
    bind_group: Option<wgpu::BindGroup>,
    tex_w: u32,
    tex_h: u32,
}

fn build_chat_gfx(device: &wgpu::Device, format: wgpu::TextureFormat) -> ChatGfx {
    let font = load_hud_font();
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("chat"), source: wgpu::ShaderSource::Wgsl(include_str!("../overlay.wgsl").into()) });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("chat bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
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
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("chat pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        // drawn inside the world pass like the HUD: always pass the depth test, never write depth
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("chat quad"), size: (6 * 16) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest, ..Default::default() });
    ChatGfx { pipeline, bgl, sampler, vb, font, cache: Default::default(), key: String::new(), bind_group: None, tex_w: 0, tex_h: 0 }
}

/// Quad of a rectangle given in window pixels (top-left corner and size), as two triangles in NDC.
fn pixel_quad(win_w: u32, win_h: u32, x: f32, y: f32, w: f32, h: f32) -> [[f32; 4]; 6] {
    let (ww, wh) = (win_w as f32, win_h as f32);
    let nx = |px: f32| px / ww * 2.0 - 1.0;
    let ny = |py: f32| 1.0 - py / wh * 2.0;
    let (l, r, t, b) = (nx(x), nx(x + w), ny(y), ny(y + h));
    [[l, t, 0.0, 0.0], [r, t, 1.0, 0.0], [l, b, 0.0, 1.0], [r, t, 1.0, 0.0], [r, b, 1.0, 1.0], [l, b, 0.0, 1.0]]
}

fn main() {
    if let Some(path) = arg_value("--screenshot") {
        screenshot(&path);
        return;
    }
    if let Some(script) = arg_value("--chat") {
        // headless check of the chat: "line1; line2" is sent in order, then the log is printed
        let mut app = App::new();
        app.chat.open();
        for line in script.split(';').map(str::trim).filter(|l| !l.is_empty()) {
            app.chat.input = line.to_string();
            app.chat_submit();
        }
        for l in &app.chat.lines {
            println!("{}", l.text);
        }
        return;
    }
    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    // --time 0.0..1.0 sets a fixed time of day (0.0 midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset)
    if let Some(t) = arg_value("--time").and_then(|s| s.parse::<f32>().ok()) {
        app.sky.daynight.set_time_external01(t);
    }
    let _ = app.start;
    event_loop.run_app(&mut app).expect("run");
}
