//! Sample-aligned routing and bounded persistent compensation delay lines.
//! Used on the preparation worker, never the hardware audio callback.
use super::render_clock::Clock;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Latencies are measured at each node's input/output. Delay its own source by
/// `input[node]`, and its processed output by `edge[node]` before summing it into
/// the next node (or a terminal mix). Downstream effects use the input latency
/// when translating their transport position; their audio remains in this graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub input: Vec<usize>,
    pub output: Vec<usize>,
    pub edge: Vec<usize>,
    pub total: usize,
}
impl Plan {
    pub fn new(downstream: &[Option<usize>], latency: &[usize], max_frames: usize) -> Result<Self, String> {
        Self::with_dependencies(downstream,latency,max_frames,&[])
    }
    pub fn with_dependencies(downstream:&[Option<usize>],latency:&[usize],max_frames:usize,dependencies:&[(usize,usize)])->Result<Self,String>{
        let count = downstream.len();
        let mut dependents=vec![Vec::new();count];
        for &(src,dst) in dependencies{if src>=count||dst>=count{return Err("Invalid sidechain dependency".into());}dependents[src].push(dst);}
        if latency.len() != count { return Err("Compensation graph shape mismatch".into()); }
        let mut incoming = vec![0usize; count];
        for &next in downstream.iter().flatten() {
            if next >= count { return Err("Compensation graph has an invalid destination".into()); }
            incoming[next] += 1;
        }
        for &(_,dst) in dependencies{incoming[dst]+=1;}
        let mut ready: VecDeque<_> = incoming.iter().enumerate().filter_map(|(i, &n)| (n == 0).then_some(i)).collect();
        let mut input = vec![0usize; count];
        let mut output = vec![0usize; count];
        let mut visited = 0;
        while let Some(node) = ready.pop_front() {
            visited += 1;
            output[node] = input[node].checked_add(latency[node])
                .filter(|&frames| frames <= max_frames)
                .ok_or("Plug-in path exceeds the compensation delay limit")?;
            if let Some(next) = downstream[node] {
                input[next] = input[next].max(output[node]);
                incoming[next] -= 1;
                if incoming[next] == 0 { ready.push_back(next); }
            }
            for &next in &dependents[node]{input[next]=input[next].max(output[node]);incoming[next]-=1;if incoming[next]==0{ready.push_back(next);}}
        }
        if visited != count { return Err("Compensation graph contains feedback".into()); }
        let total = downstream.iter().enumerate().filter_map(|(i, next)| next.is_none().then_some(output[i])).max().unwrap_or(0);
        let edge = downstream.iter().enumerate().map(|(i, &next)| {
            next.map_or(total, |next| input[next]) - output[i]
        }).collect();
        Ok(Self { input, output, edge, total })
    }
}

