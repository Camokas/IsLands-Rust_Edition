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
use islands::grass::{instances_for_chunk, load_grass_protos, GRASS_ATLAS_PNG, INSTANCE_FLOATS};
use islands::menu::{self, Item, Menu, Screen};
use islands::info::{self, InfoData};
use islands::hud;
use islands::cull::{aabb_visible, chunk_aabb, frustum_planes, region_aabb, visible_chunk_radius, DEFAULT_FAR_PLANE, MAX_ORBIT, REGION};
use islands::stream::{self, WorkQueue};
use islands::settings::{self, GameSettings};
use islands::chunk::{DEPTH, WIDTH};
use islands::structures::{structures_for_chunk, Occupancy};
use islands::tree_visual::{instance_batches, load_all_visuals, LocalMesh, MatKind, TreeBatch};
use islands::animator::{quadrant_from_yaw, Animator, Facing};
use islands::weather::NetRole;
use islands::world::WorldGenConfig;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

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
    tree: Option<TreeGfx>,
    grass: Option<GrassGfx>,
    chat: Option<ChatGfx>,
    /// pause menu and settings (a full-window overlay, same pipeline as the chat)
    menu_gfx: Option<ChatGfx>,
    /// F1 info screen
    info_gfx: Option<ChatGfx>,
    /// in-game HUD: hotbar and stat bars (drawn under the menus)
    hud_gfx: Option<ChatGfx>,
}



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
/// CPU copy of a chunk's mesh, trees and grass (kept so that regions can be rebuilt).
struct ChunkCpu {
    verts: Vec<Vertex>,
    idx: Vec<u32>,
    trees: Vec<TreeBatch>,
    /// grass instances, `INSTANCE_FLOATS` floats each
    grass: Vec<f32>,
    /// time (`anim_time`) the chunk first appeared; it fades in from there (see `APPEAR_*` in the shaders)
    birth: Option<f32>,
}

/// Birth times are stored in steps of this many seconds: the terrain packs the step count into its face index.
const BIRTH_STEP: f32 = 0.05;

/// Trees of a region merged per texture, as GPU floats (vertex floats followed by the birth time).
struct MergedTrees {
    texture: String,
    kind: MatKind,
    floats: Vec<f32>,
    idx: Vec<u32>,
}

/// Chunks of one region (REGION x REGION chunks) merged into one mesh and one tree batch per texture.
struct RegionGpu {
    mesh: Option<GpuChunk>,
    trees: Vec<TreeGpuBatch>,
}

