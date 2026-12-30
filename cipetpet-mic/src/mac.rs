unsafe extern "C" {
    fn mic_snapshot(out: *mut f32, from: usize, max: usize) -> usize;
    fn mic_start() -> i32;
    fn mic_stop();
    fn mic_count() -> usize;
    fn mic_take(out: *mut f32, n: usize);
    fn mic_peak() -> f32;
    fn mic_settings();
    fn has_input() -> i32;
    fn read_audio(
        path: *const std::ffi::c_char,
        ctx: *mut std::ffi::c_void,
        append: extern "C" fn(*mut std::ffi::c_void, *const f32, usize),
    ) -> u32;
}

pub fn decode_file(path: &std::path::Path) -> Option<(Vec<f32>, u32)> {
    extern "C" fn append(ctx: *mut std::ffi::c_void, data: *const f32, n: usize) {
        // read_audio calls synchronously, and the input buffer lives for the call.
        unsafe {
            (*ctx.cast::<Vec<f32>>()).extend_from_slice(std::slice::from_raw_parts(data, n));
        }
    }
    let mut pcm = vec![];
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let rate = unsafe { read_audio(path.as_ptr(), std::ptr::from_mut(&mut pcm).cast(), append) };
    (rate > 0 && !pcm.is_empty()).then_some((pcm, rate))
}

pub fn available() -> bool {
    unsafe { has_input() != 0 }
}
pub fn start() -> i32 {
    unsafe { mic_start() }
}
pub fn settings() {
    unsafe { mic_settings() }
}
pub fn level() -> f32 {
    unsafe { mic_peak() }
}
pub fn samples(from: usize) -> Vec<f32> {
    unsafe {
        let n = mic_snapshot(std::ptr::null_mut(), from, 0);
        let mut v = vec![0.; n];
        let len = mic_snapshot(v.as_mut_ptr(), from, n);
        v.truncate(len);
        v
    }
}
pub fn finish() -> Vec<f32> {
    unsafe {
        mic_stop();
        let n = mic_count();
        let mut samples = vec![0f32; n];
        mic_take(samples.as_mut_ptr(), n);
        samples
    }
}