const MAX_DELAY_SECONDS: usize = 10;
// 64 MiB of stereo float history across all paths, with explicit failure rather
// than an unbounded allocation for malformed or excessively large routing.
const MAX_BANK_FRAMES: usize = 8 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Position { Sequence { generation: u64, next: u64 }, Timeline(u64) }
#[derive(Clone, Debug)]
struct Line {
    ring: Vec<[f32; 2]>,
    cursor: usize,
    position: Option<Position>,
    rate: u32,
    loop_range: Option<(u64, u64)>,
}
#[derive(Clone, Debug, Default)]
pub(super) struct DelayBank { lines: BTreeMap<String, Line> }
impl DelayBank {
    pub fn clear(&mut self) { self.lines.clear(); }
    /// Discard removed graph paths so deleted tracks cannot retain memory.
    pub fn retain_keys<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>) {
        let keys: BTreeSet<_> = keys.into_iter().collect();
        self.lines.retain(|key, _| keys.contains(key.as_str()));
    }
    pub fn apply(&mut self, key: &str, delay: usize, pcm: &mut [[f32; 2]], clock: &Clock, rate: u32) -> Result<(), String> {
        if pcm.len() != clock.frames { return Err("Compensation buffer does not match its clock".into()); }
        if rate == 0 || delay > rate as usize * MAX_DELAY_SECONDS {
            return Err("Compensation delay exceeds ten seconds".into());
        }
        if delay == 0 {
            self.lines.remove(key);
            return Ok(());
        }
        let expected = clock.sequence.map_or(Position::Timeline(clock.start), |s| Position::Sequence { generation: s.generation, next: s.frame });
        let next = if let Some(s) = clock.sequence {
            Position::Sequence { generation: s.generation, next: s.frame.checked_add(pcm.len() as u64).ok_or("Compensation sequence overflow")? }
        } else {
            Position::Timeline(clock.start.checked_add(pcm.len() as u64).ok_or("Compensation timeline overflow")?)
        };
        let current_len = self.lines.get(key).map_or(0, |line| line.ring.len());
        let occupied: usize = self.lines.values().map(|line| line.ring.len()).sum();
        if occupied - current_len + delay > MAX_BANK_FRAMES { return Err("Compensation delay memory limit exceeded".into()); }
        let line = self.lines.entry(key.to_owned()).or_insert_with(|| Line {
            ring: vec![[0.; 2]; delay], cursor: 0, position: None, rate, loop_range: clock.loop_range,
        });
        if line.ring.len() != delay || line.rate != rate || line.loop_range != clock.loop_range || line.position != Some(expected) {
            line.ring.resize(delay, [0.; 2]);
            line.ring.fill([0.; 2]);
            line.cursor = 0;
            line.rate = rate;
            line.loop_range = clock.loop_range;
        }
        for sample in pcm {
            std::mem::swap(sample, &mut line.ring[line.cursor]);
            line.cursor += 1;
            if line.cursor == delay { line.cursor = 0; }
        }
        line.position = Some(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::render_clock::Sequence;
    fn clock(start: u64, frames: usize) -> Clock { Clock { start, frames, sequence: None, loop_range: None } }
    #[test]
    fn branching_paths_align_at_every_sum_and_at_terminal() {
        // 0 --100--> 2 --50--> out; 1 --20--> 2; 3 --10--> out.
        let p = Plan::new(&[Some(2), Some(2), None, None], &[100, 20, 50, 10], 1000).unwrap();
        assert_eq!(p.input, [0, 0, 100, 0]);
        assert_eq!(p.output, [100, 20, 150, 10]);
        assert_eq!(p.edge, [0, 80, 0, 140]);
        assert_eq!(p.total, 150);
    }
    #[test]
    fn rejects_cycles_bad_shapes_and_path_overflow() {
        assert!(Plan::new(&[Some(1), Some(0)], &[0, 0], 100).is_err());
        assert!(Plan::new(&[Some(1)], &[0], 100).is_err());
        assert!(Plan::new(&[None], &[], 100).is_err());
        assert!(Plan::new(&[Some(1), None], &[60, 60], 100).is_err());
        assert!(Plan::new(&[Some(1), None], &[usize::MAX, 1], usize::MAX).is_err());
        assert_eq!(Plan::new(&[], &[], 100).unwrap().total, 0);
    }
    #[test]
    fn delay_is_sample_exact_across_unequal_block_sizes() {
        let mut bank = DelayBank::default();
        let mut a = [[1., -1.], [2., -2.]];
        bank.apply("a", 3, &mut a, &clock(0, 2), 48000).unwrap();
        assert_eq!(a, [[0.; 2]; 2]);
        let mut b = [[3., -3.], [4., -4.], [5., -5.], [6., -6.]];
        bank.apply("a", 3, &mut b, &clock(2, 4), 48000).unwrap();
        assert_eq!(b, [[0., 0.], [1., -1.], [2., -2.], [3., -3.]]);
    }
    #[test]
    fn seek_delay_change_and_rate_change_discard_stale_audio() {
        let mut bank = DelayBank::default();
        let mut a = [[1.; 2]; 4];
        bank.apply("a", 4, &mut a, &clock(0, 4), 48000).unwrap();
        let mut silence = [[0.; 2]; 4];
        bank.apply("a", 4, &mut silence, &clock(12, 4), 48000).unwrap();
        assert_eq!(silence, [[0.; 2]; 4]);
        let mut a = [[1.; 2]; 4];
        bank.apply("a", 4, &mut a, &clock(16, 4), 48000).unwrap();
        let mut silence = [[0.; 2]; 4];
        bank.apply("a", 3, &mut silence, &clock(20, 4), 48000).unwrap();
        assert_eq!(silence, [[0.; 2]; 4]);
        let mut a = [[1.; 2]; 4];
        bank.apply("a", 3, &mut a, &clock(24, 4), 48000).unwrap();
        let mut silence = [[0.; 2]; 4];
        bank.apply("a", 3, &mut silence, &clock(28, 4), 44100).unwrap();
        assert_eq!(silence, [[0.; 2]; 4]);
    }
    #[test]
    fn loops_keep_history_but_new_generations_reset() {
        let mut bank = DelayBank::default();
        let c = |start, generation, frame| Clock {start, frames: 2, sequence: Some(Sequence {generation, frame}), loop_range: Some((5, 7))};
        let mut a = [[1.; 2], [2.; 2]];
        bank.apply("a", 2, &mut a, &c(5, 1, 0), 48000).unwrap();
        let mut b = [[3.; 2], [4.; 2]];
        bank.apply("a", 2, &mut b, &c(5, 1, 2), 48000).unwrap();
        assert_eq!(b, [[1.; 2], [2.; 2]]);
        let mut cbuf = [[0.; 2]; 2];
        bank.apply("a", 2, &mut cbuf, &c(5, 2, 4), 48000).unwrap();
        assert_eq!(cbuf, [[0.; 2]; 2]);
    }
    #[test]
    fn zero_delay_and_removed_keys_release_history() {
        let mut bank = DelayBank::default();
        for key in ["a", "b"] { bank.apply(key, 2, &mut [[1.; 2]; 2], &clock(0, 2), 48000).unwrap(); }
        bank.retain_keys(["a"]);
        assert_eq!(bank.lines.len(), 1);
        bank.apply("a", 0, &mut [[1.; 2]; 2], &clock(2, 2), 48000).unwrap();
        assert!(bank.lines.is_empty());
        assert!(bank.apply("bad", 480001, &mut [[0.; 2]; 2], &clock(0, 2), 48000).is_err());
        assert!(bank.apply("bad", 1, &mut [[0.; 2]; 2], &clock(0, 3), 48000).is_err());
    }
}
