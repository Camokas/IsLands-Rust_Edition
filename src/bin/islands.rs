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
use islands::chat_view::GlyphCache;
use islands::dead_screen::{self, DeadButton};
use islands::inventory::Inventory;
use islands::interact::{self, BreakOutcome, BreakState};
use islands::world_drops::{drop_glow, WorldDrop, DROP_HALF};
use islands::drops;
use islands::blocks;
use islands::items;
use islands::player_stats::{PlayerSurvival, SplitMixRng, SurvivalInput};
use islands::block_structures::signed_distance;

/// `BiomeId.Frozen` (see `info::biome_name`).
const FROZEN_BIOME: i32 = 3;

/// `StatsManager` progress smoothing: `progressSmoothTime` 0.15 s, exponential blend, snaps on the first value.
#[derive(Clone, Copy)]
struct StatSmooth {
    cur: f32,
    target: f32,
    init: bool,
}

impl StatSmooth {
    fn new() -> Self {
        Self { cur: 1.0, target: 1.0, init: false }
    }
    fn set(&mut self, v: f32) {
        self.target = v;
        if !self.init {
            self.cur = v;
            self.init = true;
        }
    }
    fn tick(&mut self, dt: f32) {
        if !self.init || (self.cur - self.target).abs() <= 0.0001 {
            return;
        }
        let blend = 1.0 - (-dt.max(0.0) / 0.15).exp();
        self.cur += (self.target - self.cur) * blend;
        if (self.cur - self.target).abs() <= 0.0001 {
            self.cur = self.target;
        }
    }
}
use islands::cull::{aabb_visible, chunk_aabb, frustum_planes, region_aabb, visible_chunk_radius, DEFAULT_FAR_PLANE, MAX_ORBIT, REGION};
use islands::stream::{self, WorkQueue};
use islands::settings::{self, GameSettings};
use islands::chunk::{DEPTH, WIDTH};
use islands::structures::{structures_for_chunk, Occupancy};
use islands::tree_visual::{instance_batches, load_all_visuals, LocalMesh, MatKind, TreeBatch};
use islands::animator::{quadrant_from_yaw, Animator, Facing};
use islands::weather::NetRole;
use islands::particles::{self, Particle, DAMAGE, DESTROY};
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
    outline_pipeline: wgpu::RenderPipeline,
    depth: wgpu::TextureView,
    sprite: SpriteGpu,
    char_atlas: Option<AtlasGpu>,
    /// the items atlas: the icons of the block break particles
    items_gpu: Option<AtlasGpu>,
    /// the block selection (its texture on the faces of the selected block)
    select: Option<SelectGfx>,
    tree: Option<TreeGfx>,
    grass: Option<GrassGfx>,
    chat: Option<ChatGfx>,
    /// pause menu and settings (a full-window overlay, same pipeline as the chat)
    menu_gfx: Option<ChatGfx>,
    /// F1 info screen
    info_gfx: Option<ChatGfx>,
    /// in-game HUD: hotbar and stat bars (drawn under the menus)
    hud_gfx: Option<ChatGfx>,
    bars_gfx: Option<ChatGfx>,
    dead_gfx: Option<ChatGfx>,
}



const CHAT_MAX_FLORA_LINES: usize = 40;

/// A vertex of the block selection: world position and the face UV (0..1 over the whole face).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SelVert {
    pos: [f32; 3],
    uv: [f32; 2],
}

