$p = 'S:\UNITY\Projects\_OldProjects\RustPort\src\bin\islands.rs'
$t = [IO.File]::ReadAllText($p)
$fails = @()
function Rep([string]$old, [string]$new) {
    $script:t = $script:t
    $n = ([regex]::Matches($script:t, [regex]::Escape($old))).Count
    if ($n -ne 1) { $script:fails += ("count=$n : " + $old.Substring(0, [Math]::Min(60, $old.Length))); return }
    $script:t = $script:t.Replace($old, $new)
}

Rep 'use islands::text;' ('use islands::text;' + "`n" + 'use islands::flora::{load_all_protos, trees_for_chunk, FloraProto};' + "`n" + 'use islands::structures::Occupancy;' + "`n" + 'use islands::tree_visual::{instance_batches, load_visuals, LocalMesh, TreeBatch};')

Rep "struct Built {`n    cx: i32,`n    cz: i32,`n    vertices: Vec<Vertex>,`n    indices: Vec<u32>,`n}" ("struct Built {`n    cx: i32,`n    cz: i32,`n    vertices: Vec<Vertex>,`n    indices: Vec<u32>,`n    trees: Vec<TreeBatch>,`n}`n`n/// Tree batch uploaded to the GPU for one chunk.`nstruct TreeGpuBatch {`n    texture: String,`n    vb: wgpu::Buffer,`n    ib: wgpu::Buffer,`n    count: u32,`n}`n`n/// Tree render pipeline and one bind group per tree texture.`nstruct TreeGfx {`n    pipeline: wgpu::RenderPipeline,`n    binds: HashMap<String, wgpu::BindGroup>,`n}")

Rep '    chunks: HashMap<(i32, i32), GpuChunk>,' ('    chunks: HashMap<(i32, i32), GpuChunk>,' + "`n" + '    tree_chunks: HashMap<(i32, i32), Vec<TreeGpuBatch>>,')

Rep 'chunks: HashMap::new(),' ('chunks: HashMap::new(),' + "`n" + '            tree_chunks: HashMap::new(),')

Rep '    overlay: Option<OverlayGpu>,' ('    overlay: Option<OverlayGpu>,' + "`n" + '    tree: Option<TreeGfx>,')

Rep 'let (built_tx, built_rx) = channel::<Built>();' ('let (built_tx, built_rx) = channel::<Built>();' + "`n" + '        let visuals = Arc::new(load_visuals(include_str!("../../data/trees_visual.json")));' + "`n" + '        let protos = Arc::new(load_all_protos(include_str!("../../data/flora_protos.json")));')

Rep "            let w = world.clone();`n            std::thread::spawn(move || loop {" ("            let w = world.clone();`n            let vis = visuals.clone();`n            let pro = protos.clone();`n            std::thread::spawn(move || loop {")

Rep 'if tx.send(Built { cx: r.cx, cz: r.cz, vertices, indices }).is_err() {' ('let trees = tree_batches_for(&w, &pro, &vis, r.cx, r.cz);' + "`n" + '                if tx.send(Built { cx: r.cx, cz: r.cz, vertices, indices, trees }).is_err() {')

Rep '            self.pending.remove(&(b.cx, b.cz));' ('            self.pending.remove(&(b.cx, b.cz));' + "`n" + '            let mut tb = Vec::new();' + "`n" + '            for t in &b.trees {' + "`n" + '                if t.idx.is_empty() {' + "`n" + '                    continue;' + "`n" + '                }' + "`n" + '                let vb = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.verts), usage: wgpu::BufferUsages::VERTEX });' + "`n" + '                let ib = gfx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&t.idx), usage: wgpu::BufferUsages::INDEX });' + "`n" + '                tb.push(TreeGpuBatch { texture: t.texture.clone(), vb, ib, count: t.idx.len() as u32 });' + "`n" + '            }' + "`n" + '            self.tree_chunks.insert((b.cx, b.cz), tb);')

