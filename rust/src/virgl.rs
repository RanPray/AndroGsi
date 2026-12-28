//! Acceleration for the system's graphics: its OpenGL calls, as Mesa's virgl driver writes them, are carried out by virglrenderer
//! on the phone's own OpenGL ES. The library is looked for when a system starts; without it androgpu only shows pictures.
//! It has one state for the whole process and keeps to one thread, so everything here is called from androgpu's.
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::ffi::{c_char, c_int, c_void, CString};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Iov { pub base: *mut u8, pub len: usize }
#[repr(C)]
struct Wanted { version: c_int, shared: bool, major: c_int, minor: c_int, compat: c_int }
#[repr(C)]
struct Callbacks {
    version: c_int,
    write_fence: unsafe extern "C" fn(*mut c_void, u32),
    create: unsafe extern "C" fn(*mut c_void, c_int, *const Wanted) -> *mut c_void,
    destroy: unsafe extern "C" fn(*mut c_void, *mut c_void),
    current: unsafe extern "C" fn(*mut c_void, c_int, *mut c_void) -> c_int,
    rest: [*mut c_void; 4],
}

unsafe extern "C" fn fence(_: *mut c_void, _: u32) {}
unsafe extern "C" fn create(_: *mut c_void, _: c_int, w: *const Wanted) -> *mut c_void { egl().map_or(std::ptr::null_mut(), |e| unsafe { e.context(&*w) }) }
unsafe extern "C" fn destroy(_: *mut c_void, c: *mut c_void) { if let Some(e) = egl() { unsafe { (e.api.eglDestroyContext)(e.display, c); } } }
unsafe extern "C" fn current(_: *mut c_void, _: c_int, c: *mut c_void) -> c_int {
    let none = std::ptr::null_mut();
    egl().map_or(-1, |e| unsafe { (e.api.eglMakeCurrent)(e.display, none, none, c) as c_int - 1 })
}
unsafe extern "C" fn say(level: c_int, text: *const c_char, _: *mut c_void) {
    // Errors and warnings; the rest is a line for each step.
    if level <= 2 { return; }
    log::info!("virgl: {}", unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().trim_end());
}

