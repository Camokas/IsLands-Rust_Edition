//! Compares tree and structure placement against the original game (IL2CPP dump from `ClaudeFloraDump`).
//! usage: flora_verify <cfgdir (biomes/mapgen/worldgen json)> <dumpdir (flora_<seed>.txt)> <flora_protos.json>
//! Per chunk, in dump order: trees (T) are placed first, then structures (S) update occupancy.
use islands::biomes::BiomeDatabase;
use islands::flora::{load_all_protos, trees_for_chunk, FloraProto, TreeSpawn};
use islands::mapgen::MapGenConfig;
use islands::store::World;
use islands::structures::{structures_for_chunk, Occupancy, StructSpawn};
use islands::world::WorldGenConfig;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, PartialEq, Clone)]
struct Ref {
    key: String,
    pos: [u32; 3],
    rot: u32,
    scale: u32,
    id: u64,
    hp: i32,
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).unwrap()
}

/// `t {protoId}|{variant} x y z rot scale treeId hp` (the id may contain spaces).
fn parse_t(line: &str) -> Ref {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let n = tok.len();
    Ref {
        key: tok[1..n - 7].join(" "),
        pos: [hex(tok[n - 7]), hex(tok[n - 6]), hex(tok[n - 5])],
        rot: hex(tok[n - 4]),
        scale: hex(tok[n - 3]),
        id: u64::from_str_radix(tok[n - 2], 16).unwrap(),
        hp: tok[n - 1].parse().unwrap(),
    }
}

/// `s {protoId}|{variant}|{kind} x y z rot scale` (the id may contain spaces).
fn parse_s(line: &str) -> Ref {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let n = tok.len();
    Ref {
        key: tok[1..n - 5].join(" "),
        pos: [hex(tok[n - 5]), hex(tok[n - 4]), hex(tok[n - 3])],
        rot: hex(tok[n - 2]),
        scale: hex(tok[n - 1]),
        id: 0,
        hp: 0,
    }
}

fn tree_ref(protos: &[FloraProto], s: &TreeSpawn) -> Ref {
    Ref {
        key: format!("{}|{}", protos[s.proto_index].id, s.variant),
        pos: [s.pos[0].to_bits(), s.pos[1].to_bits(), s.pos[2].to_bits()],
        rot: s.rot_y.to_bits(),
        scale: s.scale.to_bits(),
        id: s.tree_id,
        hp: s.hp,
    }
}

fn struct_ref(protos: &[FloraProto], s: &StructSpawn) -> Ref {
    let p = &protos[s.proto_index];
    Ref {
        key: format!("{}|{}|{}", p.id, s.variant, p.kind),
        pos: [s.pos[0].to_bits(), s.pos[1].to_bits(), s.pos[2].to_bits()],
        rot: s.rot_y.to_bits(),
        scale: s.scale.to_bits(),
        id: 0,
        hp: 0,
    }
}

