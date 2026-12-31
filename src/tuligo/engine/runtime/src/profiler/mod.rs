//! Device-owned diagnostics. Never shared with the asynchronous film worker.
mod memory;
mod timestamp;
use ash::{vk, Device, Instance};
use serde_json::{json, Value};
use std::cell::RefCell;

pub struct Profiler {
    mode: String,
    timer: Option<RefCell<timestamp::Timer>>,
    ledger: Option<RefCell<memory::Ledger>>,
    budget: bool,
}
impl Profiler {
    pub unsafe fn new(
        ins: &Instance,
        p: vk::PhysicalDevice,
        d: &Device,
        family: u32,
    ) -> Option<Box<Self>> {
        let mode = std::env::var("TULIGO_PROFILE").ok()?;
        let verify = mode == "verify";
        let timer = if mode != "memory" {
            let props = ins.get_physical_device_properties(p);
            let bits = ins.get_physical_device_queue_family_properties(p)[family as usize]
                .timestamp_valid_bits;
            timestamp::Timer::new(d, props.limits.timestamp_period as f64, bits, verify)
                .map(RefCell::new)
        } else {
            None
        };
        let ledger = (mode != "gpu").then(|| {
            let mut m = memory::Ledger::default();
            m.events = verify.then(Vec::new);
            RefCell::new(m)
        });
        let budget = ledger.is_some()
            && ins
                .enumerate_device_extension_properties(p)
                .unwrap_or_default()
                .iter()
                .any(|e| e.extension_name_as_c_str().ok() == Some(ash::ext::memory_budget::NAME));
        Some(Box::new(Self {
            mode,
            timer,
            ledger,
            budget,
        }))
    }
    pub unsafe fn begin(&self, d: &Device, c: vk::CommandBuffer, stage: &'static str) {
        if let Some(t) = &self.timer {
            t.borrow_mut().begin(d, c, stage);
        }
    }
    pub unsafe fn boundary(&self, d: &Device, c: vk::CommandBuffer, next: Option<&'static str>) {
        if let Some(t) = &self.timer {
            t.borrow_mut().boundary(d, c, next);
        }
    }
    pub unsafe fn destroy(&self, d: &Device) {
        if let Some(t) = &self.timer {
            t.borrow().destroy(d);
        }
    }
    pub fn allocation(
        &self,
        m: &vk::PhysicalDeviceMemoryProperties,
        h: vk::DeviceMemory,
        index: u32,
        kind: &'static str,
        size: u64,
    ) {
        if let Some(l) = &self.ledger {
            let heap = m.memory_types[index as usize].heap_index as usize;
            l.borrow_mut().allocate(
                h,
                m.memory_heaps[heap]
                    .flags
                    .contains(vk::MemoryHeapFlags::DEVICE_LOCAL),
                kind,
                size,
            );
        }
    }
    pub fn free(&self, h: vk::DeviceMemory) {
        if let Some(l) = &self.ledger {
            l.borrow_mut().free(h);
        }
    }
    pub fn finish_project(&self) -> Option<Value> {
        self.ledger
            .as_ref()
            .map(|l| l.borrow_mut().finish_project())
    }
    pub unsafe fn snapshot(&self, d: &Device, ins: &Instance, p: vk::PhysicalDevice) -> Value {
        let mut v = json!({"version":1,"mode":self.mode});
        if let Some(t) = &self.timer {
            v["gpu"] = t.borrow_mut().snapshot(d);
        } else if self.mode != "memory" {
            v["gpu_unavailable"] = true.into();
        }
        if let Some(l) = &self.ledger {
            v["bytes"] = l.borrow_mut().snapshot();
        }
        if self.budget {
            let mut b = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
            let mut props = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut b);
            ins.get_physical_device_memory_properties2(p, &mut props);
            let m = props.memory_properties;
            let mut usage = 0;
            let mut budget = 0;
            for i in 0..m.memory_heap_count as usize {
                if m.memory_heaps[i]
                    .flags
                    .contains(vk::MemoryHeapFlags::DEVICE_LOCAL)
                {
                    usage += b.heap_usage[i];
                    budget += b.heap_budget[i];
                }
            }
            v["driver_sample_bytes"] = json!({"usage":usage,"budget":budget});
        }
        v
    }
}
