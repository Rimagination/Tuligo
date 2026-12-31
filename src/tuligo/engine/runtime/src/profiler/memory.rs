use ash::vk::{self, Handle};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct Heap {
    current: u64,
    peak: u64,
    start: u64,
    project: u64,
    batch: u64,
    categories: BTreeMap<&'static str, u64>,
    at_peak: BTreeMap<&'static str, u64>,
}
impl Heap {
    fn update(&mut self, kind: &'static str, size: u64, allocate: bool) {
        let part = self.categories.entry(kind).or_default();
        if allocate {
            *part += size;
            self.current += size;
        } else {
            *part -= size;
            self.current -= size;
        }
        if self.current > self.peak {
            self.peak = self.current;
            self.at_peak.clone_from(&self.categories);
        }
        self.project = self.project.max(self.current);
        self.batch = self.batch.max(self.current);
    }
    fn snapshot(&mut self) -> Value {
        let v = json!({"start":self.start,"peak":self.peak,"end":self.current,"at_peak":self.at_peak,
            "project_peak":self.project,"batch_peak":self.batch});
        self.start = self.current;
        self.peak = self.current;
        self.at_peak.clone_from(&self.categories);
        v
    }
}
#[derive(Default)]
pub struct Ledger {
    heaps: [Heap; 2],
    live: HashMap<u64, (usize, &'static str, u64)>,
    pub events: Option<Vec<Value>>,
}
impl Ledger {
    pub fn allocate(&mut self, h: vk::DeviceMemory, local: bool, kind: &'static str, size: u64) {
        let heap = usize::from(local);
        let key = h.as_raw();
        assert!(self.live.insert(key, (heap, kind, size)).is_none());
        self.heaps[heap].update(kind, size, true);
        if let Some(e) = &mut self.events {
            e.push(json!([key, heap, size]));
        }
    }
    pub fn free(&mut self, h: vk::DeviceMemory) {
        let key = h.as_raw();
        let (heap, kind, size) = self.live.remove(&key).expect("Untracked VkDeviceMemory");
        self.heaps[heap].update(kind, size, false);
        if let Some(e) = &mut self.events {
            e.push(json!([key]));
        }
    }
    pub fn snapshot(&mut self) -> Value {
        let mut v = json!({"local":self.heaps[1].snapshot(),"nonlocal":self.heaps[0].snapshot(),"live":self.live.len()});
        if let Some(e) = &mut self.events {
            v["events"] = Value::Array(std::mem::take(e));
        }
        v
    }
    pub fn finish_project(&mut self) -> Value {
        for h in &mut self.heaps {
            h.start = h.current;
            h.peak = h.current;
            h.project = h.current;
            h.at_peak.clone_from(&h.categories);
        }
        self.snapshot()
    }
}
#[test]
fn overlapping_allocations_and_reuse() {
    let mut m = Ledger::default();
    let h = vk::DeviceMemory::from_raw;
    m.allocate(h(1), true, "geometry", 100);
    m.allocate(h(2), false, "staging", 300);
    m.allocate(h(3), true, "scratch", 80);
    m.free(h(3));
    m.allocate(h(3), true, "texture", 60);
    let v = m.snapshot();
    assert_eq!(v["local"]["peak"], 180);
    assert_eq!(v["local"]["at_peak"]["scratch"], 80);
    assert_eq!(v["nonlocal"]["peak"], 300);
    assert_eq!(m.snapshot()["local"]["peak"], 160);
    for k in 1..=3 {
        m.free(h(k));
    }
    let v = m.finish_project();
    assert_eq!(v["live"], 0);
    assert_eq!(v["local"]["project_peak"], 0);
    assert_eq!(v["local"]["batch_peak"], 180);
}