fn main() {
    let cfg = std::env::args().nth(1).expect("usage: flora_verify <cfgdir> <dumpdir> <protos.json>");
    let dump = std::env::args().nth(2).expect("dumpdir");
    let protos_path = std::env::args().nth(3).expect("protos.json");
    let cfg = Path::new(&cfg);
    let dump = Path::new(&dump);

    let db = BiomeDatabase::load(&cfg.join("biomes.json"));
    let mg = MapGenConfig::load(&cfg.join("mapgen.json"));
    let wg = WorldGenConfig::load(&cfg.join("worldgen.json"));
    // every prototype: trees_for_chunk and structures_for_chunk filter by kind themselves
    let protos: Vec<FloraProto> = load_all_protos(&fs::read_to_string(&protos_path).expect("protos"));
    println!("prototypes: {}", protos.len());
    if let Ok(spec) = std::env::var("FLORA_EXPLAIN") {
        // seed cx cz wx wz "proto id"  (any prototype)
        let v: Vec<&str> = spec.split_whitespace().collect();
        let seed: i32 = v[0].parse().unwrap();
        let (cx, cz, wx, wz): (i32, i32, i32, i32) = (v[1].parse().unwrap(), v[2].parse().unwrap(), v[3].parse().unwrap(), v[4].parse().unwrap());
        let id = v[5..].join(" ");
        let world = World::new(seed, &db, &mg, &wg);
        let proto = protos.iter().find(|p| p.id == id).expect("proto");
        let mut ii = Vec::new(); world.index.for_chunk(cx, cz, &mut ii); println!("islands in chunk: {} {:?}", ii.len(), ii);
        for l in islands::flora::explain_candidate(&world, proto, cx, cz, seed, wx, wz) { println!("{l}"); }
        for p in islands::structures::queue_for_proto(&world, proto, cx, cz, seed) { println!("queue {:.1} {:.1} {:.1}", p[0], p[1], p[2]); }
        return;
    }

    let mut bad_tree_chunks = 0usize;
    let mut bad_struct_chunks = 0usize;
    let mut order_only = 0usize;
    let mut per_struct: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut per_proto: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for seed in [1, 12345, 987654, 424242] {
        let path = dump.join(format!("flora_{seed}.txt"));
        let Ok(text) = fs::read_to_string(&path) else {
            println!("seed {seed}: {} not found, skipped", path.display());
            continue;
        };
        let world = World::new(seed, &db, &mg, &wg);
        let mut occ = Occupancy::new();
        let mut lines = text.lines();
        let (mut chunks, mut bad_t, mut bad_s, mut u_t, mut o_t, mut u_s, mut o_s) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
        let mut shown = 0;
        let mut cur: Option<(i32, i32)> = None;
        let mut mine_s: Vec<Ref> = Vec::new();
        while let Some(line) = lines.next() {
            if let Some(rest) = line.strip_prefix("C ") {
                let p: Vec<&str> = rest.split(' ').collect();
                cur = Some((p[0].parse().unwrap(), p[1].parse().unwrap()));
            } else if let Some(rest) = line.strip_prefix("T ") {
                let n: usize = rest.trim().parse().unwrap();
                let (cx, cz) = cur.expect("T before C");
                let mut theirs: Vec<Ref> = (0..n).map(|_| parse_t(lines.next().expect("t line"))).collect();
                let mut mine: Vec<Ref> = trees_for_chunk(&world, &protos, &mut occ, cx, cz, seed)
                    .iter()
                    .map(|s| tree_ref(&protos, s))
                    .collect();
                // structures of this chunk are placed after its trees (they update occupancy)
                mine_s = structures_for_chunk(&world, &protos, &mut occ, cx, cz, seed)
                    .iter()
                    .map(|s| struct_ref(&protos, s))
                    .collect();
                theirs.sort_by_key(|r| r.id);
                mine.sort_by_key(|r| r.id);
                for r in &theirs {
                    per_proto.entry(r.key.split('|').next().unwrap().to_string()).or_default().0 += 1;
                }
                for r in &mine {
                    per_proto.entry(r.key.split('|').next().unwrap().to_string()).or_default().1 += 1;
                }
                u_t += theirs.len();
                o_t += mine.len();
                if theirs != mine {
                    bad_t += 1;
                    println!("BADT {seed} {cx} {cz}");
                    if shown < 4 {
                        shown += 1;
                        println!("seed {seed} trees ({cx},{cz}): unity {} ours {}", theirs.len(), mine.len());
                    }
                }
                chunks += 1;
            } else if let Some(rest) = line.strip_prefix("S ") {
                let n: usize = rest.trim().parse().unwrap();
                let theirs: Vec<Ref> = (0..n).map(|_| parse_s(lines.next().expect("s line"))).collect();
                for r in &theirs { per_struct.entry(r.key.split('|').next().unwrap().to_string()).or_default().0 += 1; }
                for r in &mine_s { per_struct.entry(r.key.split('|').next().unwrap().to_string()).or_default().1 += 1; }
                u_s += theirs.len();
                o_s += mine_s.len();
                let mut ts = theirs.clone(); ts.sort_by_key(|r| (r.pos, r.key.clone())); let mut ms = mine_s.clone(); ms.sort_by_key(|r| (r.pos, r.key.clone()));
                if ts == ms && theirs != mine_s { order_only += 1; }
                if theirs != mine_s {
                    bad_s += 1;
                    if let Some((cx, cz)) = cur { println!("BADS {seed} {cx} {cz}"); }
                    if shown < 8 {
                        shown += 1;
                        println!("seed {seed} structs ({:?}): unity {} ours {}", cur, theirs.len(), mine_s.len());
                        for m in &mine_s { println!("   ours pos {:.2} {:.2} {:.2} key {}", f32::from_bits(m.pos[0]), f32::from_bits(m.pos[1]), f32::from_bits(m.pos[2]), m.key); }
                        for m in &theirs { println!("   unity pos {:.2} {:.2} {:.2} key {}", f32::from_bits(m.pos[0]), f32::from_bits(m.pos[1]), f32::from_bits(m.pos[2]), m.key); }
                        for (a, b) in theirs.iter().zip(mine_s.iter()) {
                            if a != b {
                                println!("   unity {:?}\n   ours  {:?}", a, b);
                                break;
                            }
                        }
                    }
                }
            }
        }
        println!("seed {seed}: chunks {chunks} | trees: mismatched {bad_t}, unity {u_t} ours {o_t} | structures: mismatched {bad_s}, unity {u_s} ours {o_s}");
        bad_tree_chunks += bad_t;
        bad_struct_chunks += bad_s;
    }
    for (k, (u, o)) in &per_proto {
        println!("PROTO {k:<24} unity {u:>5} ours {o:>5}");
    }
    println!("structure mismatches that are order-only: {order_only}");
    for (k, (u, o)) in &per_struct { println!("STRUCT {k:<24} unity {u:>5} ours {o:>5}"); }
    if bad_tree_chunks == 0 && bad_struct_chunks == 0 {
        println!("ALL IDENTICAL");
    } else {
        println!("MISMATCH: trees in {bad_tree_chunks} chunks, structures in {bad_struct_chunks} chunks");
        std::process::exit(1);
    }
}