/// The block selection: its pipeline and the selection texture (bound with the sprite layout).
struct SelectGfx {
    pipeline: wgpu::RenderPipeline,
    atlas: AtlasGpu,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SVert {
    pivot: [f32; 3],
    off: [f32; 2],
    texel: [f32; 2],
    light: f32,
    /// added light of the item icon (the drop glow, `DropShad`); 0 for everything else
    glow: f32,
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
    /// survival of the local player (`PlayerController`: HP, hunger, freezing, damage, regeneration)
    survival: PlayerSurvival,
    survival_rng: SplitMixRng,
    /// game time of the survival loops (stops with the pause menu, like the original's coroutines)
    survival_clock: f32,
    survival_started: bool,
    /// biome under the player (`GameInfoScript.CurrentPlayerBiome`), -1 for none
    player_biome: i32,
    /// StatsManager progress of the three bars
    hp_bar: StatSmooth,
    hunger_bar: StatSmooth,
    freezing_bar: StatSmooth,
    /// dead screen: button under the mouse button held down, and a respawn waiting for its chunks
    dead_press: Option<DeadButton>,
    respawn_pending: bool,
    /// hotbar and bag (`PlayerInventorySystem`)
    inventory: Inventory,
    /// block breaking (`BlockInteraction`): progress, and whether the left button is held
    break_state: BreakState,
    break_held: bool,
    /// items lying in the world
    drops: Vec<WorldDrop>,
    /// block break particles (`BlockDestroyPS` / `BlockDamagePS`)
    particles: Vec<Particle>,
    break_count: u64,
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
    /// items atlas: hotbar item icons
    items_atlas: Option<menu::IconAtlas>,
    /// modifier keys (winit): Alt drives the camera orbit and zoom, Alt and Ctrl block the hotbar scroll
    alt_held: bool,
    ctrl_held: bool,
    /// the pointer is hidden and re-centred while Alt orbits the camera
    orbit_hidden: bool,
    /// window size in pixels, from the last frame (or the test)
    viewport: (u32, u32),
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
        let items_atlas_loaded = loaded_assets
            .as_ref()
            .and_then(|a| a.texture_by_png("Art_Sprites_Items_ItemsAtlas.png").and_then(|e| menu::IconAtlas::load(&a.texture_path(e))));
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
            items_atlas: items_atlas_loaded,
            alt_held: false,
            ctrl_held: false,
            orbit_hidden: false,
            viewport: (1920, 1080),
            info_open: false,
            info_fps_now: 0,
            info_fps_avg: 0,
            info_timer: 0.0,
            info_avg_sum: 0.0,
            info_avg_n: 0,
            jump_pressed: false,
            survival: PlayerSurvival::new(),
            survival_rng: SplitMixRng(0x5EED_1DEA_0F15_1A4D),
            survival_clock: 0.0,
            survival_started: false,
            player_biome: -1,
            hp_bar: StatSmooth::new(),
            hunger_bar: StatSmooth::new(),
            freezing_bar: StatSmooth::new(),
            dead_press: None,
            respawn_pending: false,
            inventory: Inventory::new(),
            break_state: BreakState::default(),
            break_held: false,
            drops: Vec::new(),
            particles: Vec::new(),
            break_count: 0,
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

        let (pipeline, bind_group, globals_buf, outline_pipeline) = create_pipeline_resources(&device, &queue, format);
        let depth = make_depth(&device, config.width, config.height);
        let sprite = create_sprite_pipeline(&device, format);
        let char_atlas = self.assets.as_ref().and_then(|a| load_atlas(&device, &queue, &sprite, &globals_buf, a, "Art_Sprites_Player_CharFullSprite.png"));

        let tree = build_tree_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let grass = build_grass_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());
        let chat = build_chat_gfx(&device, format);
        let menu_layer = build_chat_gfx(&device, format);
        let info_layer = build_chat_gfx(&device, format);
        let hud_layer = build_chat_gfx(&device, format);
        let bars_layer = build_chat_gfx(&device, format);
        let dead_layer = build_chat_gfx(&device, format);
        let items_gpu = self.assets.as_ref().and_then(|a| load_atlas(&device, &queue, &sprite, &globals_buf, a, "Art_Sprites_Items_ItemsAtlas.png"));
        let select = build_select_gfx(&device, &queue, format, &sprite, &globals_buf, self.assets.as_ref());
        self.gfx = Some(Gfx { window, surface, device, queue, config, pipeline, bind_group, globals_buf, outline_pipeline, depth, sprite, char_atlas, items_gpu, select, tree, grass, chat: Some(chat), menu_gfx: Some(menu_layer), info_gfx: Some(info_layer), hud_gfx: Some(hud_layer), bars_gfx: Some(bars_layer), dead_gfx: Some(dead_layer) });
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
        // ApplyMove: moveDir = camRight * input.x + camForward * input.y, with the camera's flat forward
        // (-sin yaw, cos yaw) and right (cos yaw, sin yaw) of the original camera
        let mut wish = move_dir(self.yaw, fwd, right);
        let len = (wish[0] * wish[0] + wish[1] * wish[1]).sqrt();
        if len > 1.0 { wish[0] /= len; wish[1] /= len; }
        wish = [wish[0] * MOVE_SPEED, wish[1] * MOVE_SPEED];
        // a dead player neither moves nor jumps (`ApplyDeadLock`)
        let alive = !self.survival.is_dead();
        let wish = if alive { wish } else { [0.0, 0.0] };
        let jump = alive && (self.keys.contains(&KeyCode::Space) || self.jump_pressed);
        let jumped = jump && self.player.grounded;
        self.survival_start_if_needed();
        while self.accum >= FIXED_DT {
            self.accum -= FIXED_DT;
            // FixedUpdate: CheckFallHeight(IsGround) sees the velocity of the air before this step
            let _ = self.survival.check_fall_height(self.player.grounded, self.player.vel[1], self.player.pos[1], None);
            let grounded_before = self.player.grounded;
            self.player.step(&self.world, wish, jump);
            if jump && grounded_before {
                self.survival.notify_jump_for_hunger(None);
            }
        }
        self.jump_pressed = false;
        self.survival_tick(dt);
        self.block_interaction(self.survival_clock);
        self.drops_tick(dt);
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
    }

    /// `PlayerController.Initialize` survival part, run on the first physics step (spawn point = start position).
    fn survival_start_if_needed(&mut self) {
        if self.survival_started {
            return;
        }
        self.survival_started = true;
        self.survival.set_respawn_point(self.player.pos);
        self.survival.initialize(self.survival_clock, self.player.pos);
    }

    /// Per-frame survival: loading protection, biome, the hunger / regeneration / freezing loops and the bar targets.
    fn survival_tick(&mut self, dt: f32) {
        self.survival_clock += dt;
        let now = self.survival_clock;
        let pcx = (self.player.pos[0].floor() as i32).div_euclid(16);
        let pcz = (self.player.pos[2].floor() as i32).div_euclid(16);
        if self.survival.loading_damage_protection && self.cpu.contains_key(&(pcx, pcz)) {
            self.survival.loading_completed();
        }
        let biome = self.biome_at(self.player.pos);
        if biome != self.player_biome {
            self.player_biome = biome;
            self.survival.on_biome_changed(biome == FROZEN_BIOME, now);
        }
        let input = SurvivalInput { position: self.player.pos, armor: None, warming_item_active: false };
        self.survival.update(now, &input, &mut self.survival_rng);
        // Respawn waits until the chunks of the spawn point are loaded (`WaitForRelocationChunksReady`)
        if self.respawn_pending && self.spawn_chunk_loaded() {
            self.respawn_pending = false;
            self.respawn();
        }
        let s = &self.survival;
        self.hp_bar.set(s.hp as f32 / s.max_hp.max(1) as f32);
        self.hunger_bar.set(s.hunger as f32 / s.max_hunger.max(1) as f32);
        self.freezing_bar.set(s.freezing as f32 / s.max_freezing.max(1) as f32);
        self.hp_bar.tick(dt);
        self.hunger_bar.tick(dt);
        self.freezing_bar.tick(dt);
    }

    /// `GameInfoScript`: the island with the largest signed distance among the islands of the player's chunk.
    fn biome_at(&self, pos: [f32; 3]) -> i32 {
        let chunk = islands::interact::world_to_chunk_coord(pos);
        let mut idx = Vec::new();
        self.world.index.for_chunk(chunk[0], chunk[2], &mut idx);
        let mut best: Option<(f32, i32)> = None;
        for &ii in &idx {
            let isl = &self.world.index.islands[ii as usize];
            let sdf = signed_distance(isl, pos);
            if best.map_or(true, |(b, _)| sdf > b) {
                best = Some((sdf, isl.biome));
            }
        }
        best.map_or(-1, |(_, b)| b)
    }

    /// `PlayerCameraController.altHeldEffective`: Alt in the game (not in the menu, the chat or the dead screen).
    fn alt_effective(&self) -> bool {
        self.alt_held && self.hotbar_input_allowed()
    }

    /// `CanProcessHotbarInput`: the player is in the game (no menu, chat or dead screen).
    fn hotbar_input_allowed(&self) -> bool {
        !self.menu.is_open() && !self.chat.open && !self.survival.is_dead()
    }

    /// Mouse wheel. Alt held: zoom, one unit per notch within 3..30 (`OnZoomStep`). Otherwise, without Ctrl or
    /// Alt, it changes the hotbar slot (`Inv_Scroll`: a positive step selects the previous slot).
    fn wheel(&mut self, d: f32) {
        if d.abs() <= 0.01 {
            return;
        }
        if self.alt_effective() {
            self.radius = (self.radius - d.signum()).clamp(3.0, 30.0);
        } else if !self.alt_held && !self.ctrl_held && self.hotbar_input_allowed() {
            self.inventory.scroll(if d > 0.0 { 1 } else { -1 });
        }
    }

    /// Hides and centres the pointer while Alt orbits the camera; shows it again otherwise.
    fn update_orbit_cursor(&mut self) {
        let active = self.alt_effective();
        if active && !self.orbit_hidden {
            if let Some(gfx) = self.gfx.as_ref() {
                gfx.window.set_cursor_visible(false);
                let (w, h) = (gfx.config.width as f64, gfx.config.height as f64);
                let _ = gfx.window.set_cursor_position(winit::dpi::PhysicalPosition::new(w / 2.0, h / 2.0));
            }
            self.orbit_hidden = true;
        } else if !active && self.orbit_hidden {
            if let Some(gfx) = self.gfx.as_ref() {
                gfx.window.set_cursor_visible(true);
            }
            self.orbit_hidden = false;
        }
    }

    /// `PlayerCameraController.Update` while Alt is held: the pointer's movement turns the camera (0.15 degrees per
    /// pixel, pitch between -30 and 70 degrees). The pointer is re-centred, so each move is a delta.
    fn orbit_by_cursor(&mut self) {
        self.update_orbit_cursor();
        if !self.orbit_hidden {
            return;
        }
        let (w, h) = self.viewport;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let (dx, dy) = (self.cursor.0 - cx, self.cursor.1 - cy);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let sens = 0.15_f32.to_radians();
        // PlayerCameraController.Update: yaw -= delta.x and pitch -= delta.y, where Unity's delta.y is positive
        // upwards, so a move down (dy > 0 here, screen space) raises the pitch
        self.yaw -= dx as f32 * sens;
        self.pitch = (self.pitch + dy as f32 * sens).clamp((-30.0_f32).to_radians(), 70.0_f32.to_radians());
        if let Some(gfx) = self.gfx.as_ref() {
            let _ = gfx.window.set_cursor_position(winit::dpi::PhysicalPosition::new(cx, cy));
        }
    }

    /// Left button: holding it breaks the block under the pointer; releasing it stops the progress.
    fn left_mouse(&mut self, pressed: bool, now: f32) {
        self.break_held = pressed;
        if pressed {
            self.break_state.on_left_press(now);
        } else {
            self.break_state.on_left_release();
            self.break_state.force_stop();
        }
    }

    /// Camera (left-handed like Unity): eye position and view-projection matrix for a window of w x h pixels.
    fn camera_view_proj(&self, w: u32, h: u32) -> (Vec3, Mat4) {
        let target = Vec3::new(self.player.pos[0], self.player.pos[1] + 1.0, self.player.pos[2]);
        let cam = camera_eye(target, self.yaw, self.pitch, self.radius);
        let view = glam::camera::lh::view::look_at_mat4(cam, target, Vec3::Y);
        let proj = glam::camera::lh::proj::directx::perspective(45.0_f32.to_radians(), w as f32 / h as f32, 0.3, self.settings.far_plane);
        (cam, proj * view)
    }

    /// `TryGetTargetPoint`: the first solid block on the ray from the camera through the pointer.
    fn pick_block(&self) -> Option<BlockHit> {
        let (w, h) = self.viewport;
        if w == 0 || h == 0 {
            return None;
        }
        let (cam, vp) = self.camera_view_proj(w, h);
        let ndc_x = 2.0 * self.cursor.0 as f32 / w as f32 - 1.0;
        let ndc_y = 1.0 - 2.0 * self.cursor.1 as f32 / h as f32;
        let far = vp.inverse().project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        let dir = (far - cam).normalize_or_zero();
        raycast_blocks(&self.world, cam, dir, interact::RAY_LENGTH)
    }

    /// `BlockInteraction` per frame while the left button is held: damage the target, break it when it is gone.
    fn block_interaction(&mut self, now: f32) {
        if !self.break_held || self.chat.open || self.survival.is_dead() {
            return;
        }
        let Some(hit) = self.pick_block() else { return };
        if !interact::is_within_reach(self.player.pos, hit.point) {
            return;
        }
        let block = self.world.block(hit.pos[0], hit.pos[1], hit.pos[2]);
        let (tool, ability) = match self.inventory.active_item() {
            Some(def) => (tool_of(def.tool_type), items::tool_ability_for_item(def)),
            None => (interact::ToolType::Hand, interact::ability_for_tool_type(interact::ToolType::Hand)),
        };
        let outcome = interact::break_block_tick(
            &mut self.break_state,
            &interact::NoStructures,
            interact::BreakInput { now, is_creative: false, current_tool: tool, current_ability: ability, target_block: block, new_pos: hit.pos },
        );
        // SpawnBlockFx: the particles show the icon of the item the block gives for the held tool
        // (`cachedItemDef`); with no such item nothing is spawned (`hasCachedVisual` false)
        let item_tool = self.inventory.active_item().map_or(items::ToolType::Hand, |def| def.tool_type);
        let visual = items::try_get_block_tool(block as i32, item_tool);
        match outcome {
            BreakOutcome::Damaged { .. } => {
                if let Some(def) = visual {
                    self.block_fx(hit.pos, def.atlas_pos, DAMAGE);
                }
            }
            BreakOutcome::Broken { spawn_drops, .. } => {
                if let Some(def) = visual {
                    self.block_fx(hit.pos, def.atlas_pos, DESTROY);
                }
                self.break_block(hit.pos, block, spawn_drops);
            }
            _ => {}
        }
    }

    /// One burst of block particles at the centre of the block at `pos` (`DestroyObjScript` prefab instance).
    fn block_fx(&mut self, pos: [i32; 3], cell: (i32, i32), style: particles::Style) {
        let centre = [pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5];
        particles::spawn(&mut self.particles, style, centre, cell, &mut self.break_count);
    }

    /// `GrassGPUManager.RemoveAtWorld`: one grass tuft goes when its block is removed. The tuft of the block's own
    /// cell first, then the tufts of the eight cells around it, then the nearest one within a block. The chunk's
    /// grass is rebuilt from the kept instances.
    fn remove_grass_at(&mut self, wx: i32, wz: i32) {
        let owner = (wx.div_euclid(16), wz.div_euclid(16));
        let mut keys: Vec<(i32, i32)> = vec![owner];
        for dz in -1..=1 {
            for dx in -1..=1 {
                let k = (owner.0 + dx, owner.1 + dz);
                if k != owner && self.cpu.contains_key(&k) {
                    keys.push(k);
                }
            }
        }
        let cell_of = |g: &[f32], i: usize| (g[i * INSTANCE_FLOATS].floor() as i32, g[i * INSTANCE_FLOATS + 2].floor() as i32);
        let count = |c: &ChunkCpu| c.grass.len() / INSTANCE_FLOATS;
        let mut found: Option<((i32, i32), usize)> = None;
        // the cell itself, then the cells around it (the owner chunk first)
        'cells: for (dx, dz) in std::iter::once((0, 0)).chain((-1..=1).flat_map(|z| (-1..=1).map(move |x| (x, z))).filter(|&(x, z)| (x, z) != (0, 0))) {
            for k in &keys {
                let Some(c) = self.cpu.get(k) else { continue };
                if let Some(i) = (0..count(c)).find(|&i| cell_of(&c.grass, i) == (wx + dx, wz + dz)) {
                    found = Some((*k, i));
                    break 'cells;
                }
            }
        }
        if found.is_none() {
            // the nearest tuft within one block of the block's centre (squared distance <= 1)
            let mut best = 1.0_f32;
            for k in &keys {
                let Some(c) = self.cpu.get(k) else { continue };
                for i in 0..count(c) {
                    let g = &c.grass[i * INSTANCE_FLOATS..];
                    let (dx, dz) = (g[0] - (wx as f32 + 0.5), g[2] - (wz as f32 + 0.5));
                    let d2 = dx * dx + dz * dz;
                    if d2 <= best {
                        best = d2;
                        found = Some((*k, i));
                    }
                }
            }
        }
        if let Some((k, i)) = found {
            if let Some(c) = self.cpu.get_mut(&k) {
                let at = i * INSTANCE_FLOATS;
                c.grass.drain(at..at + INSTANCE_FLOATS);
            }
            self.grass_chunks.remove(&k);
        }
    }

    /// A block is removed: the world copy changes, its drops spawn, and the meshes of the chunks it touches rebuild.
    fn break_block(&mut self, pos: [i32; 3], block: u8, spawn_drops: bool) {
        let changed = self.world.set_block(pos[0], pos[1], pos[2], 0);
        self.remove_grass_at(pos[0], pos[2]);
        if spawn_drops {
            let chunk = [pos[0].div_euclid(16), 0, pos[2].div_euclid(16)];
            let local = [pos[0].rem_euclid(16), pos[1], pos[2].rem_euclid(16)];
            for g in drops::generate_block_drops(self.world.seed, chunk, local, block, false, None) {
                let mut d = WorldDrop::spawn(g.item, g.count, block, g.origin);
                d.born = self.anim_time;
                self.drops.push(d);
            }
        }
        for (cx, cz) in changed {
            self.remesh_chunk(cx, cz);
        }
    }

    /// Rebuilds a loaded chunk's terrain mesh from the edited world (trees and grass are kept as they were).
    fn remesh_chunk(&mut self, cx: i32, cz: i32) {
        let (verts, idx) = match self.world.chunk(cx, cz) {
            Some(c) => {
                let m = mesh_chunk(&c.types, cx, cz, |x, y, z| self.world.block(x, y, z));
                (m.vertices, m.indices)
            }
            None => (Vec::new(), Vec::new()),
        };
        if let Some(cc) = self.cpu.get_mut(&(cx, cz)) {
            cc.verts = verts;
            cc.idx = idx;
        }
        self.dirty.insert(region_of((cx, cz)));
    }

    /// Drops fall, wait out their cooldown, and the player takes the ones in reach while the inventory has room.
    fn drops_tick(&mut self, dt: f32) {
        for d in self.drops.iter_mut() {
            d.step(&self.world, dt);
        }
        particles::step_all(&mut self.particles, &self.world, dt);
        let feet = self.player.pos;
        let mut i = 0;
        while i < self.drops.len() {
            let d = self.drops[i];
            if d.expired() {
                self.drops.swap_remove(i);
                continue;
            }
            if d.in_pickup_range(feet) {
                let left = self.inventory.add(d.item, d.count);
                if left == 0 {
                    self.drops.swap_remove(i);
                    continue;
                }
                self.drops[i].count = left;
            }
            i += 1;
        }
    }

    /// The target outline (`BlockSelectTexture`): on the block under the pointer while it is in reach.
    /// The selection (`PlayerBlockSelectionNet` cube, scale 1.05, `BlockSelectionMat`) on the block under the pointer
    /// while it is in reach.
    fn build_outline(&self) -> Option<(wgpu::Buffer, u32)> {
        if !self.hotbar_input_allowed() {
            return None;
        }
        let hit = self.pick_block()?;
        if !interact::is_within_reach(self.player.pos, hit.point) {
            return None;
        }
        let verts = selection_verts(hit.pos, hit.normal);
        if verts.is_empty() {
            return None;
        }
        let gfx = self.gfx.as_ref()?;
        let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
        Some((vb, verts.len() as u32))
    }

    /// The drops as one vertex and index buffer (cubes of their block, `DROP_HALF` each side).
    /// The drops as billboard quads of their item icon (`DropMaterial` on the drop's quad, 0.25 world units):
    /// the stack of two or more shows the next cell to the right (`DropDataScript.StackMaterial`).
    fn build_drops(&self) -> Option<(wgpu::Buffer, u32)> {
        let verts = self.drop_verts();
        if verts.is_empty() {
            return None;
        }
        let gfx = self.gfx.as_ref()?;
        let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
        Some((vb, verts.len() as u32))
    }

    /// The six vertices of every drop (see `build_drops`).
    fn drop_verts(&self) -> Vec<SVert> {
        let mut verts: Vec<SVert> = Vec::with_capacity(self.drops.len() * 6);
        for d in &self.drops {
            let Some(def) = items::try_get_by_index(d.item) else { continue };
            let cell = (def.atlas_pos.0 + (d.count >= 2) as i32, def.atlas_pos.1);
            push_icon_quad(&mut verts, d.pos, DROP_HALF, cell, drop_glow(d.born, self.anim_time));
        }
        verts
    }

    /// The block particles as billboard quads for the sprite pipeline: each one shows its item's icon cell
    /// (16 px cell of the items atlas, counted from the bottom like the Unity coordinates) and shrinks over its life.
    fn build_particles(&self) -> Option<(wgpu::Buffer, u32)> {
        let verts = self.build_particle_verts();
        if verts.is_empty() {
            return None;
        }
        let gfx = self.gfx.as_ref()?;
        let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&verts), usage: wgpu::BufferUsages::VERTEX });
        Some((vb, verts.len() as u32))
    }

    /// The six vertices of every particle that still has a size (see `build_particles`).
    fn build_particle_verts(&self) -> Vec<SVert> {
        let mut verts: Vec<SVert> = Vec::with_capacity(self.particles.len() * 6);
        for p in &self.particles {
            let h = p.current_size() * 0.5;
            if h > 0.0 {
                push_particle_quad(&mut verts, p.pos, h);
            }
        }
        verts
    }

    fn spawn_chunk_loaded(&self) -> bool {
        let sp = self.survival.spawn_point;
        let c = ((sp[0].floor() as i32).div_euclid(16), (sp[2].floor() as i32).div_euclid(16));
        self.cpu.contains_key(&c)
    }

    /// Mouse on the dead screen: a press over a button arms it, a release over the same button presses it
    /// (`Button.onClick`). A disabled Respawn does not arm.
    fn dead_mouse(&mut self, pressed: bool) {
        let Some(gfx) = self.gfx.as_ref() else { return };
        let (w, h) = (gfx.config.width as f32, gfx.config.height as f32);
        let k = w * self.settings.ui_scale / 1920.0;
        let hit = dead_screen::hit(w, h, k, self.cursor.0 as f32, self.cursor.1 as f32);
        if pressed {
            let respawn_pending = self.respawn_pending;
            self.dead_press = hit.filter(|b| *b != DeadButton::Respawn || !respawn_pending);
        } else if let Some(armed) = self.dead_press.take() {
            if hit == Some(armed) {
                match armed {
                    DeadButton::Respawn => self.respawn_pending = true,
                    DeadButton::Exit => self.quit = true,
                }
            }
        }
    }

    /// The dead screen (`Dead` canvas): rebuilt when its state changes, drawn only while the player is dead.
    fn prepare_dead(&mut self, win_w: u32, win_h: u32) {
        let k = win_w as f32 * self.settings.ui_scale / 1920.0;
        let dead = self.survival.is_dead();
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(dg) = gfx.dead_gfx.as_mut() else { return };
        if !dead {
            dg.bind_group = None;
            dg.key.clear();
            return;
        }
        let hover = dead_screen::hit(win_w as f32, win_h as f32, k, self.cursor.0 as f32, self.cursor.1 as f32);
        let pressed = self.dead_press;
        let respawn_enabled = !self.respawn_pending;
        let key = format!("{win_w}x{win_h}|{k}|{hover:?}|{pressed:?}|{respawn_enabled}");
        if key != dg.key {
            dg.key = key;
            dg.bind_group = None;
            let Some(mg) = gfx.menu_gfx.as_mut() else { return };
            let Some(font) = mg.font.as_ref() else { return };
            let bmp = dead_screen::build(font, &mut mg.cache, win_w, win_h, k, hover, pressed, respawn_enabled);
            let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
            let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dead"),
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
            dg.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dead bg"),
                layout: &dg.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&dg.sampler) },
                ],
            }));
            dg.tex_w = win_w;
            dg.tex_h = win_h;
        }
        if dg.bind_group.is_some() {
            let quad = pixel_quad(win_w, win_h, 0.0, 0.0, win_w as f32, win_h as f32);
            gfx.queue.write_buffer(&dg.vb, 0, bytemuck::cast_slice(&quad));
        }
    }

    /// `PlayerController.Respawn` (dead screen): back to the spawn point, full HP and hunger.
    fn respawn(&mut self) {
        if !self.survival.is_dead() {
            return;
        }
        let sp = self.survival.resolve_respawn_position(self.player.pos);
        self.player = Player::new(sp);
        self.survival.finish_respawn(self.survival_clock);
    }

    fn render(&mut self) {
        let (w, h) = match &self.gfx { Some(g) => (g.config.width, g.config.height), None => return };
        if w == 0 || h == 0 { return; }
        self.viewport = (w, h);
        self.prepare_chat(w, h);
        self.prepare_menu(w, h);
        self.prepare_info(w, h);
        self.prepare_hud(w, h);
        self.prepare_dead(w, h);
        self.prepare_bars(w, h);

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
        let (cam, vp) = self.camera_view_proj(w, h);
        let planes = frustum_planes(vp.to_cols_array_2d());

        // player marker
        self.update_player_marker();
        let sprite_vb = self.build_player_sprite();
        let drop_buf = self.build_drops();
        let outline_buf = self.build_outline();
        let particle_buf = self.build_particles();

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
            // drops and block particles: billboards of the items atlas (sprite pipeline, depth tested)
            if let Some(ig) = &gfx.items_gpu {
                pass.set_pipeline(&gfx.sprite.pipeline);
                pass.set_bind_group(0, &ig.bind_group, &[]);
                for (vb, count) in drop_buf.iter().chain(particle_buf.iter()) {
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.draw(0..*count, 0..1);
                }
                pass.set_pipeline(&gfx.pipeline);
                pass.set_bind_group(0, &gfx.bind_group, &[]);
            }
            if let (Some((vb, count)), Some(sel)) = (&outline_buf, &gfx.select) {
                pass.set_pipeline(&sel.pipeline);
                pass.set_bind_group(0, &sel.atlas.bind_group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..*count, 0..1);
                pass.set_pipeline(&gfx.pipeline);
                pass.set_bind_group(0, &gfx.bind_group, &[]);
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
            if let Some(bg_layer) = &gfx.bars_gfx {
                if let Some(bg) = &bg_layer.bind_group {
                    pass.set_pipeline(&bg_layer.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, bg_layer.vb.slice(..));
                    pass.draw(0..6, 0..1);
                }
            }
            if let Some(dg) = &gfx.dead_gfx {
                if let Some(bg) = &dg.bind_group {
                    pass.set_pipeline(&dg.pipeline);
                    pass.set_bind_group(0, bg, &[]);
                    pass.set_vertex_buffer(0, dg.vb.slice(..));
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
                println!("survival: hp {}/{}, hunger {}/{}, freezing {}/{}, biome {}, dead {}",
                    self.survival.hp, self.survival.max_hp, self.survival.hunger, self.survival.max_hunger, self.survival.freezing, self.survival.max_freezing, self.player_biome, self.survival.is_dead());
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

    /// The hotbar: rebuilt when the window, the canvas scale, the active slot or the contents change.
    fn prepare_hud(&mut self, win_w: u32, win_h: u32) {
        let k = win_w as f32 * self.settings.ui_scale / 1920.0;
        let active = self.inventory.active_slot();
        let contents: Vec<Option<hud::SlotItem>> = (0..hud::SLOTS)
            .map(|i| {
                self.inventory.slot(i).and_then(|s| {
                    items::try_get_by_index(s.item).map(|d| hud::SlotItem {
                        atlas_pos: d.atlas_pos,
                        count: s.count,
                        show_count: !matches!(d.class, items::ItemClass::Tool) && s.count > 1,
                    })
                })
            })
            .collect();
        let key = format!("{win_w}x{win_h}|{k}|{active}|{contents:?}");
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(hg) = gfx.hud_gfx.as_mut() else { return };
        let Some(atlas) = self.hud_atlas.as_ref() else { return };
        if key != hg.key {
            hg.key = key;
            hg.bind_group = None;
            let (font, cache) = match gfx.menu_gfx.as_mut() {
                Some(mg) => (mg.font.as_ref(), Some(&mut mg.cache)),
                None => (None, None),
            };
            let bmp = match cache {
                Some(cache) => hud::build(atlas, self.items_atlas.as_ref(), font, cache, win_w, win_h, k, active, &contents),
                None => {
                    let mut local = GlyphCache::default();
                    hud::build(atlas, self.items_atlas.as_ref(), None, &mut local, win_w, win_h, k, active, &contents)
                }
            };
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
    /// Stat bars (HP, hunger, freezing): a strip texture rebuilt every frame, since the wave moves with time.
    fn prepare_bars(&mut self, win_w: u32, win_h: u32) {
        let k = win_w as f32 * self.settings.ui_scale / 1920.0;
        let t = self.start.elapsed().as_secs_f32();
        // freezing shows while it is above zero, alive and not creative (`UpdateFreezingUiVisibility`)
        let freezing_shown = !self.survival.is_dead() && self.survival.freezing > 0;
        let (hp, hunger) = (self.hp_bar.cur, self.hunger_bar.cur);
        let freezing = if freezing_shown { self.freezing_bar.cur } else { 0.0 };
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(bg) = gfx.bars_gfx.as_mut() else { return };
        let (strip, bmp) = hud::bars(win_w, win_h, k, t, hp, hunger, freezing);
        if bg.tex.is_none() || bg.tex_w != bmp.width || bg.tex_h != bmp.height {
            let size = wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 };
            let tex = gfx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bars"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            bg.bind_group = Some(gfx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bars bg"),
                layout: &bg.bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&bg.sampler) },
                ],
            }));
            bg.tex = Some(tex);
            bg.tex_w = bmp.width;
            bg.tex_h = bmp.height;
        }
        if let Some(tex) = &bg.tex {
            gfx.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &bmp.rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bmp.width * 4), rows_per_image: Some(bmp.height) },
                wgpu::Extent3d { width: bmp.width, height: bmp.height, depth_or_array_layers: 1 },
            );
        }
        let quad = pixel_quad(win_w, win_h, strip.x as f32, strip.y as f32, strip.w as f32, strip.h as f32);
        gfx.queue.write_buffer(&bg.vb, 0, bytemuck::cast_slice(&quad));
    }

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