macro_rules! api { ($api:ident, $before:literal: $($name:ident($($a:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    struct $api { $($name: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
    impl $api {
        /// Safety: the types here are those of the library's header.
        unsafe fn load(lib: *mut c_void) -> Option<$api> { unsafe { Some($api { $($name: {
            let f = libc::dlsym(lib, concat!($before, stringify!($name), "\0").as_ptr().cast());
            if f.is_null() { log::error!("virgl: no {}", stringify!($name)); return None; }
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(f)
        },)* }) } }
    }
} }
api! { EglApi, "":
    eglGetDisplay(*mut c_void) -> *mut c_void;
    eglInitialize(*mut c_void, *mut i32, *mut i32) -> u32;
    eglBindAPI(u32) -> u32;
    eglChooseConfig(*mut c_void, *const i32, *mut *mut c_void, i32, *mut i32) -> u32;
    eglCreateContext(*mut c_void, *mut c_void, *mut c_void, *const i32) -> *mut c_void;
    eglDestroyContext(*mut c_void, *mut c_void) -> u32;
    eglMakeCurrent(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> u32;
    eglReleaseThread() -> u32;
    eglGetProcAddress(*const c_char) -> *mut c_void;
}

/// OpenGL ES without a window. The phone's own; a library with Android's names can take its place.
struct Egl { api: EglApi, display: *mut c_void, config: *mut c_void }
// Safety: EGL's display and configurations may be used on any thread.
unsafe impl Send for Egl {}
unsafe impl Sync for Egl {}
/// The context that virglrenderer makes first.
static ROOT: std::sync::atomic::AtomicPtr<c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
/// The one in use. One for each choice of a driver stays for good: EGL's displays do, too.
static EGL: std::sync::atomic::AtomicPtr<Egl> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
fn egl() -> Option<&'static Egl> { unsafe { EGL.load(SeqCst).as_ref() } }

/// Mesa's Turnip instead of the phone's own driver, with Mesa's OpenGL ES on it (turnip/build.sh). Only Adreno GPUs know it.
pub fn turnip_offered(gpu: &str) -> bool {
    #[cfg(target_os = "android")]
    return gpu.contains("Adreno") && std::path::Path::new(&format!("{}/libEGL_turnip.so", crate::android::native_dir())).exists();
    #[cfg(not(target_os = "android"))]
    gpu.contains("Adreno")
}
/// Has the libraries that are loaded next take the driver that is chosen: Mesa and libepoxy (gpu/build.sh) look here.
fn choose(turnip: bool) {
    let cache = crate::data_dir().join("shaders").to_string_lossy().into_owned();
    // On a computer without an Adreno: the same OpenGL ES on Mesa's Vulkan for the CPU.
    let computer = cfg!(not(target_os = "android"));
    for (name, value) in [("MESA_LOADER_DRIVER_OVERRIDE", "zink"), ("EGL_PLATFORM", "surfaceless"), ("MESA_SHADER_CACHE_DIR", &cache[..]),
        if computer { ("LIBGL_ALWAYS_SOFTWARE", "1") } else { ("ANDROGSI_EGL", "libEGL_turnip.so") }, if computer { ("LIBGL_KOPPER_DISABLE", "0") } else { ("ANDROGSI_GLES", "libGLESv2_turnip.so") }] {
        // Safety: nothing else in the app changes or reads these.
        if turnip { unsafe { std::env::set_var(name, value) } } else if name != "EGL_PLATFORM" || !computer { unsafe { std::env::remove_var(name) } }
    }
}

impl Egl {
    fn open(turnip: bool) -> Option<Egl> {
        choose(turnip);
        let none = std::ptr::null_mut();
        unsafe {
            let lib = libc::dlopen(if cfg!(target_os = "android") && turnip { c"libEGL_turnip.so" } else if cfg!(target_os = "android") { c"libEGL.so" } else { c"libEGL.so.1" }.as_ptr(), libc::RTLD_NOW);
            if lib.is_null() { log::error!("virgl: {}", std::ffi::CStr::from_ptr(libc::dlerror()).to_string_lossy()); return None; }
            let api = EglApi::load(lib)?;
            let display = (api.eglGetDisplay)(none);
            let (mut config, mut n) = (none, 0);
            // A surface of its own kind (pixel buffer), OpenGL ES 3, 8 bits for each colour.
            let want = [0x3033, 1, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3038];
            let ok = (api.eglInitialize)(display, none.cast(), none.cast()) != 0 && (api.eglBindAPI)(0x30A0) != 0
                && (api.eglChooseConfig)(display, want.as_ptr(), &mut config, 1, &mut n) != 0 && n == 1;
            ok.then_some(Egl { api, display, config })
        }
    }
    unsafe fn context(&self, w: &Wanted) -> *mut c_void {
        let a = [0x3098, w.major, 0x30FB, w.minor, 0x3038];
        unsafe {
            // What it asks for is per thread.
            (self.api.eglBindAPI)(0x30A0);
            // All see the pictures of the first. The one that is current, as virglrenderer has it, is none right after a program's end: what
            // came next saw nothing of the others, and the whole start stayed black.
            let with = if w.shared { ROOT.load(SeqCst) } else { std::ptr::null_mut() };
            let c = (self.api.eglCreateContext)(self.display, self.config, with, a.as_ptr());
            if c.is_null() { log::error!("virgl: no context {}.{}", w.major, w.minor); } else if !w.shared { ROOT.store(c, SeqCst); }
            c
        }
    }
}

api! { Api, "virgl_renderer_":
    init(*mut c_void, c_int, *mut Callbacks) -> c_int;
    get_cap_set(u32, *mut u32, *mut u32);
    fill_caps(u32, u32, *mut c_void);
    context_create(u32, u32, *const c_char) -> c_int;
    context_destroy(u32);
    ctx_attach_resource(c_int, c_int);
    ctx_detach_resource(c_int, c_int);
    resource_create(*mut [u32; 11], *mut Iov, u32) -> c_int;
    resource_unref(u32);
    resource_attach_iov(c_int, *mut Iov, c_int) -> c_int;
    resource_detach_iov(c_int, *mut *mut Iov, *mut c_int);
    transfer_write_iov(u32, u32, c_int, u32, u32, *mut [u32; 6], u64, *mut Iov, u32) -> c_int;
    transfer_read_iov(u32, u32, u32, u32, u32, *mut [u32; 6], u64, *mut Iov, c_int) -> c_int;
    submit_cmd(*mut c_void, c_int, c_int) -> c_int;
    force_ctx_0();
    cleanup(*mut c_void);
}

/// `drawn`: 0 before the system's first commands, then one more for each picture shown.
pub struct Virgl { lib: *mut c_void, api: Api, calls: Box<Callbacks>, drawn: Cell<u32> }
/// What the phone's OpenGL ES calls its GPU.
pub static NAME: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// The library is in use. The system before this one lets go of it on its own thread, a moment after its end.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Until the system before has let go of the GPU. A start that began in between drew nothing but backgrounds in 3 of 10 tests, and
/// in none of 12 that began after.
pub fn settle() {
    let began = std::time::Instant::now();
    while TAKEN.load(SeqCst) && began.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(20)); }
}

fn library() -> String {
    #[cfg(target_os = "android")]
    return format!("{}/libvirglrenderer.so", crate::android::native_dir());
    #[cfg(not(target_os = "android"))]
    "libvirglrenderer.so.1".into()
}
/// Whether this APK was built with it.
pub fn offered() -> bool { cfg!(not(target_os = "android")) || std::path::Path::new(&library()).exists() }
/// There from the system's first commands until pictures were shown: a fault in the GPU's driver ends the whole app.
fn trying() -> std::path::PathBuf { crate::data_dir().join("gpu-trying") }

/// Whether the ROM may draw with it. Asked before a start, because the ROM is told which driver to use.
pub fn usable() -> bool {
    if !crate::settings::accelerated() || !offered() { return false; }
    if trying().exists() {
        let _ = std::fs::remove_file(trying());
        if crate::settings::get("driver").is_some() {
            log::error!("virgl: the app ended while Turnip drew its first pictures the last time, so the phone's own driver draws now");
            crate::settings::set("driver", "");
        } else {
            log::error!("virgl: the app ended while it drew its first pictures the last time, so the CPU draws now. Settings can turn it on again");
            crate::settings::set("gpu", "off");
            return false;
        }
    }
    let name = CString::new(library()).unwrap();
    let lib = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW) };
    if !lib.is_null() { unsafe { libc::dlclose(lib); } } else { log::info!("virgl: not there, the system draws with the CPU"); return false; }
    let turnip = crate::settings::get("driver").is_some();
    static OPEN: std::sync::Mutex<[Option<&'static Egl>; 2]> = std::sync::Mutex::new([None; 2]);
    let mut open = OPEN.lock().unwrap();
    for t in if turnip { &[true, false][..] } else { &[false] } {
        match open[*t as usize].or_else(|| Some(&*Box::leak(Box::new(Egl::open(*t)?)))) {
            Some(e) => {
                open[*t as usize] = Some(e);
                choose(*t);
                EGL.store(std::ptr::from_ref(e).cast_mut(), SeqCst);
                return true;
            }
            None => log::error!("virgl: no OpenGL ES 3 {}", if *t { "on Turnip, so the phone's own driver draws" } else { "here" }),
        }
    }
    false
}

impl Drop for Virgl {
    fn drop(&mut self) {
        // The library goes, too: what its cleanup leaves behind made some later starts draw nothing but black.
        unsafe { (self.api.cleanup)(std::ptr::null_mut()); if let Some(e) = egl() { (e.api.eglReleaseThread)(); } libc::dlclose(self.lib); }
        TAKEN.store(false, SeqCst);
    }
}

impl Virgl {
    /// On the thread that will make every other call, after `usable` said yes.
    pub fn start() -> Option<Virgl> {
        let name = CString::new(library()).unwrap();
        unsafe {
            let lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW);
            let api = Api::load(lib)?;
            type Log = unsafe extern "C" fn(unsafe extern "C" fn(c_int, *const c_char, *mut c_void), *mut c_void, *mut c_void);
            let log = libc::dlsym(lib, c"virgl_set_log_callback".as_ptr());
            if !log.is_null() { std::mem::transmute::<*mut c_void, Log>(log)(say, std::ptr::null_mut(), std::ptr::null_mut()); }
            let began = std::time::Instant::now();
            while TAKEN.swap(true, SeqCst) {
                if began.elapsed().as_secs() >= 5 { log::error!("virgl: the ROM before this one still holds the GPU"); return None; }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // From here on its end gives the library back.
            let mut v = Virgl { lib, api, calls: Box::new(Callbacks { version: 1, write_fence: fence, create, destroy, current, rest: [std::ptr::null_mut(); 4] }), drawn: Cell::new(0) };
            let r = (v.api.init)((&raw mut *v.calls).cast(), 0, &mut *v.calls);
            if r != 0 { log::error!("virgl: cannot start: {r}"); return None; }
            (v.api.force_ctx_0)();
            let f = egl().map_or(std::ptr::null_mut(), |e| (e.api.eglGetProcAddress)(c"glGetString".as_ptr()));
            if !f.is_null() {
                let t = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> *const c_char>(f)(0x1F01);
                if !t.is_null() { *NAME.lock().unwrap() = std::ffi::CStr::from_ptr(t).to_string_lossy().into_owned(); }
            }
            log::info!("virgl: the system's OpenGL runs on the phone's GPU: {}", NAME.lock().unwrap());
            Some(v)
        }
    }

    /// The highest version of a set of abilities, and its size. Sets 1 and 2 are OpenGL's.
    pub fn abilities(&self, set: u32) -> (u32, u32) { let (mut v, mut n) = (0, 0); unsafe { (self.api.get_cap_set)(set, &mut v, &mut n) }; (v, n) }
    pub fn fill(&self, set: u32, version: u32) -> Vec<u8> {
        let mut b = vec![0u8; self.abilities(set).1 as usize];
        if !b.is_empty() { unsafe { (self.api.fill_caps)(set, version, b.as_mut_ptr().cast()) } }
        b
    }
    pub fn context(&self, id: u32, on: bool) -> bool {
        unsafe { if on { return (self.api.context_create)(id, 7, c"AndroGsi".as_ptr()) == 0; } (self.api.context_destroy)(id); }
        true
    }
    pub fn link(&self, context: u32, resource: u32, on: bool) { unsafe { (if on { self.api.ctx_attach_resource } else { self.api.ctx_detach_resource })(context as _, resource as _) } }
    /// `a`: number, target, format, bind, width, height, depth, layers, last level, samples, flags.
    pub fn create(&self, mut a: [u32; 11]) -> bool { unsafe { (self.api.resource_create)(&mut a, std::ptr::null_mut(), 0) == 0 } }
    pub fn free(&self, resource: u32) { unsafe { self.detach(resource); (self.api.resource_unref)(resource) } }
    /// Safety: `iov` stays where it is, and so does what it points at, until `detach` or `free`.
    pub unsafe fn attach(&self, resource: u32, iov: &mut [Iov]) -> bool { unsafe { (self.api.resource_attach_iov)(resource as _, iov.as_mut_ptr(), iov.len() as _) == 0 } }
    pub fn detach(&self, resource: u32) { let (mut p, mut n) = (std::ptr::null_mut(), 0); unsafe { (self.api.resource_detach_iov)(resource as _, &mut p, &mut n) } }
    /// Between the system's memory (what is attached) and the GPU. `part`: x, y, z, width, height, depth.
    pub fn transfer(&self, up: bool, resource: u32, context: u32, level: u32, stride: (u32, u32), mut part: [u32; 6], offset: u64) -> bool {
        unsafe {
            (if up { (self.api.transfer_write_iov)(resource, context, level as _, stride.0, stride.1, &mut part, offset, std::ptr::null_mut(), 0) }
            else { (self.api.transfer_read_iov)(resource, context, level, stride.0, stride.1, &mut part, offset, std::ptr::null_mut(), 0) }) == 0
        }
    }
    /// The pixels of a part of a picture, row after row.
    pub fn read(&self, resource: u32, [x, y, w, h]: [u32; 4]) -> Option<Vec<u8>> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        let mut iov = Iov { base: px.as_mut_ptr(), len: px.len() };
        unsafe {
            (self.api.force_ctx_0)();
            ((self.api.transfer_read_iov)(resource, 0, 0, w * 4, 0, &mut [x, y, 0, w, h, 1], 0, &mut iov, 1) == 0).then_some(px)
        }
    }
    pub fn submit(&self, context: u32, words: &mut [u32]) -> bool {
        if self.drawn.get() == 0 { let _ = std::fs::write(trying(), ""); self.drawn.set(1); }
        unsafe { (self.api.submit_cmd)(words.as_mut_ptr().cast(), context as _, words.len() as _) == 0 }
    }
    /// A picture was shown. 60 after the first commands: the GPU's driver works.
    pub fn shown(&self) {
        let n = self.drawn.get();
        if (1..=60).contains(&n) { self.drawn.set(n + 1); if n == 60 { let _ = std::fs::remove_file(trying()); } }
    }
}

#[cfg(test)]
mod tests {
    /// One system after another in one process, each on a thread of its own. Needs the library, and an OpenGL ES.
    #[test]
    fn again() {
        if !super::usable() { eprintln!("no virglrenderer here"); return; }
        for _ in 0..3 {
            std::thread::spawn(|| {
                let v = super::Virgl::start().unwrap();
                assert!(v.context(1, true) && v.create([1, 2, 67, 2, 64, 64, 1, 1, 0, 0, 1]));
                // A program ends, and the next one starts.
                v.context(1, false);
                assert!(v.context(2, true));
            }).join().unwrap();
        }
    }
    /// A program that starts in between leaves the drawing of the one before in its own place.
    #[test]
    fn between() {
        if !super::usable() { eprintln!("no virglrenderer here"); return; }
        std::thread::spawn(|| {
            let v = super::Virgl::start().unwrap();
            assert!(v.context(1, true) && v.create([1, 2, 67, 2, 64, 64, 1, 1, 0, 0, 1]));
            v.link(1, 1, true);
            let clear = |c: [f32; 4]| [8 << 16 | 7, 4, c[0].to_bits(), c[1].to_bits(), c[2].to_bits(), c[3].to_bits(), 0, 0, 0];
            // A surface of the picture, which is then what is drawn into.
            let mut first = vec![5 << 16 | 8 << 8 | 1, 5, 1, 67, 0, 0, 3 << 16 | 5, 1, 0, 5];
            first.extend(clear([1.0, 0.0, 0.0, 1.0]));
            assert!(v.submit(1, &mut first));
            assert!(v.context(2, true));
            assert!(v.submit(1, &mut clear([0.0, 1.0, 0.0, 1.0])));
            assert_eq!(v.read(1, [32, 32, 1, 1]).unwrap(), [0, 255, 0, 255]);
        }).join().unwrap();
    }
}
