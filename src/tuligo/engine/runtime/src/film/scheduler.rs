//! One outstanding film. Its workspace follows the job, even when GPU work overlaps.
use super::{Linear, Workspace};
type FilmResult = (Workspace, Option<Linear>);
type Ticket = std::sync::mpsc::Receiver<std::thread::Result<FilmResult>>;

#[derive(Default)]
pub struct Scheduler {
    workspace: Workspace,
    pending: Option<Ticket>,
    completed: Option<Linear>,
    spare: super::Layers,
}
impl Scheduler {
    fn join(&mut self) {
        if let Some(rx) = self.pending.take() {
            (self.workspace, self.completed) = rx
                .recv()
                .expect("CPU worker stopped")
                .unwrap_or_else(|e| std::panic::resume_unwind(e));
        }
    }
    pub fn previous(&mut self) -> Option<Linear> {
        // A synchronous request, format change or project boundary ends the pair.
        self.spare = Default::default();
        self.join();
        self.completed.take()
    }
    pub fn buffers(&mut self, previous: Option<Linear>) -> super::Layers {
        // The CPU still owns frame N-1. Refill the storage from N-2.
        if self.pending.is_some() {
            debug_assert!(previous.is_none());
            return std::mem::take(&mut self.spare);
        }
        let (pixels, depth) = previous.map_or_else(Default::default, |p| (p.pixels, p.depth));
        (
            pixels,
            depth,
            std::mem::take(&mut self.workspace.normal),
            std::mem::take(&mut self.workspace.albedo),
        )
    }
    pub fn recycle(&mut self) {
        if let Some(mut finished) = self.previous() {
            finished.pixels.clear();
            finished.depth.clear();
            self.spare = self.buffers(Some(finished));
        }
    }
    pub fn drain(&mut self) {
        drop(self.previous());
    }
    pub fn run(
        &mut self,
        overlap: bool,
        job: impl FnOnce(&mut Workspace) -> Option<Linear> + Send + 'static,
    ) {
        debug_assert!(self.pending.is_none());
        if overlap {
            let mut ws = std::mem::take(&mut self.workspace);
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            rayon::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let linear = job(&mut ws);
                    ws.trim();
                    (ws, linear)
                }));
                let _ = tx.send(result);
            });
            self.pending = Some(rx);
        } else {
            // Enter the pool once per film instead of waking and joining the
            // calling thread at each parallel iterator boundary.
            let ws = &mut self.workspace;
            self.completed = rayon::join(|| job(ws), || ()).0;
            ws.trim();
        }
    }
}
#[test]
fn overlapping_readback_keeps_the_latest_frame_for_retoning() {
    let mut s = Scheduler::default();
    s.run(true, |ws| {
        ws.normal.reserve(4);
        ws.albedo.reserve(4);
        Some(Linear {
            pixels: vec![glam::Vec3::X; 4],
            depth: vec![1.; 4],
        })
    });
    s.recycle();
    s.run(true, |_| {
        Some(Linear {
            pixels: vec![glam::Vec3::Y; 4],
            depth: vec![2.; 4],
        })
    });
    let (mut pixels, mut depth, normal, albedo) = s.buffers(None);
    assert!(pixels.is_empty() && depth.is_empty());
    assert!(pixels.capacity() >= 4 && depth.capacity() >= 4);
    assert!(normal.capacity() >= 4 && albedo.capacity() >= 4);
    pixels.resize(4, glam::Vec3::Z);
    depth.resize(4, 3.);
    let latest = s.previous().unwrap();
    assert_eq!(latest.pixels, [glam::Vec3::Y; 4]);
    assert_eq!(latest.depth, [2.; 4]);
}

#[test]
fn only_scratch_survives_project_switch() {
    let mut s = Scheduler::default();
    s.run(true, |ws| {
        ws.rgb.resize(98, 0);
        Some(Linear {
            pixels: vec![],
            depth: vec![],
        })
    });
    s.drain();
    assert!(s.previous().is_none());
    s.run(false, |ws| {
        assert_eq!(ws.rgb.len(), 98);
        None
    });
}