fn create_pipeline_resources(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> (wgpu::RenderPipeline, wgpu::BindGroup, wgpu::Buffer, wgpu::RenderPipeline) {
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
    // target outline: the same globals and layout, a flat white colour
    let outline_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("outline"), source: wgpu::ShaderSource::Wgsl(OUTLINE_WGSL.into()) });
    let outline_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("outline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &outline_shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x2, 3 => Float32x2],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &outline_shader,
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
    (pipeline, bind_group, globals_buf, outline_pipeline)
}

/// Target outline: flat white. Its globals are the first field of the chunk globals (the view-projection matrix).
const OUTLINE_WGSL: &str = r#"
struct Globals {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
struct VsOut {
    @builtin(position) pos: vec4<f32>,
};
@vertex
fn vs_main(@location(0) p: vec3<f32>, @location(1) face: f32, @location(2) uv: vec2<f32>, @location(3) tile: vec2<f32>) -> VsOut {
    var o: VsOut;
    o.pos = g.view_proj * vec4<f32>(p, 1.0);
    return o;
}
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
"#;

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
    let c = |ox: f32, oy: f32, u: f32, v: f32| SVert { pivot, off: [ox, oy], texel: [u, v], light: 1.0, glow: 0.0 };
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
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Float32, 4 => Float32],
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
                            if let Some(i) = digit_slot(code) {
                                self.inventory.set_active(i);
                            }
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
                } else if self.survival.is_dead() && button == MouseButton::Left {
                    self.dead_mouse(state == ElementState::Pressed);
                } else if button == MouseButton::Left {
                    self.left_mouse(state == ElementState::Pressed, self.survival_clock);
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.alt_held = m.state().alt_key();
                self.ctrl_held = m.state().control_key();
                self.update_orbit_cursor();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                if self.menu.is_open() {
                    self.menu_drag();
                } else if self.alt_effective() {
                    self.orbit_by_cursor();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta { MouseScrollDelta::LineDelta(_, y) => y, MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0 };
                self.wheel(d);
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
    let cam = camera_eye(target, yaw, pitch, radius);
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
    let (pipeline, bind_group, globals_buf, outline_pipeline) = create_pipeline_resources(&device, &queue, format);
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
    tex: Option<wgpu::Texture>,
}

/// A block hit by the pick ray: the block, the normal of the face entered, and the hit point.
#[derive(Clone, Copy, Debug)]
struct BlockHit {
    pos: [i32; 3],
    normal: [i32; 3],
    point: [f32; 3],
}

/// Amanatides-Woo voxel walk: the first solid block within `max_t` along `dir`.
fn raycast_blocks(world: &World, origin: Vec3, dir: Vec3, max_t: f32) -> Option<BlockHit> {
    if dir == Vec3::ZERO {
        return None;
    }
    let o = origin.to_array();
    let d = dir.to_array();
    let mut voxel = [o[0].floor() as i32, o[1].floor() as i32, o[2].floor() as i32];
    let mut step = [0i32; 3];
    let mut t_max = [f32::INFINITY; 3];
    let mut t_delta = [f32::INFINITY; 3];
    for a in 0..3 {
        if d[a] > 0.0 {
            step[a] = 1;
            t_max[a] = (voxel[a] as f32 + 1.0 - o[a]) / d[a];
            t_delta[a] = 1.0 / d[a];
        } else if d[a] < 0.0 {
            step[a] = -1;
            t_max[a] = (o[a] - voxel[a] as f32) / -d[a];
            t_delta[a] = -1.0 / d[a];
        }
    }
    let mut normal = [0i32; 3];
    let mut t = 0.0f32;
    loop {
        if blocks::is_solid(world.block(voxel[0], voxel[1], voxel[2])) {
            return Some(BlockHit { pos: voxel, normal, point: (origin + dir * t).to_array() });
        }
        let a = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        t = t_max[a];
        if t > max_t {
            return None;
        }
        t_max[a] += t_delta[a];
        voxel[a] += step[a];
        normal = [0; 3];
        normal[a] = -step[a];
    }
}

/// The interaction tool of an item's tool type (the two enums list the same tools).
fn tool_of(t: items::ToolType) -> interact::ToolType {
    match t {
        items::ToolType::None => interact::ToolType::None,
        items::ToolType::Hand => interact::ToolType::Hand,
        items::ToolType::Pickaxe => interact::ToolType::Pickaxe,
        items::ToolType::Axe => interact::ToolType::Axe,
        items::ToolType::Shovel => interact::ToolType::Shovel,
    }
}

/// Hotbar keys 1..8.
fn digit_slot(code: KeyCode) -> Option<usize> {
    match code {
        KeyCode::Digit1 => Some(0),
        KeyCode::Digit2 => Some(1),
        KeyCode::Digit3 => Some(2),
        KeyCode::Digit4 => Some(3),
        KeyCode::Digit5 => Some(4),
        KeyCode::Digit6 => Some(5),
        KeyCode::Digit7 => Some(6),
        KeyCode::Digit8 => Some(7),
        _ => None,
    }
}

/// The selection cube grows the block by this much on every side (`BlockSelection` cube, scale 1.05).
const SELECTION_GROW: f32 = 0.025;

/// The face of the selection cube of the block at `pos` that the pointer is on (`normal` is the outward normal of
/// the hit face; the original shows the texture only on the face whose normal index is `_NormalIndex`, set from the
/// hit normal in `BlockInteraction`): two triangles with the face UV (0..1 over the face).
fn selection_verts(pos: [i32; 3], normal: [i32; 3]) -> Vec<SelVert> {
    let p = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    let lo = [p[0] - SELECTION_GROW, p[1] - SELECTION_GROW, p[2] - SELECTION_GROW];
    let hi = [p[0] + 1.0 + SELECTION_GROW, p[1] + 1.0 + SELECTION_GROW, p[2] + 1.0 + SELECTION_GROW];
    let mut out = Vec::with_capacity(36);
    for a in 0..3 {
        let (b, c) = ((a + 1) % 3, (a + 2) % 3);
        if normal[a] == 0 {
            continue;
        }
        // the face on the side the normal points to
        let fixed = if normal[a] > 0 { hi[a] } else { lo[a] };
        {
            let corner = |u: f32, v: f32| {
                let mut q = [0.0f32; 3];
                q[a] = fixed;
                q[b] = lo[b] + u * (hi[b] - lo[b]);
                q[c] = lo[c] + v * (hi[c] - lo[c]);
                SelVert { pos: q, uv: [u, v] }
            };
            let quad = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
            for i in [0usize, 1, 2, 0, 2, 3] {
                out.push(quad[i]);
            }
        }
    }
    out
}

/// The selection pipeline (`select.wgsl`) and its texture, bound with the sprite layout (globals and texture).
fn build_select_gfx(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, sprite: &SpriteGpu, globals_buf: &wgpu::Buffer, assets: Option<&Assets>) -> Option<SelectGfx> {
    let atlas = load_atlas(device, queue, sprite, globals_buf, assets?, "Art_Sprites_World_Selection_BlockSelectTexture.png")?;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("select"), source: wgpu::ShaderSource::Wgsl(include_str!("../select.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sprite.bgl)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("select pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SelVert>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        // the cube is a little larger than the block, so its faces in front of the block pass the depth test
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    Some(SelectGfx { pipeline, atlas })
}

/// A block break particle: a billboard quad of half size `h` drawn as the original's pale 2 x 2 tone square (the
/// negative `texel.x` marks it for `sprite.wgsl`; `texel` is (-1 - u, v) over the quad).
fn push_particle_quad(out: &mut Vec<SVert>, pivot: [f32; 3], h: f32) {
    let c = [([-h, -h], [-1.0, 0.0]), ([h, -h], [-2.0, 0.0]), ([h, h], [-2.0, 1.0]), ([-h, h], [-1.0, 1.0])];
    for i in [0usize, 1, 2, 0, 2, 3] {
        out.push(SVert { pivot, off: c[i].0, texel: c[i].1, light: 1.0, glow: 0.0 });
    }
}

/// A billboard quad of half size `h` at `pivot`, showing the 16 px icon cell `cell` of the items atlas
/// (cells count from the bottom, like the Unity coordinates). Two triangles, six vertices.
fn push_icon_quad(out: &mut Vec<SVert>, pivot: [f32; 3], h: f32, cell: (i32, i32), glow: f32) {
    let s = hud::ITEM_CELL as f32;
    let (x0, y0) = (cell.0 as f32 * s, cell.1 as f32 * s);
    let (x1, y1) = (x0 + s - 0.001, y0 + s - 0.001);
    let c = [([-h, -h], [x0, y0]), ([h, -h], [x1, y0]), ([h, h], [x1, y1]), ([-h, h], [x0, y1])];
    for i in [0usize, 1, 2, 0, 2, 3] {
        out.push(SVert { pivot, off: c[i].0, texel: c[i].1, light: 1.0, glow });
    }
}

/// `ApplyMove`: the move direction on the ground for the input `(right, fwd)` (D and W are positive), taken from the
/// camera's flat forward (-sin yaw, cos yaw) and right (cos yaw, sin yaw) of the original camera.
fn move_dir(yaw: f32, fwd: f32, right: f32) -> [f32; 2] {
    let (sy, cy) = yaw.sin_cos();
    [right * cy - fwd * sy, right * sy + fwd * cy]
}

/// The camera position of `PlayerCameraController.BuildOffsetFromAngles`: the follow offset
/// (r sin(yaw) cos(pitch), r sin(pitch), -r cos(yaw) cos(pitch)) from the target.
fn camera_eye(target: Vec3, yaw: f32, pitch: f32, radius: f32) -> Vec3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    target + Vec3::new(radius * sy * cp, radius * sp, -radius * cy * cp)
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
    ChatGfx { pipeline, bgl, sampler, vb, font, cache: Default::default(), key: String::new(), bind_group: None, tex_w: 0, tex_h: 0, tex: None }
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

/// In-process checks of the play rules: they call the same methods as the window events, with the game time and
/// the viewport passed in (no window, no rendering).
#[cfg(test)]
mod play_tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn app() -> App {
        let mut a = App::new();
        a.viewport = (1920, 1080);
        a.cursor = (960.0, 540.0);
        a.radius = 15.0;
        // let the player fall onto the ground, as in the window
        let world = a.world.clone();
        for _ in 0..240 {
            a.player.step(&world, [0.0, 0.0], false);
        }
        a
    }

    #[test]
    fn the_player_settles_on_the_ground_and_the_centre_pointer_reaches_a_block() {
        let a = app();
        assert!(a.player.grounded, "the player stands on the ground at {:?}", a.player.pos);
        let hit = a.pick_block().expect("a block under the centre pointer");
        assert!(interact::is_within_reach(a.player.pos, hit.point), "distance is too big: {hit:?}");
    }

    #[test]
    fn the_target_outline_and_the_break_particles_are_made() {
        let mut a = app();
        let hit = a.pick_block().expect("a block");
        // the selection: only the hovered face, two triangles, slightly larger than the block, with the face UV
        let verts = selection_verts(hit.pos, [0, 1, 0]);
        assert_eq!(verts.len(), 6);
        assert!(verts.iter().all(|v| (v.pos[1] - (hit.pos[1] as f32 + 1.025)).abs() < 1e-5), "the top face");
        let lo = verts.iter().map(|v| v.pos).fold([f32::MAX; 3], |m, p| [m[0].min(p[0]), m[1].min(p[1]), m[2].min(p[2])]);
        let hi = verts.iter().map(|v| v.pos).fold([f32::MIN; 3], |m, p| [m[0].max(p[0]), m[1].max(p[1]), m[2].max(p[2])]);
        for k in [0usize, 2] {
            assert!((lo[k] - (hit.pos[k] as f32 - 0.025)).abs() < 1e-5 && (hi[k] - (hit.pos[k] as f32 + 1.025)).abs() < 1e-5);
        }
        // the face on the negative side of an axis
        let west = selection_verts(hit.pos, [-1, 0, 0]);
        assert!(west.iter().all(|v| (v.pos[0] - (hit.pos[0] as f32 - 0.025)).abs() < 1e-5));
        // the destroy burst: 30 particles at the block centre, each with the item's icon cell
        a.block_fx(hit.pos, (2, 5), DESTROY);
        assert_eq!(a.particles.len(), 30);
        assert!(a.particles.iter().all(|p| p.cell == (2, 5)));
        // the damage puff adds 30 more, each shorter lived
        a.block_fx(hit.pos, (2, 5), DAMAGE);
        assert_eq!(a.particles.len(), 60);
        // the quads: six vertices per particle that is still visible
        let verts = a.build_particle_verts();
        assert_eq!(verts.len(), 60 * 6);
    }


    #[test]
    fn breaking_a_block_takes_the_grass_tuft_of_its_cell() {
        let mut a = app();
        a.cpu.clear();
        let mut grass = Vec::new();
        for (x, z) in [(1.2f32, 1.3f32), (5.2, 5.3), (9.2, 9.3)] {
            let mut inst = [0.0f32; INSTANCE_FLOATS];
            inst[0] = x;
            inst[1] = 70.0;
            inst[2] = z;
            grass.extend_from_slice(&inst);
        }
        a.cpu.insert((0, 0), ChunkCpu { verts: Vec::new(), idx: Vec::new(), trees: Vec::new(), grass, birth: None });
        a.remove_grass_at(5, 5);
        let left = &a.cpu[&(0, 0)].grass;
        assert_eq!(left.len() / INSTANCE_FLOATS, 2, "one tuft is removed");
        let cells: Vec<(i32, i32)> = left.chunks(INSTANCE_FLOATS).map(|g| (g[0].floor() as i32, g[2].floor() as i32)).collect();
        assert_eq!(cells, vec![(1, 1), (9, 9)], "the tuft of the broken cell is the one gone");
        // a broken block with no tuft around it takes nothing
        a.remove_grass_at(40, 40);
        assert_eq!(a.cpu[&(0, 0)].grass.len() / INSTANCE_FLOATS, 2);
    }

    #[test]
    fn a_drop_is_an_icon_quad_and_a_stack_shows_the_next_cell() {
        let a = app();
        let def = items::all_definitions().find(|d| d.atlas_pos != (0, 0) && !d.name.is_empty()).expect("an item with an icon");
        let (cx, cy) = (def.atlas_pos.0 as f32 * 16.0, def.atlas_pos.1 as f32 * 16.0);
        let mut b = a;
        b.drops.clear();
        b.drops.push(WorldDrop::spawn(def.item_type as i32, 1, 0, [0.5, 5.0, 0.5]));
        let single = b.drop_verts();
        assert_eq!(single.len(), 6);
        assert_eq!(single[0].texel, [cx, cy]);
        assert!((single[0].off[0] + DROP_HALF).abs() < 1e-6, "a quad of 0.25 units");
        b.drops[0].count = 2;
        let stack = b.drop_verts();
        assert_eq!(stack[0].texel, [cx + 16.0, cy], "a stack shows the next cell");
    }

    #[test]
    fn the_camera_eye_and_the_move_direction_are_the_original_ones() {
        // BuildOffsetFromAngles: at yaw 90 degrees the camera sits on +x and W walks towards -x (the camera's forward)
        let t = Vec3::ZERO;
        let eye = camera_eye(t, 90.0f32.to_radians(), 0.0, 10.0);
        assert!((eye.x - 10.0).abs() < 1e-4 && eye.z.abs() < 1e-4, "eye {eye:?}");
        let w = move_dir(90.0f32.to_radians(), 1.0, 0.0);
        assert!((w[0] + 1.0).abs() < 1e-5 && w[1].abs() < 1e-5, "W {w:?}");
        // D is the camera's right: (cos yaw, sin yaw) = (0, 1) at yaw 90
        let d = move_dir(90.0f32.to_radians(), 0.0, 1.0);
        assert!(d[0].abs() < 1e-5 && (d[1] - 1.0).abs() < 1e-5, "D {d:?}");
        // at yaw 0 the camera is behind (-z) and W walks towards +z
        let w0 = move_dir(0.0, 1.0, 0.0);
        assert!(w0[0].abs() < 1e-6 && (w0[1] - 1.0).abs() < 1e-6);
    }

    /// Total count of everything in the inventory.
    fn inventory_total(a: &App) -> i32 {
        (0..islands::inventory::TOTAL_SLOTS).filter_map(|i| a.inventory.slot(i)).map(|s| s.count).sum()
    }

    /// Holds the left button until the block under the pointer is gone (or 60 s of game time pass).
    fn break_target(a: &mut App, hit: BlockHit) -> bool {
        a.left_mouse(true, a.survival_clock);
        for _ in 0..3600 {
            if a.world.block(hit.pos[0], hit.pos[1], hit.pos[2]) == 0 {
                break;
            }
            a.survival_clock += DT;
            a.block_interaction(a.survival_clock);
            a.drops_tick(DT);
        }
        a.left_mouse(false, a.survival_clock);
        a.world.block(hit.pos[0], hit.pos[1], hit.pos[2]) == 0
    }

    #[test]
    fn holding_left_breaks_the_block_under_the_pointer_and_its_drops_are_picked_up() {
        let mut a = app();
        let hit = a.pick_block().expect("a block under the pointer");
        assert!(interact::is_within_reach(a.player.pos, hit.point), "target out of reach: {hit:?}");
        assert!(blocks::is_solid(a.world.block(hit.pos[0], hit.pos[1], hit.pos[2])));
        assert!(break_target(&mut a, hit), "the block was not broken");
        assert!(a.particles.len() >= 30, "the break burst is made: {}", a.particles.len());
        assert!(!a.drops.is_empty(), "breaking spawned no drops");
        let dropped: i32 = a.drops.iter().map(|d| d.count).sum();
        let before = inventory_total(&a);
        // walk over the drops: they are taken once their cooldown is over
        for _ in 0..600 {
            let Some(d) = a.drops.first().copied() else { break };
            a.player = Player::new([d.pos[0], d.pos[1] - 1.0, d.pos[2]]);
            a.survival_clock += DT;
            a.drops_tick(DT);
        }
        assert!(a.drops.is_empty(), "drops left lying: {:?}", a.drops.len());
        assert_eq!(inventory_total(&a) - before, dropped);
    }

    #[test]
    fn a_broken_block_stays_broken_after_its_chunk_is_forgotten() {
        let mut a = app();
        let hit = a.pick_block().expect("a block under the pointer");
        assert!(break_target(&mut a, hit));
        a.world.forget_far(100, 100, 0);
        assert_eq!(a.world.block(hit.pos[0], hit.pos[1], hit.pos[2]), 0);
    }

    #[test]
    fn alt_orbit_turns_the_camera_0_15_degrees_per_pixel_and_clamps_the_pitch() {
        let mut a = app();
        a.alt_held = true;
        let (yaw0, pitch0) = (a.yaw, a.pitch);
        a.update_orbit_cursor();
        assert!(a.orbit_hidden, "the pointer is hidden while orbiting");
        // a move of 100 px to the right: the pointer is re-centred by the window, so the next event is at the centre
        a.cursor = (1060.0, 540.0);
        a.orbit_by_cursor();
        a.cursor = (960.0, 540.0);
        assert!((a.yaw - yaw0 + 100.0 * 0.15f32.to_radians()).abs() < 1e-5, "yaw {}", a.yaw - yaw0);
        assert!((a.pitch - pitch0).abs() < 1e-6, "a horizontal move does not change the pitch");
        // a move down on screen (Unity's delta.y is negative there): pitch -= delta.y raises the pitch
        a.cursor = (960.0, 540.0 + 100.0);
        a.orbit_by_cursor();
        assert!((a.pitch - (pitch0 + 100.0 * 0.15f32.to_radians())).abs() < 1e-5);
        // a long move up stops at -30 degrees, a long move down at 70
        a.cursor = (960.0, 540.0 - 1.0e6);
        a.orbit_by_cursor();
        assert!((a.pitch + 30.0f32.to_radians()).abs() < 1e-5, "pitch {}", a.pitch.to_degrees());
        a.cursor = (960.0, 540.0 + 1.0e6);
        a.orbit_by_cursor();
        assert!((a.pitch - 70.0f32.to_radians()).abs() < 1e-5, "pitch {}", a.pitch.to_degrees());
    }

    #[test]
    fn without_alt_the_pointer_does_not_orbit() {
        let mut a = app();
        let yaw0 = a.yaw;
        a.cursor = (1200.0, 300.0);
        a.orbit_by_cursor();
        assert_eq!(a.yaw, yaw0);
        assert!(!a.orbit_hidden);
    }

    #[test]
    fn alt_wheel_zooms_one_unit_per_notch_within_3_and_30() {
        let mut a = app();
        a.alt_held = true;
        let slot = a.inventory.active_slot();
        a.wheel(1.0);
        assert!((a.radius - 14.0).abs() < 1e-6);
        a.wheel(-1.0);
        assert!((a.radius - 15.0).abs() < 1e-6);
        a.radius = 29.6;
        a.wheel(-1.0);
        assert!((a.radius - 30.0).abs() < 1e-6, "clamped to 30");
        a.radius = 3.4;
        a.wheel(1.0);
        assert!((a.radius - 3.0).abs() < 1e-6, "clamped to 3");
        assert_eq!(a.inventory.active_slot(), slot, "Alt+wheel does not change the slot");
    }

    #[test]
    fn plain_wheel_changes_the_slot_and_does_not_zoom() {
        let mut a = app();
        a.wheel(-1.0);
        assert_eq!(a.inventory.active_slot(), 1, "the next slot");
        a.wheel(1.0);
        assert_eq!(a.inventory.active_slot(), 0, "the previous slot");
        assert!((a.radius - 15.0).abs() < 1e-6);
    }

    #[test]
    fn ctrl_wheel_does_nothing() {
        let mut a = app();
        a.ctrl_held = true;
        a.wheel(-1.0);
        a.wheel(1.0);
        assert_eq!(a.inventory.active_slot(), 0);
        assert!((a.radius - 15.0).abs() < 1e-6);
    }

    #[test]
    fn alt_ctrl_wheel_zooms_and_keeps_the_slot() {
        let mut a = app();
        a.alt_held = true;
        a.ctrl_held = true;
        a.wheel(1.0);
        assert!((a.radius - 14.0).abs() < 1e-6, "zoom with Alt+Ctrl");
        assert_eq!(a.inventory.active_slot(), 0, "Ctrl blocks the slot scroll");
    }

    #[test]
    fn alt_in_the_menu_neither_orbits_nor_zooms_nor_scrolls() {
        let mut a = app();
        a.alt_held = true;
        a.menu.open();
        assert!(!a.alt_effective());
        a.wheel(1.0);
        assert!((a.radius - 15.0).abs() < 1e-6);
        assert_eq!(a.inventory.active_slot(), 0);
    }

    #[test]
    fn alt_does_not_stop_breaking() {
        let mut a = app();
        a.alt_held = true;
        a.update_orbit_cursor();
        let hit = a.pick_block().expect("a block under the pointer");
        assert!(break_target(&mut a, hit), "breaking with Alt held");
    }
}

#[cfg(test)]
mod aim_probe {
    use super::*;

    /// Prints what the pointer grid hits from the spawn position (diagnostic, not run by default).
    #[test]
    #[ignore]
    fn probe_aim_grid() {
        let mut a = App::new();
        a.viewport = (1920, 1080);
        for y in [200.0f32, 400.0, 540.0, 700.0, 900.0] {
            let mut row = String::new();
            for x in [300.0f32, 700.0, 960.0, 1300.0, 1700.0] {
                a.cursor = (x as f64, y as f64);
                match a.pick_block() {
                    Some(h) => {
                        let b = a.world.block(h.pos[0], h.pos[1], h.pos[2]);
                        let reach = interact::is_within_reach(a.player.pos, h.point);
                        let d = ((h.point[0] - a.player.pos[0]).powi(2) + (h.point[1] - a.player.pos[1]).powi(2) + (h.point[2] - a.player.pos[2]).powi(2)).sqrt();
                        let tool = interact::is_tool_allowed_for(b, interact::ToolType::Hand);
                        row += &format!(" [{x:.0},{y:.0}] blk {b} d {d:.1} reach {reach} hand {tool} |");
                    }
                    None => row += &format!(" [{x:.0},{y:.0}] none |"),
                }
            }
            println!("{row}");
        }
        println!("player {:?}", a.player.pos);
    }
}