Rep '            self.chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);' ('            self.chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);' + "`n" + '            self.tree_chunks.retain(|&(x, z), _| (x - pcx).abs() <= keep && (z - pcz).abs() <= keep);')

Rep 'let overlay = build_overlay(&device, &queue, format);' ('let overlay = build_overlay(&device, &queue, format);' + "`n" + '        let tree = build_tree_gfx(&device, &queue, format, &globals_buf, &sprite, self.assets.as_ref());')

Rep 'self.gfx = Some(Gfx { window, surface, device, queue, config, pipeline, bind_group, globals_buf, depth, sprite, char_atlas, overlay });' 'self.gfx = Some(Gfx { window, surface, device, queue, config, pipeline, bind_group, globals_buf, depth, sprite, char_atlas, overlay, tree });'

Rep '            if let (Some(sv), Some(at)) = (&sprite_vb, &gfx.char_atlas) {' ('            if let Some(tg) = &gfx.tree {' + "`n" + '                pass.set_pipeline(&tg.pipeline);' + "`n" + '                for batches in self.tree_chunks.values() {' + "`n" + '                    for b in batches {' + "`n" + '                        if let Some(bg) = tg.binds.get(&b.texture) {' + "`n" + '                            pass.set_bind_group(0, bg, &[]);' + "`n" + '                            pass.set_vertex_buffer(0, b.vb.slice(..));' + "`n" + '                            pass.set_index_buffer(b.ib.slice(..), wgpu::IndexFormat::Uint32);' + "`n" + '                            pass.draw_indexed(0..b.count, 0, 0..1);' + "`n" + '                        }' + "`n" + '                    }' + "`n" + '                }' + "`n" + '            }' + "`n" + '            if let (Some(sv), Some(at)) = (&sprite_vb, &gfx.char_atlas) {')

$helpers = @'

/// Trees of chunk (cx, cz) as world-space batches. Occupancy is per chunk: a column belongs to one chunk,
/// so the result does not depend on the order in which chunks are generated.
fn tree_batches_for(world: &World, protos: &[FloraProto], visuals: &HashMap<String, Vec<LocalMesh>>, cx: i32, cz: i32) -> Vec<TreeBatch> {
    let spawns = trees_for_chunk(world, protos, &mut Occupancy::new(), cx, cz, world.seed);
    let mut out: Vec<TreeBatch> = Vec::new();
    for s in spawns {
        let meshes = match visuals.get(&protos[s.proto_index].id) {
            Some(m) => m,
            None => continue,
        };
        for b in instance_batches(meshes, s.pos, s.rot_y, s.scale) {
            match out.iter_mut().find(|o| o.texture == b.texture) {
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

/// Tree pipeline (textured sprite quads in world space, alpha cut, fog) and the tree textures.
fn build_tree_gfx(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, globals_buf: &wgpu::Buffer, sprite: &SpriteGpu, assets: Option<&Assets>) -> Option<TreeGfx> {
    let assets = assets?;
    let visuals = load_visuals(include_str!("../../data/trees_visual.json"));
    let mut paths: Vec<String> = visuals.values().flat_map(|v| v.iter().map(|m| m.texture.clone())).collect();
    paths.sort();
    paths.dedup();
    let mut binds = HashMap::new();
    for p in paths {
        if let Some(bg) = load_tree_texture(device, queue, &sprite.bgl, globals_buf, assets, &p) {
            binds.insert(p, bg);
        }
    }
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("tree"), source: wgpu::ShaderSource::Wgsl(include_str!("../tree.wgsl").into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&sprite.bgl)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("tree pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 20,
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
    Some(TreeGfx { pipeline, binds })
}
'@
$t = $t.Replace('fn create_sprite_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> SpriteGpu {', $helpers.TrimStart() + "`n" + 'fn create_sprite_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> SpriteGpu {')
if ($t -notmatch 'fn tree_batches_for') { $fails += 'helpers not inserted' }
[IO.File]::WriteAllText($p, $t, (New-Object Text.UTF8Encoding $false))
if ($fails.Count -gt 0) { "FAILED:"; $fails } else { "all replacements applied" }
