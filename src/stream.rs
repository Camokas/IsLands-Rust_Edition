//! Chunk streaming logic shared by the game thread and the generation workers: which chunks are wanted,
//! in what order they are generated, and which merged region is rebuilt first.
//!
//! Generation is idempotent (a chunk is a pure function of the seed), so the game thread can replace the whole
//! queue whenever the player moves or the watchdog fires: anything still missing is simply asked for again,
//! nearest first, and a chunk that was lost for any reason cannot stay a hole.
use std::collections::{HashSet, VecDeque};
use std::sync::{Condvar, Mutex};

pub type Key = (i32, i32);

/// Chunks within `radius` of `center` (a circle in chunk units), nearest first, skipping those `skip` says are
/// already there or in flight. Ties are ordered by coordinates so the order is deterministic.
pub fn wanted(center: Key, radius: i32, skip: impl Fn(Key) -> bool) -> Vec<Key> {
    let mut v: Vec<(i32, i32, i32)> = Vec::new();
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let d2 = dx * dx + dz * dz;
            if d2 > radius * radius {
                continue;
            }
            let key = (center.0 + dx, center.1 + dz);
            if !skip(key) {
                v.push((d2, key.0, key.1));
            }
        }
    }
    v.sort_unstable();
    v.into_iter().map(|(_, x, z)| (x, z)).collect()
}

/// Dirty regions ordered by the distance of their middle to the player's chunk, nearest first.
pub fn dirty_order(dirty: &HashSet<Key>, center_chunk: Key, region_chunks: i32) -> Vec<Key> {
    let mut v: Vec<(i64, i32, i32)> = dirty
        .iter()
        .map(|&(rx, rz)| {
            // middle of the region in chunk units
            let mx = rx * region_chunks + region_chunks / 2;
            let mz = rz * region_chunks + region_chunks / 2;
            let (dx, dz) = ((mx - center_chunk.0) as i64, (mz - center_chunk.1) as i64);
            (dx * dx + dz * dz, rx, rz)
        })
        .collect();
    v.sort_unstable();
    v.into_iter().map(|(_, x, z)| (x, z)).collect()
}

struct QueueState {
    items: VecDeque<Key>,
    closed: bool,
}

/// Work queue the workers pop from. The game thread replaces its contents at once, so stale requests never
/// delay a chunk the player needs now.
pub struct WorkQueue {
    state: Mutex<QueueState>,
    cv: Condvar,
}

impl WorkQueue {
    pub fn new() -> Self {
        WorkQueue { state: Mutex::new(QueueState { items: VecDeque::new(), closed: false }), cv: Condvar::new() }
    }

    /// Replaces the queued chunks (already ordered, nearest first).
    pub fn replace(&self, keys: Vec<Key>) {
        let mut s = self.state.lock().unwrap();
        s.items = keys.into();
        drop(s);
        self.cv.notify_all();
    }

    /// Next chunk to generate; blocks while the queue is empty and returns `None` once closed.
    pub fn pop(&self) -> Option<Key> {
        let mut s = self.state.lock().unwrap();
        loop {
            if let Some(k) = s.items.pop_front() {
                return Some(k);
            }
            if s.closed {
                return None;
            }
            s = self.cv.wait(s).unwrap();
        }
    }

    pub fn len(&self) -> usize {
        self.state.lock().unwrap().items.len()
    }

    pub fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.cv.notify_all();
    }
}

impl Default for WorkQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn wanted_is_nearest_first_and_skips_present_chunks() {
        let w = wanted((10, -4), 3, |k| k == (10, -4));
        assert_eq!(w[0].0.abs_diff(10) + w[0].1.abs_diff(-4), 1);
        assert!(!w.contains(&(10, -4)));
        // inside the circle only
        assert!(w.iter().all(|&(x, z)| (x - 10) * (x - 10) + (z + 4) * (z + 4) <= 9));
        // distances never decrease along the list
        let d: Vec<i32> = w.iter().map(|&(x, z)| (x - 10) * (x - 10) + (z + 4) * (z + 4)).collect();
        assert!(d.windows(2).all(|p| p[0] <= p[1]));
    }

    #[test]
    fn wanted_ordering_is_deterministic() {
        assert_eq!(wanted((0, 0), 5, |_| false), wanted((0, 0), 5, |_| false));
    }

    #[test]
    fn replace_drops_stale_requests() {
        let q = WorkQueue::new();
        q.replace(vec![(100, 100), (101, 100)]);
        q.replace(vec![(0, 1), (1, 1)]);
        assert_eq!(q.len(), 2);
        assert_eq!(q.pop(), Some((0, 1)));
        assert_eq!(q.pop(), Some((1, 1)));
    }

    #[test]
    fn pop_blocks_until_work_arrives_and_ends_on_close() {
        let q = Arc::new(WorkQueue::new());
        let q2 = q.clone();
        let h = std::thread::spawn(move || (q2.pop(), q2.pop()));
        std::thread::sleep(std::time::Duration::from_millis(30));
        q.replace(vec![(7, 7)]);
        std::thread::sleep(std::time::Duration::from_millis(30));
        q.close();
        assert_eq!(h.join().unwrap(), (Some((7, 7)), None));
    }

    /// The player walks while workers keep generating: after every move the missing chunks are asked for again,
    /// and when the walk ends nothing inside the radius is missing (no holes).
    #[test]
    fn walking_player_never_leaves_holes() {
        use std::collections::HashSet;
        let q = Arc::new(WorkQueue::new());
        let done = Arc::new(Mutex::new(HashSet::<Key>::new()));
        let mut workers = Vec::new();
        for _ in 0..3 {
            let (q, done) = (q.clone(), done.clone());
            workers.push(std::thread::spawn(move || {
                while let Some(k) = q.pop() {
                    done.lock().unwrap().insert(k);
                }
            }));
        }
        let radius = 12;
        let mut pos = (0, 0);
        // walk 40 chunks, replacing the queue at every step like the game thread does
        for _ in 0..40 {
            pos = (pos.0 + 1, pos.1);
            let have = done.lock().unwrap().clone();
            q.replace(wanted(pos, radius, |k| have.contains(&k)));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // the watchdog: keep asking until nothing is missing
        for _ in 0..200 {
            let have = done.lock().unwrap().clone();
            let missing = wanted(pos, radius, |k| have.contains(&k));
            if missing.is_empty() {
                break;
            }
            q.replace(missing);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        q.close();
        for w in workers {
            w.join().unwrap();
        }
        let have = done.lock().unwrap().clone();
        assert!(wanted(pos, radius, |k| have.contains(&k)).is_empty(), "chunks are still missing around {pos:?}");
    }

    #[test]
    fn dirty_regions_are_rebuilt_nearest_first() {
        let dirty: HashSet<Key> = [(10, 10), (0, 0), (1, 0), (-5, 3)].into_iter().collect();
        let order = dirty_order(&dirty, (2, 1), 4);
        assert_eq!(order[0], (0, 0));
        assert_eq!(*order.last().unwrap(), (10, 10));
    }
}
