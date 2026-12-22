//! OIDN study only. The loader and C declarations are adapted from Vork,
//! crates/vork-render/src/denoise.rs at 7d71975b74af1fa1dc1c154baa15ff995889c856.
//! Copyright (c) 2026 Nullframe, Inc. MIT, see integrations/vork.LICENSE.
//! The external OIDN runtime is not redistributed. Use the 2.x buffer API (tested on 2.3.3).
use crate::film::Layers;
use glam::Vec3;
use rayon::prelude::*;
use std::{
    ffi::{c_char, c_void, CStr},
    path::Path,
    ptr::null_mut,
    time::Instant,
};
type Handle = *mut c_void;

macro_rules! api {
    ($($(#[$meta:meta])* $name:ident: $symbol:literal ($($arg:ty),*) -> $ret:ty;)*) => {
        struct Api { $($(#[$meta])* $name: unsafe extern "C" fn($($arg),*) -> $ret,)* _library: libloading::Library }
        impl Api {
            unsafe fn load(path: &std::path::Path) -> Result<Self, libloading::Error> {
                #[cfg(target_os="windows")]
                let loaded = unsafe { libloading::os::windows::Library::load_with_flags(path, 0x1100) }.map(Into::into);
                #[cfg(not(target_os="windows"))]
                let loaded = unsafe { libloading::Library::new(path) };
                let library: libloading::Library = loaded?;
                Ok(Self { $($(#[$meta])* $name: *unsafe { library.get::<unsafe extern "C" fn($($arg),*) -> $ret>(concat!($symbol, "\0").as_bytes()) }?,)* _library: library })
            }
        }
    }
}
api! {
    #[cfg(windows)]
    count: "oidnGetNumPhysicalDevices" () -> i32;
    #[cfg(windows)]
    physical_int: "oidnGetPhysicalDeviceInt" (i32, *const c_char) -> i32;
    #[cfg(windows)]
    physical_data: "oidnGetPhysicalDeviceData" (i32, *const c_char, *mut usize) -> *const c_void;
    #[cfg(windows)]
    new_by_id: "oidnNewDeviceByID" (i32) -> Handle;
    #[cfg(windows)]
    shared_win32: "oidnNewSharedBufferFromWin32Handle" (Handle, u32, Handle, *const c_void, usize) -> Handle;
    new_device: "oidnNewDevice" (i32) -> Handle;
    device_int: "oidnGetDeviceInt" (Handle, *const c_char) -> i32;
    commit_device: "oidnCommitDevice" (Handle) -> ();
    release_device: "oidnReleaseDevice" (Handle) -> ();
    error: "oidnGetDeviceError" (Handle, *mut *const c_char) -> i32;
    new_buffer: "oidnNewBuffer" (Handle, usize) -> Handle;
    release_buffer: "oidnReleaseBuffer" (Handle) -> ();
    write: "oidnWriteBuffer" (Handle, usize, usize, *const c_void) -> ();
    read: "oidnReadBuffer" (Handle, usize, usize, *mut c_void) -> ();
    new_filter: "oidnNewFilter" (Handle, *const c_char) -> Handle;
    release_filter: "oidnReleaseFilter" (Handle) -> ();
    image: "oidnSetFilterImage" (Handle, *const c_char, Handle, i32, usize, usize, usize, usize, usize) -> ();
    boolean: "oidnSetFilterBool" (Handle, *const c_char, bool) -> ();
    integer: "oidnSetFilterInt" (Handle, *const c_char, i32) -> ();
    commit_filter: "oidnCommitFilter" (Handle) -> ();
    execute: "oidnExecuteFilter" (Handle) -> ();
}

mod shared;
pub use shared::Shared;
struct Study {
    api: Api,
    device: Handle,
    filter: Handle,
    buffers: [Handle; 4],
}
impl Drop for Study {
    fn drop(&mut self) {
        unsafe {
            if !self.filter.is_null() {
                (self.api.release_filter)(self.filter);
            }
            for &b in &self.buffers {
                if !b.is_null() {
                    (self.api.release_buffer)(b);
                }
            }
            if !self.device.is_null() {
                (self.api.release_device)(self.device);
            }
        }
    }
}
impl Study {
    unsafe fn check(&self) {
        let mut msg = std::ptr::null();
        let code = (self.api.error)(self.device, &mut msg);
        if code != 0 {
            let detail = if msg.is_null() {
                "no details".into()
            } else {
                CStr::from_ptr(msg).to_string_lossy()
            };
            panic!("OIDN error {code}: {detail}");
        }
    }
}

pub fn measure(path: &Path, w: usize, h: usize, passes: &Layers) -> (Vec<Vec3>, serde_json::Value) {
    let n = w.checked_mul(h).unwrap();
    assert_eq!(std::mem::size_of::<Vec3>(), 12);
    assert!([passes.0.len(), passes.2.len(), passes.3.len()]
        .iter()
        .all(|&len| len == n));
    let bytes = n.checked_mul(12).unwrap();
    unsafe {
        let begin = Instant::now();
        let api = Api::load(path).expect("Load OIDN 2.x");
        const CUDA: i32 = 3;
        let device = (api.new_device)(CUDA);
        let mut s = Study {
            api,
            device,
            filter: null_mut(),
            buffers: [null_mut(); 4],
        };
        s.check();
        assert!(!device.is_null(), "CUDA is unavailable");
        let a = &s.api;
        (a.commit_device)(device);
        s.check();
        assert_eq!(
            (a.device_int)(device, c"type".as_ptr()),
            CUDA,
            "Unexpected CPU fallback"
        );
        let version = (a.device_int)(device, c"version".as_ptr());
        assert_eq!(version / 10000, 2, "Use the OIDN 2.x ABI");
        s.filter = (a.new_filter)(device, c"RT".as_ptr());
        s.check();
        assert!(!s.filter.is_null());
        for (i, key) in [c"color", c"albedo", c"normal", c"output"]
            .iter()
            .enumerate()
        {
            s.buffers[i] = (a.new_buffer)(device, bytes);
            s.check();
            assert!(!s.buffers[i].is_null());
            (a.image)(s.filter, key.as_ptr(), s.buffers[i], 3, w, h, 0, 0, 0); // FLOAT3
        }
        (a.boolean)(s.filter, c"hdr".as_ptr(), true);
        (a.integer)(s.filter, c"quality".as_ptr(), 6); // OIDN_QUALITY_HIGH
        (a.integer)(s.filter, c"maxMemoryMB".as_ptr(), 768);
        (a.commit_filter)(s.filter);
        s.check();
        let setup = begin.elapsed().as_secs_f64();
        let mut times = Vec::new();
        let mut out = vec![Vec3::ZERO; n];
        for _ in 0..4 {
            let start = Instant::now();
            // The trace normal guide encodes signed normals in [0,1].
            let color: Vec<_> = passes
                .0
                .par_iter()
                .map(|p| p.clamp(Vec3::ZERO, Vec3::splat(70.)))
                .collect();
            let albedo: Vec<_> = passes
                .3
                .par_iter()
                .map(|p| p.clamp(Vec3::ZERO, Vec3::ONE))
                .collect();
            let normal: Vec<_> = passes
                .2
                .par_iter()
                .map(|p| {
                    if *p == Vec3::ZERO {
                        Vec3::ZERO
                    } else {
                        (*p * 2. - Vec3::ONE).normalize_or_zero()
                    }
                })
                .collect();
            for (i, plane) in [&color, &albedo, &normal].iter().enumerate() {
                (a.write)(s.buffers[i], 0, bytes, plane.as_ptr().cast());
            }
            (a.execute)(s.filter);
            s.check();
            (a.read)(s.buffers[3], 0, bytes, out.as_mut_ptr().cast());
            s.check();
            times.push(start.elapsed().as_secs_f64());
        }
        assert!(
            out.par_iter().all(|p| p.is_finite()),
            "Non-finite OIDN output"
        );
        (
            out,
            serde_json::json!({"version":version,"device":"CUDA","setup_s":setup,"cold_s":setup+times[0],"passes_s":times,"scratch_limit_mib":768}),
        )
    }
}
