//! ViceCrew, a gang for GTA VI: a VISE plugin.

pub mod bare;
pub mod bridge;
pub mod cars;
pub mod cast;
pub mod closeup;
pub mod controls;
pub mod crew;
pub mod doors;
pub mod focus;
pub mod follow;
pub mod furniture;
pub mod game;
pub mod glass;
pub mod heist;
pub mod keys;
pub mod language;
pub mod lights;
pub mod lines;
pub mod marks;
pub mod official;
pub mod phone;
pub mod placard;
mod placing;
pub mod pocket;
pub mod prompts;
pub mod props;
pub mod recruits;
#[cfg(feature = "rehearsal")]
pub mod probe;
#[cfg(feature = "rehearsal")]
pub mod rehearse;
pub mod screen;
pub mod street;
pub mod talk;
pub mod thread;
pub mod typing;
pub mod war;
pub mod voice;
pub mod wardrobe;
pub mod way;
pub mod window;
pub mod world;

use game::Mod;
use bridge::{Handle, PluginInfo, Host, Bridge, View};
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

/// The mod, none after it was turned off, and what VISE gave to call it: that one always goes back on exit.
static MOD: Mutex<Option<(Option<Mod>, Handle)>> = Mutex::new(None);

const VERSION: &str = env!("CARGO_PKG_VERSION");

extern "C" fn tick(_: *mut c_void, dt: f64) {
    // A call from inside another does not wait: that frame is already being taken care of.
    let Ok(mut keeps) = MOD.try_lock() else { return };
    let Some((whole, _)) = keeps.as_mut() else { return };
    let Some(m) = whole.as_mut() else { return };
    #[cfg(feature = "rehearsal")]
    if window::asked_to_leave() {
        m.shut_down(true);
        *whole = None;
        return;
    }
    if let Err(error) = catch_unwind(AssertUnwindSafe(|| m.update(dt))) {
        let text = error.downcast_ref::<String>().cloned().or_else(|| error.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        m.bridge().log_line(&format!("error, the mod was turned off: {text}"));
        // The game goes on without the mod. What it held is released.
        let _ = catch_unwind(AssertUnwindSafe(|| m.shut_down(true)));
        *whole = None;
    }
}

/// # Safety
/// Called by VISE with its table and descriptor.
#[no_mangle]
pub unsafe extern "C" fn vise_plugin_init(h: *const Host, f: *mut PluginInfo) -> i32 {
    const ARGUMENT: i32 = 1;
    const OTHER_VERSION: i32 = 2;
    if h.is_null() || f.is_null() {
        return ARGUMENT;
    }
    if (*h).largest != 1 || ((*h).size as usize) < std::mem::size_of::<Host>() {
        return OTHER_VERSION;
    }
    let mut handle = Handle::default();
    let r = ((*h).register_tick)((*h).ctx, tick, std::ptr::null_mut(), &mut handle);
    if r != 0 {
        return r;
    }
    *f = PluginInfo {
        size: std::mem::size_of::<PluginInfo>() as u32,
        largest: 1,
        smallest: 1,
        name: View::from("vicecrew"),
        version: View::from(VERSION),
        author: View::from("pdkomito"),
    };
    let p = Bridge::new(h, window::ACTUAL);
    p.log_line(&format!("version {VERSION} loaded; VISE {}.{}", (*h).largest, (*h).smallest));
    // Next to the executable, like every VISE plugin.
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("plugins").join("vicecrew")));
    let found = beside.map(|a| vicecrew_core::art::look_in(&a)).unwrap_or_default();
    if !found.is_empty() {
        p.log_line(&format!("art from the folder plugins/vicecrew: {}", found.join(", ")));
    }
    let mut m = Mod::new(p);
    m.listen();
    if !m.work_apart() {
        m.bridge().log_line("Windows did not give a thread: the keys and the pad are read in the frame");
    }
    if let Ok(mut keeps) = MOD.lock() {
        *keeps = Some((Some(m), handle));
    }
    0
}

/// # Safety
/// Called by VISE on exit.
#[no_mangle]
pub unsafe extern "C" fn vise_plugin_shutdown(h: *const Host) {
    let Ok(mut keeps) = MOD.lock() else { return };
    if let Some((m, handle)) = keeps.take() {
        if !h.is_null() {
            ((*h).unregister_tick)((*h).ctx, handle);
        }
        if let Some(mut m) = m {
            m.shut_down(false);
        }
    }
}
