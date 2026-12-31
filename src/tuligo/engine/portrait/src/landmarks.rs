//! Optional one-time CPU detector. Only the fitter links to libloading.
//! The runtime command consumes numeric controls, never a dynamic library.
use crate::Result;
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CString},
    path::Path,
};
type Handle = *mut c_void;

struct Owned(Handle, unsafe extern "C" fn(Handle));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
fn check(status: i32) -> Result<()> {
    if status != 0 {
        return Err(format!("LiteRT error {status}").into());
    }
    Ok(())
}

pub fn detect(lib: &Path, model: &Path, pixels: &[u8]) -> Result<Vec<[f64; 3]>> {
    let path = CString::new(model.to_str().ok_or("model path must be UTF-8")?)?;
    // SAFETY: caller supplies a trusted LiteRT C runtime. Handles are uniquely
    // owned and dropped before the library. Check tensor sizes before copying.
    unsafe {
        let dll = Library::new(lib.canonicalize()?)?;
        macro_rules! api { ($name:ident,($($arg:ty),*) -> $ret:ty) => {
   *dll.get::<unsafe extern "C" fn($($arg),*) -> $ret>(stringify!($name).as_bytes())?
  }}
        let free_model = api!(TfLiteModelDelete,(Handle)->());
        let free_interp = api!(TfLiteInterpreterDelete,(Handle)->());
        let handle = api!(TfLiteModelCreateFromFile,(*const c_char)->Handle)(path.as_ptr());
        if handle.is_null() {
            return Err("bad LiteRT model".into());
        }
        let net = Owned(handle, free_model);
        let handle =
            api!(TfLiteInterpreterCreate,(Handle,Handle)->Handle)(net.0, std::ptr::null_mut());
        if handle.is_null() {
            return Err("LiteRT interpreter unavailable".into());
        }
        let interp = Owned(handle, free_interp);
        if api!(TfLiteInterpreterGetInputTensorCount,(Handle)->i32)(interp.0) != 1
            || api!(TfLiteInterpreterGetOutputTensorCount,(Handle)->i32)(interp.0) != 2
        {
            return Err("expected one input and two outputs".into());
        }
        check(api!(TfLiteInterpreterAllocateTensors,(Handle)->i32)(
            interp.0,
        ))?;
        let size = api!(TfLiteTensorByteSize,(Handle)->usize);
        let kind = api!(TfLiteTensorType,(Handle)->i32);
        let input = api!(TfLiteInterpreterGetInputTensor,(Handle,i32)->Handle)(interp.0, 0);
        if input.is_null() || size(input) != pixels.len() || kind(input) != 3 {
            return Err("expected uint8 RGB crop".into());
        }
        check(
            api!(TfLiteTensorCopyFromBuffer,(Handle,*const c_void,usize)->i32)(
                input,
                pixels.as_ptr().cast(),
                pixels.len(),
            ),
        )?;
        check(api!(TfLiteInterpreterInvoke,(Handle)->i32)(interp.0))?;
        let get = api!(TfLiteInterpreterGetOutputTensor,(Handle,i32)->Handle);
        let copy = api!(TfLiteTensorCopyToBuffer,(Handle,Handle,usize)->i32);
        let mut xy = vec![0f32; 729 * 2];
        let mut var = vec![0f32; 729];
        for i in 0..2 {
            let t = get(interp.0, i);
            if t.is_null() || kind(t) != 1 {
                return Err("expected float32 outputs".into());
            }
            let dest = match size(t) {
                5832 => &mut xy,
                2916 => &mut var,
                _ => return Err("unexpected GLR output".into()),
            };
            check(copy(t, dest.as_mut_ptr().cast(), size(t)))?;
        }
        if var.iter().any(|&x| !x.is_finite() || x < 0.)
            || !xy.iter().all(|x| x.is_finite())
            || xy == vec![0.; 1458]
        {
            return Err("invalid GLR prediction".into());
        }
        Ok(xy
            .chunks_exact(2)
            .zip(var)
            .map(|(p, v)| [p[0] as f64, p[1] as f64, (v as f64).sqrt()])
            .collect())
    }
}
