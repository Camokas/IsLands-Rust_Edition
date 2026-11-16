//! Compares the Rust generation against reference data dumped from the original Unity game (IL2CPP).
use islands::biomes::*;
use islands::chunk::*;
use islands::mapgen::*;
use islands::world::*;
use std::fs;
use std::path::Path;

fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn hf(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).unwrap())
}

fn main() {
    let cfg_dir = std::env::args().nth(1).expect("usage: verify <cfgdir> <refdir>");
    let ref_dir = std::env::args().nth(2).expect("usage: verify <cfgdir> <refdir>");
    let cfg_dir = Path::new(&cfg_dir);
    let ref_dir = Path::new(&ref_dir);

    let db = BiomeDatabase::load(&cfg_dir.join("biomes.json"));
    let mg = MapGenConfig::load(&cfg_dir.join("mapgen.json"));
    let wg = WorldGenConfig::load(&cfg_dir.join("worldgen.json"));

    let mut total_bad = 0u64;
    for seed in [1, 12345, 987654, 424242] {
        println!("=== seed {seed} ===");
        let text = fs::read_to_string(ref_dir.join(format!("ref_{seed}.txt"))).expect("ref file");
        let mut lines = text.lines();
        lines.next();
        let map_line: Vec<&str> = lines.next().unwrap().split(' ').collect();
        let (w, h) = (map_line[1].parse::<i32>().unwrap(), map_line[2].parse::<i32>().unwrap());

        let t = std::time::Instant::now();
        let pixels = generate_map(&mg, &db, seed, w, h);
        let map_ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut raw = Vec::with_capacity(pixels.len() * 4);
        for p in &pixels {
            raw.extend_from_slice(&[p.r, p.g, p.b, p.a]);
        }
        let ref_raw = fs::read(ref_dir.join(format!("map_{seed}.bin"))).expect("map bin");
        let map_diff = raw.iter().zip(ref_raw.iter()).filter(|(a, b)| a != b).count() + raw.len().abs_diff(ref_raw.len());
        println!("map: {map_ms:.1} ms, hash rust={:016x} unity={}, differing bytes={map_diff}", fnv(&raw), map_line[3]);
        total_bad += map_diff as u64;

        let t = std::time::Instant::now();
        let isl = generate_islands(&wg, &db, &pixels, w, h, seed);
        let isl_ms = t.elapsed().as_secs_f64() * 1000.0;

        let ln = lines.next().unwrap();
        let ref_count: usize = ln.split(' ').nth(1).unwrap().parse().unwrap();
        println!("islands: rust={} unity={ref_count} ({isl_ms:.1} ms)", isl.len());
        total_bad += (isl.len() as i64 - ref_count as i64).unsigned_abs();

        let mut bad_isl = 0;
        for i in 0..ref_count {
            let l = lines.next().unwrap();
            let parts: Vec<&str> = l.split(" | ").collect();
            let f: Vec<&str> = parts[0].split(' ').collect();
            if i >= isl.len() { bad_isl += 1; continue; }
            let a = &isl[i];
            let mut ok = true;
            let chk = |ok: &mut bool, name: &str, got: f32, exp: f32| {
                if got.to_bits() != exp.to_bits() {
                    if *ok { println!("  island {i} mismatch {name}: rust={got:?} unity={exp:?}"); }
                    *ok = false;
                }
            };
            chk(&mut ok, "cx", a.center[0], hf(f[1]));
            chk(&mut ok, "cy", a.center[1], hf(f[2]));
            chk(&mut ok, "cz", a.center[2], hf(f[3]));
            chk(&mut ok, "radius", a.radius, hf(f[4]));
            chk(&mut ok, "sx", a.scale[0], hf(f[5]));
            chk(&mut ok, "sy", a.scale[1], hf(f[6]));
            chk(&mut ok, "sz", a.scale[2], hf(f[7]));
            chk(&mut ok, "blend", a.blend_zone, hf(f[8]));
            chk(&mut ok, "mix", a.mixability, hf(f[9]));
            chk(&mut ok, "size01", a.size01, hf(f[10]));
            if a.biome != f[11].parse::<i32>().unwrap() { ok = false; println!("  island {i} biome"); }
            if a.island_seed != f[12].parse::<i32>().unwrap() { ok = false; println!("  island {i} islandSeed rust={} unity={}", a.island_seed, f[12]); }
            if a.shape_seed != f[14].parse::<i32>().unwrap() { ok = false; println!("  island {i} shapeSeed"); }
            chk(&mut ok, "shapeFreq", a.shape_freq, hf(f[15]));
            chk(&mut ok, "shapeWarp", a.shape_warp, hf(f[16]));
            chk(&mut ok, "maxRadius", a.max_radius, hf(f[17]));
            let nvb: usize = f[18].parse().unwrap();
            if a.vbands.len() != nvb { ok = false; println!("  island {i} vband count"); }
            else {
                for (k, vb) in parts[1..].iter().enumerate() {
                    let g: Vec<&str> = vb.split(' ').collect();
                    let v = &a.vbands[k];
                    if v.block != g[0].parse::<u8>().unwrap() { ok = false; }
                    chk(&mut ok, "coreMin", v.core_min, hf(g[1]));
                    chk(&mut ok, "coreMax", v.core_max, hf(g[2]));
                    chk(&mut ok, "fadeMin", v.fade_min, hf(g[3]));
                    chk(&mut ok, "fadeMax", v.fade_max, hf(g[4]));
                    if v.priority != g[5].parse::<i32>().unwrap() { ok = false; }
                    if v.cap_rule != g[6].parse::<i32>().unwrap() { ok = false; }
                    chk(&mut ok, "warp01", v.warp01, hf(g[7]));
                    chk(&mut ok, "thr", v.mask_threshold, hf(g[8]));
                    if v.seed != g[9].parse::<i32>().unwrap() { ok = false; println!("  island {i} vband {k} seed"); }
                    chk(&mut ok, "freq", v.freq, hf(g[10]));
                }
            }
            if !ok { bad_isl += 1; }
        }
        println!("island param mismatches: {bad_isl}");
        total_bad += bad_isl;

        // chunks
        let index = IslandIndex::new(isl);
        let ln = lines.next().unwrap();
        let nchunks: usize = ln.split(' ').nth(1).unwrap().parse().unwrap();
        let mut types = vec![0u8; VOLUME];
        let mut scratch = ChunkScratch::new();
        let mut bad_chunks = 0;
        let mut solid_bad = 0;
        let mut cnt_bad = 0;
        let mut idx = Vec::new();
        let t = std::time::Instant::now();
        let mut gen_us = 0f64;
        for _ in 0..nchunks {
            let l = lines.next().unwrap();
            let f: Vec<&str> = l.split(' ').collect();
            let (cx, cz): (i32, i32) = (f[1].parse().unwrap(), f[2].parse().unwrap());
            let ref_n: usize = f[3].parse().unwrap();
            let ref_solid = f[4] == "1";
            let ref_hash = f[5];

            index.for_chunk(cx, cz, &mut idx);
            if idx.len() != ref_n { cnt_bad += 1; }
            let refs: Vec<&islands::island::Island> = idx.iter().map(|&i| &index.islands[i as usize]).collect();
            let (solid, hash) = if refs.is_empty() {
                (false, 0u64)
            } else {
                let g = std::time::Instant::now();
                let s = generate_chunk(&refs, cx, cz, seed, &mut types, &mut scratch);
                gen_us += g.elapsed().as_secs_f64() * 1e6;
                (s, fnv(&types))
            };
            if solid != ref_solid { solid_bad += 1; }
            if format!("{hash:016x}") != ref_hash {
                bad_chunks += 1;
                if bad_chunks <= 3 { println!("  chunk ({cx},{cz}) hash rust={hash:016x} unity={ref_hash}"); }
            }
        }
        let _ = t;
        println!("chunks: {nchunks}, hash mismatches={bad_chunks}, solid-flag mismatches={solid_bad}, island-count mismatches={cnt_bad}, rust gen avg {:.1} us/chunk", gen_us / nchunks as f64);
        total_bad += bad_chunks + solid_bad + cnt_bad;
    }
    if total_bad == 0 { println!("\nALL IDENTICAL"); } else { println!("\nTOTAL MISMATCHES: {total_bad}"); std::process::exit(1); }
}