fn region_of(key: (i32, i32)) -> (i32, i32) {
    (key.0.div_euclid(REGION), key.1.div_euclid(REGION))
}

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
    /// loaded chunks (empty ones too, so they are not requested again)
    cpu: HashMap<(i32, i32), ChunkCpu>,
    regions: HashMap<(i32, i32), RegionGpu>,
    /// regions whose merged buffers must be rebuilt
    dirty: HashSet<(i32, i32)>,
    grass_chunks: HashMap<(i32, i32), GrassGpuChunk>,
    /// chunks waiting for a worker (nearest first) and chunks being generated now
    queue: Arc<WorkQueue>,
    inflight: Arc<Mutex<HashSet<(i32, i32)>>>,
    built_rx: Receiver<Built>,
    /// last time the whole wanted list was recomputed (the watchdog asks again for anything still missing)
    last_stream_check: Instant,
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
    settings: GameSettings,
    menu: Menu,
    cursor: (f64, f64),
    /// category icons of the settings screen (UIAtlas)
    icons: Option<menu::IconAtlas>,
    /// HUD atlas (GameUIAtlas): hotbar slot and stat bar cells
    hud_atlas: Option<menu::IconAtlas>,
    /// F1 info screen state (`GameInfoScript`): shown or hidden, FPS samples
    info_open: bool,
    info_fps_now: i32,
    info_fps_avg: i32,
    info_timer: f32,
    info_avg_sum: f32,
    info_avg_n: u32,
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
    /// longest time (ms) of each stage in one frame: stream, upload, render, and the whole frame
    stage_max: [f32; 4],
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
        let settings = settings::load();
        let loaded_assets = Assets::locate().and_then(|d| Assets::load(&d));
        let hud_atlas_loaded = loaded_assets
            .as_ref()
            .and_then(|a| a.texture_by_png("Art_Sprites_UI_Atlases_GameUIAtlas.png").and_then(|e| menu::IconAtlas::load(&a.texture_path(e))));
        let icons = loaded_assets
            .as_ref()
            .and_then(|a| a.texture_by_png("Art_Sprites_UI_Atlases_UIAtlas.png").and_then(|e| menu::IconAtlas::load(&a.texture_path(e))));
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

        // worker threads: they pop the nearest wanted chunk; the game thread replaces the queue when the player moves
        let queue = Arc::new(WorkQueue::new());
        let inflight: Arc<Mutex<HashSet<(i32, i32)>>> = Arc::new(Mutex::new(HashSet::new()));
        let failures: Arc<Mutex<HashMap<(i32, i32), u8>>> = Arc::new(Mutex::new(HashMap::new()));
        let (built_tx, built_rx) = channel::<Built>();
        let visuals = Arc::new(load_all_visuals());
        let protos = Arc::new(load_all_protos(include_str!("../../data/flora_protos.json")));
        let grass_protos = Arc::new(load_grass_protos(include_str!("../../data/flora_protos.json"), include_str!("../../data/grass_protos.json")));
        let workers = std::thread::available_parallelism().map(|n| n.get().saturating_sub(1).max(1)).unwrap_or(2);
        for _ in 0..workers {
            let q = queue.clone();
            let flying = inflight.clone();
            let fails = failures.clone();
            let tx = built_tx.clone();
            let w = world.clone();
            let vis = visuals.clone();
            let pro = protos.clone();
            let gpro = grass_protos.clone();
            std::thread::spawn(move || {
                while let Some((cx, cz)) = q.pop() {
                    flying.lock().unwrap().insert((cx, cz));
                    // a panic in one chunk must not kill the worker or leave the chunk "pending" forever
                    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let (vertices, indices) = match w.chunk(cx, cz) {
                            Some(c) => {
                                let m = mesh_chunk(&c.types, cx, cz, |x, y, z| w.block(x, y, z));
                                (m.vertices, m.indices)
                            }
                            None => (Vec::new(), Vec::new()),
                        };
                        let trees = tree_batches_for(&w, &pro, &vis, cx, cz);
                        let grass = instances_for_chunk(&w, &gpro, cx, cz, w.seed);
                        Built { cx, cz, vertices, indices, trees, grass }
                    }));
                    let alive = match made {
                        Ok(built) => tx.send(built).is_ok(),
                        Err(_) => {
                            let n = {
                                let mut f = fails.lock().unwrap();
                                let e = f.entry((cx, cz)).or_insert(0);
                                *e += 1;
                                *e
                            };
                            eprintln!("chunk ({cx},{cz}) generation panicked (attempt {n})");
                            // the watchdog asks again; after three failures the chunk is left empty instead of retried forever
                            if n >= 3 {
                                tx.send(Built { cx, cz, vertices: Vec::new(), indices: Vec::new(), trees: Vec::new(), grass: Vec::new() }).is_ok()
                            } else {
                                true
                            }
                        }
                    };
                    flying.lock().unwrap().remove(&(cx, cz));
                    if !alive {
                        break;
                    }
                }
            });
        }

        App {
            gfx: None,
            world,
            player,
            cpu: HashMap::new(),
            regions: HashMap::new(),
            dirty: HashSet::new(),
            grass_chunks: HashMap::new(),
            queue,
            inflight,
            built_rx,
            last_stream_check: Instant::now(),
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
            draw_dist: arg_value("--draw").and_then(|s| s.parse().ok()).unwrap_or(settings.draw_distance),
            vsync: settings.v_sync && !has_flag("--novsync"),
            settings,
            menu: Menu::default(),
            cursor: (0.0, 0.0),
            icons,
            hud_atlas: hud_atlas_loaded,
            info_open: false,
            info_fps_now: 0,
            info_fps_avg: 0,
            info_timer: 0.0,
            info_avg_sum: 0.0,
            info_avg_n: 0,
            jump_pressed: false,
            last_stream_chunk: (i32::MIN, i32::MIN),
            start: Instant::now(),
            player_buf: None,
            assets: loaded_assets,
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
            stage_max: [0.0; 4],
            sky: SkyState::scene_default(NetRole::OFFLINE),
            weather_rng: 0x2545_F491,
        }
    }

    fn init_gfx(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("Islands (Rust)")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("window"));
        if self.settings.fullscreen {
            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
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

        let tree = build_tree_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let grass = build_grass_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let chat = build_chat_gfx(&device, format);
        let menu_layer = build_chat_gfx(&device, format);
        let info_layer = build_chat_gfx(&device, format);
        let hud_layer = build_chat_gfx(&device, format);
        self.gfx = Some(Gfx { window, surface, device, queue, config, pipeline, bind_group, globals_buf, depth, sprite, char_atlas, tree, grass, chat: Some(chat), menu_gfx: Some(menu_layer), info_gfx: Some(info_layer), hud_gfx: Some(hud_layer) });
    }

    /// Chunks wanted around the player are queued nearest first. The queue is replaced whenever the player enters a new
    /// chunk and once a second as a watchdog, so a chunk that is missing for any reason is asked for again.
    fn stream_chunks(&mut self) {
        let pcx = (self.player.pos[0].floor() as i32).div_euclid(16);
        let pcz = (self.player.pos[2].floor() as i32).div_euclid(16);
        let moved = (pcx, pcz) != self.last_stream_chunk;
        if !moved && self.last_stream_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_stream_check = Instant::now();
        self.last_stream_chunk = (pcx, pcz);
        // chunks past the far plane can never be seen, so the draw distance is capped at what can reach the screen
        let r = self.draw_dist.min(visible_chunk_radius(self.settings.far_plane));
        let wanted = {
            let flying = self.inflight.lock().unwrap();
            stream::wanted((pcx, pcz), r, |k| self.cpu.contains_key(&k) || flying.contains(&k))
        };
        self.queue.replace(wanted);
        if moved {
            // unload far chunks
            let keep = r + 2;
            let far: Vec<(i32, i32)> = self.cpu.keys().copied().filter(|&(x, z)| !((x - pcx).abs() <= keep && (z - pcz).abs() <= keep)).collect();
            for key in far {
                self.cpu.remove(&key);
                self.dirty.insert(region_of(key));
            }
            self.grass_chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);
            self.world.forget_far(pcx, pcz, keep + 2);
        }
    }

    /// Chunks waiting for a worker plus chunks being generated.
    fn pending_count(&self) -> usize {
        self.queue.len() + self.inflight.lock().unwrap().len()
    }

    /// Takes finished chunks from the workers (about 1.5 ms per frame at most) and marks their regions dirty.
    fn receive_built(&mut self) {
        let t0 = Instant::now();
        while let Ok(b) = self.built_rx.try_recv() {
            let key = (b.cx, b.cz);
            // a chunk generated twice keeps the time it first appeared
            let birth = self.cpu.get(&key).and_then(|c| c.birth);
            self.cpu.insert(key, ChunkCpu { verts: b.vertices, idx: b.indices, trees: b.trees, grass: b.grass, birth });
            self.dirty.insert(region_of(key));
            if t0.elapsed() >= Duration::from_micros(1500) {
                break;
            }
        }
    }

    /// Rebuilds dirty regions, those nearest the player first, for about 2.5 ms per frame (at least one).
    fn rebuild_regions(&mut self) {
        if self.dirty.is_empty() {
            return;
        }
        let center = ((self.player.pos[0].floor() as i32).div_euclid(16), (self.player.pos[2].floor() as i32).div_euclid(16));
        let order = stream::dirty_order(&self.dirty, center, REGION);
        let t0 = Instant::now();
        for rk in order {
            self.rebuild_region(rk);
            self.dirty.remove(&rk);
            if t0.elapsed() >= Duration::from_micros(2500) {
                break;
            }
        }
    }

    /// Merges the chunks of one region into one mesh and one tree batch per texture. Every chunk that appears for
    /// the first time gets its birth time here; the shaders turn that into the fade-in from the mist.
    fn rebuild_region(&mut self, rk: (i32, i32)) {
        let Some(gfx) = self.gfx.as_ref() else { return };
        let now = self.anim_time;
        let mut verts: Vec<Vertex> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let mut trees: Vec<MergedTrees> = Vec::new();
        for dz in 0..REGION {
            for dx in 0..REGION {
                let key = (rk.0 * REGION + dx, rk.1 * REGION + dz);
                let Some(c) = self.cpu.get_mut(&key) else { continue };
                let birth = *c.birth.get_or_insert(now);
                let step = (birth / BIRTH_STEP).floor();
                let bt = step * BIRTH_STEP;
                if !c.idx.is_empty() {
                    let base = verts.len() as u32;
                    // the birth step rides in the face index: face + 8 * step (the shaders split it again)
                    verts.extend(c.verts.iter().map(|v| Vertex { face: v.face + 8.0 * step, ..*v }));
                    idx.extend(c.idx.iter().map(|i| i + base));
                }
                for t in &c.trees {
                    let at = match trees.iter().position(|o| o.texture == t.texture && o.kind == t.kind) {
                        Some(i) => i,
                        None => {
                            trees.push(MergedTrees { texture: t.texture.clone(), kind: t.kind, floats: Vec::new(), idx: Vec::new() });
                            trees.len() - 1
                        }
                    };
                    let o = &mut trees[at];
                    let base = (o.floats.len() / (islands::tree_visual::VERT_FLOATS + 1)) as u32;
                    for v in &t.verts {
                        o.floats.extend_from_slice(v);
                        o.floats.push(bt);
                    }
                    o.idx.extend(t.idx.iter().map(|i| i + base));
                }
                // grass stays one buffer per chunk (its draw distance is per chunk); it appears with the terrain
                if !c.grass.is_empty() && !self.grass_chunks.contains_key(&key) {
                    let mut f: Vec<f32> = Vec::with_capacity(c.grass.len() / INSTANCE_FLOATS * (INSTANCE_FLOATS + 1));
                    for inst in c.grass.chunks(INSTANCE_FLOATS) {
                        f.extend_from_slice(inst);
                        f.push(bt);
                    }
                    let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("grass chunk"), contents: bytemuck::cast_slice(&f), usage: wgpu::BufferUsages::VERTEX });
                    self.grass_chunks.insert(key, GrassGpuChunk { vb, count: (c.grass.len() / INSTANCE_FLOATS) as u32 });
                }
            }
        }
        let mesh = if idx.is_empty() {
            None
        } else {
            let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("region mesh"), contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
            let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("region mesh indices"), contents: bytemuck::cast_slice(&idx), usage: wgpu::BufferUsages::INDEX });
            Some(GpuChunk { vb, ib, index_count: idx.len() as u32 })
        };
        let tree_gpu: Vec<TreeGpuBatch> = trees
            .iter()
            .filter(|t| !t.idx.is_empty())
            .map(|t| {
                let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.floats), usage: wgpu::BufferUsages::VERTEX });
                let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.idx), usage: wgpu::BufferUsages::INDEX });
                TreeGpuBatch { texture: t.texture.clone(), kind: t.kind, vb, ib, count: t.idx.len() as u32 }
            })
            .collect();
        if mesh.is_none() && tree_gpu.is_empty() {
            self.regions.remove(&rk);
        } else {
            self.regions.insert(rk, RegionGpu { mesh, trees: tree_gpu });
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
        self.prepare_menu(w, h);
        self.prepare_info(w, h);
        self.prepare_hud(w, h);

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.update_info_fps(dt);
        // the pause menu stops the simulation (the original sets the game time to zero)
        let paused = self.menu.is_open();
        if !paused {
            self.physics(dt);
        }
        let t0 = Instant::now();
        self.receive_built();
        self.stream_chunks();
        let t1 = Instant::now();
        self.rebuild_regions();
        let t2 = Instant::now();
        let stream_ms = (t1 - t0).as_secs_f32() * 1000.0;
        let upload_ms = (t2 - t1).as_secs_f32() * 1000.0;
        self.stage_max[0] = self.stage_max[0].max(stream_ms);
        self.stage_max[1] = self.stage_max[1].max(upload_ms);

        // day/night + sky (offline clock, no weather roll sources beyond a xorshift)
        let mut rs = self.weather_rng;
        let mut roll = move || {
            rs ^= rs << 13;
            rs ^= rs >> 17;
            rs ^= rs << 5;
            rs as f32 / u32::MAX as f32
        };
        let sim_dt = if paused { 0.0 } else { dt };
        self.sky.update(sim_dt, sim_dt, ClockRole::Authoritative, None, self.player.pos, &mut roll);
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
        let proj = glam::camera::lh::proj::directx::perspective(45.0_f32.to_radians(), w as f32 / h as f32, 0.3, self.settings.far_plane);
        let vp = proj * view;
        let planes = frustum_planes(vp.to_cols_array_2d());

        // player marker
        self.update_player_marker();
        let sprite_vb = self.build_player_sprite();

        let gfx = self.gfx.as_ref().unwrap();
        let globals = Globals {
            view_proj: vp.to_cols_array_2d(),
            // w tells the shaders whether chunks fade in out of the mist
            cam_pos: [cam.x, cam.y, cam.z, if self.settings.chunk_fade_in { 1.0 } else { 0.0 }],
            fog: [sky.fog_color[0], sky.fog_color[1], sky.fog_color[2], if self.settings.fog { sky.fog_density } else { 0.0 }],
            sun_dir: [sky.sun_dir[0], sky.sun_dir[1], sky.sun_dir[2], ambient],
            misc: [self.anim_time, w as f32, h as f32, 1.0],
        };
        gfx.queue.write_buffer(&gfx.globals_buf, 0, bytemuck::bytes_of(&globals));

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
            // visible regions, nearest first: the depth test then rejects what is hidden behind them early
            let mut visible: Vec<(f32, &RegionGpu)> = Vec::new();
            for (&(rx, rz), r) in &self.regions {
                // region meshes stay inside their chunks; trees reach a few blocks past them
                let (mn, mx) = region_aabb(rx, rz, 8.0);
                if !aabb_visible(&planes, mn, mx) {
                    continue;
                }
                let span = (REGION * 16) as f32;
                let (dx, dz) = ((rx as f32 + 0.5) * span - cam.x, (rz as f32 + 0.5) * span - cam.z);
                visible.push((dx * dx + dz * dz, r));
            }
            visible.sort_by(|a, b| a.0.total_cmp(&b.0));
            pass.set_pipeline(&gfx.pipeline);
            pass.set_bind_group(0, &gfx.bind_group, &[]);
            for (_, r) in &visible {
                if let Some(c) = &r.mesh {
                    pass.set_vertex_buffer(0, c.vb.slice(..));
                    pass.set_index_buffer(c.ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..c.index_count, 0, 0..1);
                }
            }
            if let Some(tg) = gfx.tree.as_ref().filter(|_| !has_flag("--no-trees")) {
                for (_, r) in &visible {
                    for b in &r.trees {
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
            if let Some(gg) = gfx.grass.as_ref().filter(|_| !has_flag("--no-grass")) {
                pass.set_pipeline(&gg.pipe);
                pass.set_bind_group(0, &gg.bind, &[]);
                pass.set_vertex_buffer(0, gg.quad_vb.slice(..));
                pass.set_index_buffer(gg.quad_ib.slice(..), wgpu::IndexFormat::Uint32);
                let (px, pz) = (self.player.pos[0], self.player.pos[2]);
                // GrassGPUManager: (DrawDistance + 2) * ChunkData.Width * GrassDrawDist
                let grass_r = (self.draw_dist.min(visible_chunk_radius(self.settings.far_plane)) as f32 + 2.0) * WIDTH as f32 * self.settings.grass_draw_dist;
                let r2 = grass_r * grass_r;
                for (&(cx, cz), c) in &self.grass_chunks {
                    // GrassGPUManager: chunk centre within the view distance of the player
                    let dx = (cx as f32 + 0.5) * WIDTH as f32 - px;
                    let dz = (cz as f32 + 0.5) * DEPTH as f32 - pz;
                    if dx * dx + dz * dz > r2 {
                        continue;
                    }
                    let (mn, mx) = chunk_aabb(cx, cz, 4.0);
                    if !aabb_visible(&planes, mn, mx) {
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
            if let Some(cg) = &gfx.chat {
                if let Some(bg) = &cg.bind_group {
                    pass.set_pipeline(&cg.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, cg.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            if let Some(hg) = &gfx.hud_gfx {
                if let Some(bg) = &hg.bind_group {
                    pass.set_pipeline(&hg.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, hg.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            if let Some(ig) = &gfx.info_gfx {
                if let Some(bg) = &ig.bind_group {
                    pass.set_pipeline(&ig.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, ig.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            if let Some(mg) = &gfx.menu_gfx {
                if let Some(bg) = &mg.bind_group {
                    pass.set_pipeline(&mg.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, mg.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
        }
        let t_submit = Instant::now();
        gfx.queue.submit(Some(enc.finish()));
        gfx.window.pre_present_notify();
        gfx.queue.present(frame);
        let present_ms = t_submit.elapsed().as_secs_f32() * 1000.0;
        self.stage_max[2] = self.stage_max[2].max(present_ms);

        self.frames += 1;
        self.total_frames += 1;
        if let Some(limit) = self.autoquit {
            if self.start.elapsed().as_secs_f32() >= limit {
                let secs = self.start.elapsed().as_secs_f32();
                println!("stage max ms: stream {:.1}, upload {:.1}, submit+present {:.1}", self.stage_max[0], self.stage_max[1], self.stage_max[2]);
                let center = ((self.player.pos[0].floor() as i32).div_euclid(16), (self.player.pos[2].floor() as i32).div_euclid(16));
                let holes = stream::wanted(center, self.draw_dist.min(visible_chunk_radius(self.settings.far_plane)), |k| self.cpu.contains_key(&k)).len();
                println!("holes (wanted chunks not loaded) {}, regions waiting for a rebuild {}", holes, self.dirty.len());
                println!("autoquit after {:.1}s: {} frames, avg {:.0} FPS, min 0.5s-window {:.0} FPS, chunks {} (+{} pending), tree batches {} ({} indices), player pos {:.1} {:.1} {:.1}, grounded={}",
                    secs, self.total_frames, self.total_frames as f32 / secs, self.min_fps, self.cpu.len(), self.pending_count(), self.regions.values().map(|r| r.trees.len()).sum::<usize>(), self.regions.values().flat_map(|r| r.trees.iter()).map(|b| b.count as usize).sum::<usize>(),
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
                fps, self.cpu.len(), self.pending_count(), self.player.pos[0], self.player.pos[1], self.player.pos[2], self.world.seed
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
            "{}|{}|{}|{:?}|{}|{:?}|{}",
            win_w,
            self.chat.open,
            self.chat.input,
            self.chat.suggestions(),
            self.chat.visible_texts().join("
"),
            self.chat.tab_index(),
            self.settings.ui_scale
        );
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(cg) = gfx.chat.as_mut() else { return };
        if key != cg.key {
            cg.key = key;
            cg.bind_group = None;
            cg.tex_w = 0;
            cg.tex_h = 0;
            let bitmap = match cg.font.as_ref() {
                Some(font) => chat_view::build(&self.chat, font, &mut cg.cache, (win_w as f32 * self.settings.ui_scale).round() as u32),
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
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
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

    /// `GameInfoScript`: current FPS every 0.15 s, average over 5 frames.
    fn update_info_fps(&mut self, dt: f32) {
        let fps = if dt > 0.0 { 1.0 / dt } else { 0.0 };
        self.info_timer += dt;
        if self.info_timer >= 0.15 {
            self.info_timer = 0.0;
            self.info_fps_now = fps as i32;
        }
        self.info_avg_sum += fps;
        self.info_avg_n += 1;
        if self.info_avg_n >= 5 {
            self.info_fps_avg = (self.info_avg_sum / self.info_avg_n as f32) as i32;
            self.info_avg_sum = 0.0;
            self.info_avg_n = 0;
        }
    }

    /// The values of the F1 screen for the player's position.
    fn info_data(&self) -> InfoData {
        let pos = self.player.pos;
        let block = [pos[0].ceil() as i32, pos[1].ceil() as i32, pos[2].ceil() as i32];
        let chunk = islands::interact::world_to_chunk_coord(pos);
        let mut ids: Vec<i32> = Vec::new();
        let mut idx = Vec::new();
        self.world.index.for_chunk(chunk[0], chunk[2], &mut idx);
        for &ii in &idx {
            let b = self.world.index.islands[ii as usize].biome;
            if !ids.contains(&b) {
                ids.push(b);
            }
        }
        let biomes = if ids.is_empty() {
            "none".to_string()
        } else {
            ids.iter().map(|&b| info::biome_name(b)).collect::<Vec<_>>().join(", ")
        };
        InfoData {
            fps: self.info_fps_now,
            fps_avg: self.info_fps_avg,
            seed: self.world.seed,
            block,
            real: pos,
            chunk: (chunk[0], chunk[2]),
            biomes,
        }
    }

    /// The HUD is static: it is rendered once per window size and canvas scale.
    fn prepare_hud(&mut self, win_w: u32, win_h: u32) {
        let k = win_w as f32 * self.settings.ui_scale / 1920.0;
        let key = format!("{win_w}x{win_h}|{k}");
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(hg) = gfx.hud_gfx.as_mut() else { return };
        let Some(atlas) = self.hud_atlas.as_ref() else { return };
        if key != hg.key {
            hg.key = key;
            hg.bind_group = None;
            // full HP and hunger, no freezing: the values the original starts with; no items yet
            let bmp = hud::build(atlas, win_w, win_h, k, 1.0, 1.0, 0.0, 0);
            let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
            let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("hud"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
            hg.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hud bg"),
                layout: &hg.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&hg.sampler) },
                ],
            }));
            hg.tex_w = win_w;
            hg.tex_h = win_h;
        }
        if hg.bind_group.is_some() {
            let quad = pixel_quad(win_w, win_h, 0.0, 0.0, win_w as f32, win_h as f32);
            gfx.queue.write_buffer(&hg.vb, 0, bytemuck::cast_slice(&quad));
        }
    }

    /// Uploads the F1 screen when its text changes (same layer as the chat).
    fn prepare_info(&mut self, win_w: u32, win_h: u32) {
        if !self.info_open {
            if let Some(gfx) = self.gfx.as_mut() {
                if let Some(ig) = gfx.info_gfx.as_mut() {
                    ig.bind_group = None;
                    ig.key.clear();
                }
            }
            return;
        }
        let data = self.info_data();
        let k = win_w as f32 * self.settings.ui_scale / 1920.0;
        let key = format!("{:?}|{}", data, k);
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(ig) = gfx.info_gfx.as_mut() else { return };
        if key != ig.key {
            ig.key = key;
            ig.bind_group = None;
            if let Some(font) = ig.font.as_ref() {
                let (tw, th, rgba) = info::build(&data, font, &mut ig.cache, k);
                let size = wgpu::Extent3d { width: tw, height: th, depth_or_array_layers: 1 };
                let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("info"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                gfx.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &rgba,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(tw * 4), rows_per_image: Some(th) },
                    size,
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                ig.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("info bg"),
                    layout: &ig.bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&ig.sampler) },
                    ],
                }));
                ig.tex_w = tw;
                ig.tex_h = th;
            }
        }
        if ig.bind_group.is_some() {
            let quad = pixel_quad(win_w, win_h, 0.0, 0.0, ig.tex_w as f32, ig.tex_h as f32);
            gfx.queue.write_buffer(&ig.vb, 0, bytemuck::cast_slice(&quad));
        }
    }

    /// Keys while the pause menu or the settings are open: Esc goes back, the UI scale field takes digits.
    fn menu_key(&mut self, event: &winit::event::KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        if self.menu.editing.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.menu.editing = None;
                    self.menu.editing_item = None;
                }
                Key::Named(NamedKey::Enter) => self.commit_edit(),
                Key::Named(NamedKey::Backspace) => {
                    if let Some(buf) = self.menu.editing.as_mut() {
                        buf.pop();
                    }
                }
                _ => {
                    if let Some(text) = &event.text {
                        for c in text.chars() {
                            // the UI scale takes a decimal point; the Rust draw distance only whole numbers
                            let decimal = self.menu.editing_item == Some(Item::UiScale);
                            if let Some(buf) = self.menu.editing.as_mut() {
                                if (c.is_ascii_digit() || (decimal && c == '.')) && buf.len() < 4 {
                                    buf.push(c);
                                }
                            }
                        }
                    }
                }
            }
            return;
        }
        if let Key::Named(NamedKey::Escape) = &event.logical_key {
            self.menu.screen = match self.menu.screen {
                Some(Screen::Settings) => Some(Screen::Pause),
                _ => None,
            };
        }
    }

    /// Applies the text of the field being edited (UI scale or the Rust draw distance) and leaves editing.
    fn commit_edit(&mut self) {
        let text = self.menu.editing.take().unwrap_or_default();
        let item = self.menu.editing_item.take();
        match item {
            Some(Item::DrawExt) => {
                if let Ok(v) = text.parse::<i32>() {
                    // a typed value is kept as it is; `normalize` limits it to 1..1024
                    self.settings.draw_distance = v;
                    self.apply_settings();
                }
            }
            Some(Item::FarPlane) => {
                if let Ok(v) = text.parse::<f32>() {
                    // `normalize` limits it to the range of the setting
                    self.settings.far_plane = v;
                    self.apply_settings();
                }
            }
            _ => {
                if let Ok(v) = text.parse::<f32>() {
                    self.settings.ui_scale = settings::normalize_ui_scale(v);
                    self.apply_settings();
                }
            }
        }
    }

    /// Click on the open menu: buttons act at once, sliders start dragging, the UI scale field starts editing.
    fn menu_click(&mut self) {
        let Some(g) = &self.gfx else { return };
        let (win_w, win_h) = (g.config.width as f32, g.config.height as f32);
        let (x, y) = (self.cursor.0 as f32, self.cursor.1 as f32);
        let item = menu::item_at(&self.menu, &self.settings, win_w, win_h, x, y);
        // clicking anywhere else leaves the text field, as in the original
        if self.menu.editing.is_some() && item != self.menu.editing_item {
            self.commit_edit();
        }
        match item {
            None => {}
            Some(Item::Resume) => self.menu.screen = None,
            Some(Item::OpenSettings) => {
                self.menu.screen = Some(Screen::Settings);
                self.menu.category = menu::Category::Game;
            }
            // Guide: the original opens its guide screen; the port has none yet
            Some(Item::Guide) => {}
            Some(Item::Exit) => self.quit = true,
            Some(Item::Tab(cat)) => self.menu.category = cat,
            // the Controls reset restores key bindings, which the port does not rebind yet
            Some(Item::Reset) | Some(Item::Binding(_)) | Some(Item::Language) => {}
            Some(Item::Fullscreen) => {
                self.settings.fullscreen = !self.settings.fullscreen;
                self.apply_settings();
            }
            Some(Item::VSync) => {
                self.settings.v_sync = !self.settings.v_sync;
                self.apply_settings();
            }
            Some(Item::Fog) => {
                self.settings.fog = !self.settings.fog;
                self.apply_settings();
            }
            Some(Item::WaitAll) => {
                self.settings.wait_all_chunks = !self.settings.wait_all_chunks;
                self.apply_settings();
            }
            Some(Item::MusicPanel) => {
                self.settings.music_panel = !self.settings.music_panel;
                self.apply_settings();
            }
            Some(Item::ChunkFade) => {
                self.settings.chunk_fade_in = !self.settings.chunk_fade_in;
                self.apply_settings();
            }
            Some(Item::UiScale) => {
                self.menu.editing = Some(menu::format_ui_scale(self.settings.ui_scale));
                self.menu.editing_item = Some(Item::UiScale);
            }
            Some(Item::DrawExt) => {
                self.menu.editing = Some(self.settings.draw_distance.to_string());
                self.menu.editing_item = Some(Item::DrawExt);
            }
            Some(Item::FarPlane) => {
                self.menu.editing = Some(format!("{}", self.settings.far_plane.round() as i32));
                self.menu.editing_item = Some(Item::FarPlane);
            }
            Some(slider) => {
                self.menu.drag = Some(slider);
                self.menu_drag();
            }
        }
    }

    /// Moves the dragged slider to the pointer.
    fn menu_drag(&mut self) {
        let Some(item) = self.menu.drag else { return };
        let Some(g) = &self.gfx else { return };
        let (win_w, win_h) = (g.config.width as f32, g.config.height as f32);
        if let Some(v) = menu::slider_value(item, &self.settings, win_w, win_h, self.cursor.0 as f32) {
            menu::set_slider(item, v, &mut self.settings);
            self.apply_settings();
        }
    }

    /// Applies the settings to the running game and saves them.
    fn apply_settings(&mut self) {
        self.settings.normalize();
        self.draw_dist = self.settings.draw_distance;
        self.vsync = self.settings.v_sync;
        if let Some(g) = &mut self.gfx {
            g.window.set_fullscreen(if self.settings.fullscreen { Some(Fullscreen::Borderless(None)) } else { None });
            g.config.present_mode = if self.settings.v_sync { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoNoVsync };
            g.surface.configure(&g.device, &g.config);
        }
        settings::save(&self.settings);
    }

    /// The pause menu or settings overlay for the current screen (the chat layer's pipeline).
    fn prepare_menu(&mut self, win_w: u32, win_h: u32) {
        let key = format!("{win_w}x{win_h}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}", self.menu.screen, self.menu.category, self.settings, self.menu.editing, self.menu.editing_item, self.menu.drag);
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(mg) = gfx.menu_gfx.as_mut() else { return };
        if !self.menu.is_open() {
            mg.bind_group = None;
            mg.key.clear();
            return;
        }
        if key != mg.key {
            mg.key = key;
            mg.bind_group = None;
            let bitmap = match mg.font.as_ref() {
                Some(font) => menu::build(&self.menu, &self.settings, font, &mut mg.cache, self.icons.as_ref(), win_w, win_h),
                None => None,
            };
            if let Some(bmp) = bitmap {
                let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
                let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("menu"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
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
                mg.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("menu bg"),
                    layout: &mg.bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&mg.sampler) },
                    ],
                }));
            }
        }
        if mg.bind_group.is_some() {
            let quad = pixel_quad(win_w, win_h, 0.0, 0.0, win_w as f32, win_h as f32);
            gfx.queue.write_buffer(&mg.vb, 0, bytemuck::cast_slice(&quad));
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


/// Two triangles covering the HUD texture at the top-left corner, in NDC (x right, y up).
/// Each vertex is [x, y, u, v].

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
    let mut grass_src = include_str!("../grass.wgsl").to_string();
    if has_flag("--grass-nowind") {
        // profiling aid: the wind noise is replaced by a constant (the look changes, so it is never the default)
        grass_src = grass_src.replace("let wind = (i.uv.y + 0.5) * (0.1 * mix(simple_noise(wind_uv, 10.0), simple_noise(wind_uv, 2.0), 0.5));", "let wind = 0.0;");
    }
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("grass"), source: wgpu::ShaderSource::Wgsl(grass_src.into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sprite.bgl)], immediate_size: 0 });
    // buffer 0: quad corner (3) and uv (2); buffer 1: per instance origin, basis columns, atlas rect (16 floats)
    let quad_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];
    let inst_attrs = wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x3, 6 => Float32x4, 7 => Float32];
    let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("grass pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &quad_attrs }),
                Some(wgpu::VertexBufferLayout { array_stride: ((INSTANCE_FLOATS + 1) * 4) as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &inst_attrs }),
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
    let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x2, 6 => Float32];
    let make = |label: &str, fs: &str| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: ((islands::tree_visual::VERT_FLOATS + 1) * 4) as u64,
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
                } else if self.menu.is_open() {
                    self.menu_key(&event);
                } else if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::F1 && !event.repeat {
                                self.info_open = !self.info_open;
                            }
                            if code == KeyCode::Escape {
                                self.menu.open();
                                self.dragging = false;
                                self.keys.clear();
                            }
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
                if self.menu.is_open() {
                    if button == MouseButton::Left {
                        if state == ElementState::Pressed { self.menu_click(); } else { self.menu.drag = None; }
                    }
                } else if button == MouseButton::Right || button == MouseButton::Left {
                    self.dragging = state == ElementState::Pressed;
                    if !self.dragging { self.last_cursor = None; }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                if self.menu.is_open() {
                    self.menu_drag();
                } else if self.dragging {
                    if let Some((lx, ly)) = self.last_cursor {
                        self.yaw += ((position.x - lx) as f32) * 0.005;
                        self.pitch = (self.pitch + ((position.y - ly) as f32) * 0.005).clamp(-0.2, 1.45);
                    }
                    self.last_cursor = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta { MouseScrollDelta::LineDelta(_, y) => y, MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0 };
                self.radius = (self.radius - d * 2.0).clamp(4.0, MAX_ORBIT);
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
        // FPS Limit from the settings (1000 = no limit)
        match self.settings.frame_cap() {
            Some(cap) => {
                let next = self.last_frame + Duration::from_secs_f32(1.0 / cap);
                if Instant::now() < next {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(next));
                    return;
                }
                event_loop.set_control_flow(ControlFlow::Poll);
            }
            None => event_loop.set_control_flow(ControlFlow::Poll),
        }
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
    let proj = glam::camera::lh::proj::directx::perspective(45.0_f32.to_radians(), w as f32 / h as f32, 0.3, DEFAULT_FAR_PLANE);
    let vp = proj * view;
    (
        Globals {
            view_proj: vp.to_cols_array_2d(),
            cam_pos: [cam.x, cam.y, cam.z, 1.0],
            fog: [0.62, 0.74, 0.88, 0.0025],
            sun_dir: [0.35, 0.85, 0.40, 0.45],
            // a late clock: nothing is fading in
            misc: [1.0e6, w as f32, h as f32, 1.0],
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
            format!("chunks loaded {}  pending {}  islands {}", self.cpu.len(), self.pending_count(), self.world.island_count()),
            format!("regions {}", self.regions.len()),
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
