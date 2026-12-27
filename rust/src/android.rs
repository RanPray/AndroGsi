//! Android glue over JNI: everything Rust cannot do itself is a small method on MainActivity.
use jni::objects::{JObject, JValue};
use jni::{jni_sig, jni_str, Env};
use std::sync::atomic::{AtomicUsize, Ordering};

type JResult<T> = jni::errors::Result<T>;

static VM: AtomicUsize = AtomicUsize::new(0);
static ACT: AtomicUsize = AtomicUsize::new(0);

pub fn init(app: &winit::platform::android::activity::AndroidApp) {
    VM.store(app.vm_as_ptr() as usize, Ordering::Release);
    ACT.store(app.activity_as_ptr() as usize, Ordering::Release);
}

/// Runs `f` with a JNI env and the activity, in a local frame so references never pile up.
fn with_env<T>(f: impl FnOnce(&mut Env, &JObject) -> JResult<T>) -> Option<T> {
    let vm = VM.load(Ordering::Acquire);
    if vm == 0 { return None; }
    let vm = unsafe { jni::JavaVM::from_raw(vm as *mut jni::sys::JavaVM) };
    let r: JResult<T> = vm.attach_current_thread(|env| {
        env.with_local_frame(32, |env| {
            let act = unsafe { JObject::from_raw(env, ACT.load(Ordering::Acquire) as jni::sys::jobject) };
            f(env, &act)
        })
    });
    r.map_err(|e| log::warn!("jni: {e}")).ok()
}

/// Calls a `void name(String)` method of MainActivity.
fn call(name: &'static jni::strings::JNIStr, arg: &str) {
    with_env(|env, act| {
        let a: JObject = env.new_string(arg)?.into();
        env.call_method(act, name, jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&a)])?;
        Ok(())
    });
}

/// Calls a `String name()` method of MainActivity; "" for null.
fn get(name: &'static jni::strings::JNIStr) -> String {
    with_env(|env, act| {
        let s = env.call_method(act, name, jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        if s.is_null() { return Ok(String::new()); }
        Ok(env.cast_local::<jni::objects::JString>(s)?.to_string())
    }).unwrap_or_default()
}

/// Android's file picker. `kind` comes back with the file: "rom", "apk" or "cover".
pub fn pick(kind: &str) { call(jni_str!("pick"), kind); }
/// The document picked since the last call: its kind, its name and its address.
pub fn picked() -> Option<(String, String, String)> {
    let t = get(jni_str!("picked"));
    let mut p = t.splitn(3, '\n').map(String::from);
    Some((p.next()?, p.next()?, p.next()?))
}
/// Opens a picked document (content URI) as a file.
pub fn open_uri(uri: &str) -> Option<std::fs::File> {
    use std::os::fd::FromRawFd;
    let fd = with_env(|env, act| {
        let a: JObject = env.new_string(uri)?.into();
        env.call_method(act, jni_str!("openFd"), jni_sig!("(Ljava/lang/String;)I"), &[JValue::Object(&a)])?.i()
    })?;
    (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) })
}
/// Asks for a name; it comes back through `picked`, of the kind "name".
pub fn ask_name(question: &str, now: &str) { call(jni_str!("askName"), &format!("{question}\n{now}")); }
/// Makes the picked picture a ROM's own, cut to its shape, as a PNG at `path`.
pub fn cover(uri: &str, path: &str) -> bool {
    with_env(|env, act| {
        let (a, b, w, h): (JObject, JObject, _, _) = (env.new_string(uri)?.into(), env.new_string(path)?.into(), crate::gfx::COVER.0 as i32, crate::gfx::COVER.1 as i32);
        env.call_method(act, jni_str!("cover"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;II)Z"), &[JValue::Object(&a), JValue::Object(&b), JValue::Int(w), JValue::Int(h)])?.z()
    }).unwrap_or(false)
}
/// Whether the phone is in its dark mode; its system bars follow here.
pub fn night() -> bool { get(jni_str!("night")) == "1" }
/// Keeps the app going behind others and with the screen off, under a notification that says `what`; "" ends that.
pub fn keep(what: &str) { call(jni_str!("keep"), what); }
pub fn to_back() { call(jni_str!("toBack"), ""); }
pub fn restart() { call(jni_str!("restart"), ""); }
/// One ZIP with the logs in full (LogShare.java); `device` goes in as a text of its own.
pub fn share_logs(device: &str) { call(jni_str!("shareLogs"), device); }
pub fn sdk() -> i32 { with_env(|env, _| env.get_static_field(jni_str!("android/os/Build$VERSION"), jni_str!("SDK_INT"), jni_sig!("I"))?.i()).unwrap_or(0) }
/// "Android 16, Xiaomi 25010PN30G".
pub fn phone() -> String { get(jni_str!("phone")) }
pub fn process_monitor() -> String { get(jni_str!("processMonitor")) }
/// Android's battery saving applies to the app.
pub fn battery_limited() -> bool { get(jni_str!("batteryLimited")) == "1" }
/// Android's own question, whether the app may run in the background.
pub fn ask_background() { call(jni_str!("askBackground"), ""); }
pub fn developer_options() { call(jni_str!("developerOptions"), ""); }

/// The addresses of the DNS servers of the network the phone is on.
pub fn dns() -> String { get(jni_str!("dns")) }

/// Where Android unpacked the app's programs.
pub fn native_dir() -> String { get(jni_str!("nativeDir")) }
/// The battery's temperature in tenths of a degree, and Android's word for the heat, 0 to 6.
pub fn heat() -> String { get(jni_str!("heat")) }
/// Percent, status, charger and tenths of a degree, as Android numbers them.
pub fn battery() -> String { get(jni_str!("battery")) }
pub fn timezone() -> String { get(jni_str!("timezone")) }
pub fn language() -> String { get(jni_str!("language")) }
/// Top and bottom system bar insets in pixels, or None while the view is not attached yet.
pub fn system_bar_insets() -> Option<(i32, i32)> {
    let s = get(jni_str!("insets"));
    let (t, b) = s.split_once(' ')?;
    Some((t.parse().ok()?, b.parse().ok()?))
}

/// The ROM's screen on all of the phone, which then stays on.
/// `float`: it goes into a small window when the app is left.
pub fn immersive(on: bool, float: bool) { call(jni_str!("immersive"), if !on { "" } else if float { "float" } else { "on" }); }

/// Touches and keys, as MainActivity hands them over on Android's own thread.
pub enum Event { Touch(i32, i32, f32, f32), Key(i32, i32, bool) }
pub static EVENTS: std::sync::Mutex<Vec<Event>> = std::sync::Mutex::new(Vec::new());
fn event(e: Event) { EVENTS.lock().unwrap().push(e); crate::wake(); }

type P = *mut std::ffi::c_void;
#[no_mangle] extern "system" fn Java_com_androgsi_MainActivity_touch(_: P, _: P, id: i32, phase: i32, x: f32, y: f32) { event(Event::Touch(id, phase, x, y)); }
#[no_mangle] extern "system" fn Java_com_androgsi_MainActivity_key(_: P, _: P, code: i32, scan: i32, down: u8) { event(Event::Key(code, scan, down != 0)); }
