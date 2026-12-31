//! Only the existing synchronous queue records queries. Recycle after queue_wait_idle.
use ash::{vk, Device};
use serde_json::{json, Value};
use std::collections::BTreeMap;
const CAP: u32 = 512;

fn delta(a: u64, b: u64, bits: u32) -> u64 {
    b.wrapping_sub(a) & (u64::MAX >> (64 - bits))
}

struct Submission {
    first: u32,
    last: u32,
}
#[derive(Default)]
struct Frame {
    stages: BTreeMap<&'static str, u64>,
    passes: Vec<u64>,
    first: Option<u64>,
    last: u64,
    count: usize,
    lost: usize,
    outer: u64,
    empty: Vec<u64>,
}
pub struct Timer {
    pool: vk::QueryPool,
    period: f64,
    bits: u32,
    verify: bool,
    used: u32,
    pending: Vec<Submission>,
    // Query index -> stage for the interval beginning with that query.
    intervals: Box<[&'static str]>,
    frame: Frame,
}
impl Timer {
    pub unsafe fn new(d: &Device, period: f64, bits: u32, verify: bool) -> Option<Self> {
        if bits == 0 || period <= 0. {
            return None;
        }
        let pool = d
            .create_query_pool(
                &vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::TIMESTAMP)
                    .query_count(CAP),
                None,
            )
            .ok()?;
        Some(Self {
            pool,
            period,
            bits,
            verify,
            used: 0,
            pending: Vec::new(),
            intervals: vec![""; CAP as usize].into_boxed_slice(),
            frame: Frame::default(),
        })
    }
    pub unsafe fn destroy(&self, d: &Device) {
        d.destroy_query_pool(self.pool, None);
    }
    unsafe fn write(
        &mut self,
        d: &Device,
        c: vk::CommandBuffer,
        stage: vk::PipelineStageFlags,
    ) -> u32 {
        let i = self.used;
        d.cmd_write_timestamp(c, stage, self.pool, i);
        self.used += 1;
        i
    }
    pub unsafe fn begin(&mut self, d: &Device, c: vk::CommandBuffer, stage: &'static str) {
        if self.used + 8 > CAP {
            self.drain(d);
        }
        if self.used == 0 {
            d.cmd_reset_query_pool(c, self.pool, 0, CAP);
        }
        if self.verify {
            self.write(d, c, vk::PipelineStageFlags::TOP_OF_PIPE);
        }
        let first = self.write(d, c, vk::PipelineStageFlags::TOP_OF_PIPE);
        self.intervals[first as usize] = stage;
        self.pending.push(Submission { first, last: first });
    }
    pub unsafe fn boundary(
        &mut self,
        d: &Device,
        c: vk::CommandBuffer,
        next: Option<&'static str>,
    ) {
        // Keep room for both closing markers even if dispatch grouping changes.
        if next.is_some() && self.used + 3 > CAP {
            return;
        }
        let i = self.write(d, c, vk::PipelineStageFlags::BOTTOM_OF_PIPE);
        self.pending.last_mut().unwrap().last = i;
        if let Some(stage) = next {
            self.intervals[i as usize] = stage;
        } else if self.verify {
            self.write(d, c, vk::PipelineStageFlags::BOTTOM_OF_PIPE);
        }
    }
    unsafe fn drain(&mut self, d: &Device) {
        if self.used == 0 {
            return;
        }
        let mut values = [0u64; CAP as usize];
        let result = d.get_query_pool_results(
            self.pool,
            0,
            &mut values[..self.used as usize],
            vk::QueryResultFlags::TYPE_64,
        );
        let f = &mut self.frame;
        f.count += self.pending.len();
        self.used = 0;
        if result.is_err() {
            f.lost += self.pending.len();
            self.pending.clear();
            return;
        }
        let ticks = |i: u32| values[i as usize];
        for sub in self.pending.drain(..) {
            let mut start = ticks(sub.first);
            f.first.get_or_insert(start);
            for end in sub.first + 1..=sub.last {
                let dt = delta(start, ticks(end), self.bits);
                let stage = self.intervals[end as usize - 1];
                *f.stages.entry(stage).or_default() += dt;
                if stage == "ray_trace" {
                    f.passes.push(dt);
                }
                start = ticks(end);
            }
            f.last = start;
            if self.verify {
                let a = ticks(sub.first - 1);
                let b = ticks(sub.last + 1);
                f.outer += delta(a, b, self.bits);
                f.empty.push(delta(a, ticks(sub.first), self.bits));
                f.empty.push(delta(start, b, self.bits));
            }
        }
    }
    pub unsafe fn snapshot(&mut self, d: &Device) -> Value {
        self.drain(d);
        let f = std::mem::take(&mut self.frame);
        let seconds = |t: u64| t as f64 * self.period * 1e-9;
        let mut v = json!({"period_ns":self.period,"valid_bits":self.bits,"submissions":f.count,"lost":f.lost});
        if f.lost > 0 || f.count == 0 {
            return v;
        }
        v["sum_s"] = json!(seconds(f.stages.values().sum()));
        v["span_s"] = json!(seconds(delta(f.first.unwrap(), f.last, self.bits)));
        v["stages_s"] = json!(f
            .stages
            .into_iter()
            .map(|(k, t)| (k, seconds(t)))
            .collect::<BTreeMap<_, _>>());
        v["ray_passes_s"] = json!(f.passes.into_iter().map(seconds).collect::<Vec<_>>());
        if self.verify {
            v["outer_s"] = json!(seconds(f.outer));
            v["empty_ticks"] = json!(f.empty);
        }
        v
    }
}
#[test]
fn timestamp_wrap() {
    assert_eq!(delta((1 << 36) - 2, 3, 36), 5);
    assert_eq!(delta(u64::MAX, 2, 64), 3);
    assert_eq!(delta(22, 22, 40), 0);
}
