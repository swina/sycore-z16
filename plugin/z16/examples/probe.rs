//! A tiny CLAP host to check the built plugin without a DAW:
//! `cargo run --example probe --release -- <path to the .clap> [--gui]`
//!
//! Plays a chord, saves the state, restores it in a second instance running beside the first,
//! compares the two renders, and unloads the library. With `--gui` (Windows) it opens and closes the
//! plugin's window inside a hidden one instead; the page's messages are in the plugin's log.

use clap_sys::{
    audio_buffer::clap_audio_buffer, entry::clap_plugin_entry, events::*, ext::state::*,
    factory::plugin_factory::*, fixedpoint::CLAP_BEATTIME_FACTOR, host::clap_host, plugin::clap_plugin, process::*,
    stream::*, version::CLAP_VERSION,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

const SR: f64 = 48000.0;
const N: usize = 512;
const CH: usize = 16;

unsafe extern "C" fn host_ext(_: *const clap_host, id: *const c_char) -> *const c_void {
    use clap_sys::ext::gui::{clap_host_gui, CLAP_EXT_GUI};
    unsafe extern "C" fn size(_: *const clap_host, _: u32, _: u32) -> bool {
        true
    }
    unsafe extern "C" fn closed(_: *const clap_host, _: bool) {}
    static GUI: clap_host_gui = clap_host_gui {
        resize_hints_changed: Some(host_nop),
        request_resize: Some(size),
        request_show: None,
        request_hide: None,
        closed: Some(closed),
    };
    if CStr::from_ptr(id) == CLAP_EXT_GUI {
        &GUI as *const _ as *const c_void
    } else {
        null()
    }
}
unsafe extern "C" fn host_nop(_: *const clap_host) {}
unsafe extern "C" fn ev_size(l: *const clap_input_events) -> u32 {
    (*((*l).ctx as *const Vec<clap_event_midi>)).len() as u32
}
unsafe extern "C" fn ev_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    &(&(*((*l).ctx as *const Vec<clap_event_midi>)))[i as usize].header
}
unsafe extern "C" fn ev_push(_: *const clap_output_events, _: *const clap_event_header) -> bool {
    true
}
unsafe extern "C" fn write(s: *const clap_ostream, b: *const c_void, n: u64) -> i64 {
    (*((*s).ctx as *mut Vec<u8>)).extend_from_slice(std::slice::from_raw_parts(b as *const u8, n as usize));
    n as i64
}
unsafe extern "C" fn read(s: *const clap_istream, b: *mut c_void, n: u64) -> i64 {
    let src = &mut *((*s).ctx as *mut &[u8]);
    let n = (n as usize).min(src.len());
    std::ptr::copy_nonoverlapping(src.as_ptr(), b as *mut u8, n);
    *src = &src[n..];
    n as i64
}

struct Inst {
    p: *const clap_plugin,
    pos: usize,
}

impl Inst {
    unsafe fn state(&self) -> &clap_plugin_state {
        &*((*self.p).get_extension.unwrap()(self.p, CLAP_EXT_STATE.as_ptr()) as *const clap_plugin_state)
    }

    unsafe fn save(&self) -> Vec<u8> {
        let mut v: Vec<u8> = Vec::new();
        let s = clap_ostream { ctx: &mut v as *mut _ as *mut c_void, write: Some(write) };
        assert!(self.state().save.unwrap()(self.p, &s), "state save failed");
        v
    }

    unsafe fn load(&self, data: &[u8]) {
        let mut d = data;
        let s = clap_istream { ctx: &mut d as *mut _ as *mut c_void, read: Some(read) };
        assert!(self.state().load.unwrap()(self.p, &s), "state load failed");
    }

    unsafe fn start(&self) {
        assert!((*self.p).activate.unwrap()(self.p, SR, 1, N as u32), "activate failed");
        assert!((*self.p).start_processing.unwrap()(self.p), "start_processing failed");
    }

    /// One block at 120 BPM, host playing; returns the 16 channels.
    unsafe fn block(&mut self, midi: &[(u32, [u8; 3])]) -> Vec<Vec<f32>> {
        let events: Vec<clap_event_midi> = midi
            .iter()
            .map(|&(time, data)| clap_event_midi {
                header: clap_event_header {
                    size: std::mem::size_of::<clap_event_midi>() as u32,
                    time,
                    space_id: CLAP_CORE_EVENT_SPACE_ID,
                    type_: CLAP_EVENT_MIDI,
                    flags: 0,
                },
                port_index: 0,
                data,
            })
            .collect();
        let mut t: clap_event_transport = std::mem::zeroed();
        t.header.size = std::mem::size_of::<clap_event_transport>() as u32;
        t.header.type_ = CLAP_EVENT_TRANSPORT;
        t.flags = CLAP_TRANSPORT_HAS_TEMPO | CLAP_TRANSPORT_HAS_BEATS_TIMELINE | CLAP_TRANSPORT_IS_PLAYING;
        t.tempo = 120.0;
        t.song_pos_beats = (self.pos as f64 / SR * 2.0 * CLAP_BEATTIME_FACTOR as f64) as i64;
        let mut data = vec![vec![1.0f32; N]; CH];
        let mut ptrs: Vec<*mut f32> = data.iter_mut().map(|c| c.as_mut_ptr()).collect();
        let mut ports: Vec<clap_audio_buffer> = (0..CH / 2)
            .map(|i| clap_audio_buffer {
                data32: ptrs[i * 2..].as_mut_ptr() as *mut _,
                data64: null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            })
            .collect();
        let ie = clap_input_events { ctx: &events as *const _ as *mut c_void, size: Some(ev_size), get: Some(ev_get) };
        let oe = clap_output_events { ctx: null_mut(), try_push: Some(ev_push) };
        let p = clap_process {
            steady_time: self.pos as i64,
            frames_count: N as u32,
            transport: &t,
            audio_inputs: null(),
            audio_outputs: ports.as_mut_ptr(),
            audio_inputs_count: 0,
            audio_outputs_count: ports.len() as u32,
            in_events: &ie,
            out_events: &oe,
        };
        assert_ne!((*self.p).process.unwrap()(self.p, &p), CLAP_PROCESS_ERROR, "process failed");
        self.pos += N;
        data
    }

    unsafe fn close(self) {
        (*self.p).stop_processing.unwrap()(self.p);
        (*self.p).deactivate.unwrap()(self.p);
        (*self.p).destroy.unwrap()(self.p);
    }
}

#[cfg(target_os = "windows")]
mod gui {
    use super::*;
    use clap_sys::ext::gui::*;

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, p: *const c_void) -> isize;
        fn DestroyWindow(h: isize) -> i32;
        fn PeekMessageW(m: *mut [u64; 8], h: isize, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(m: *const [u64; 8]) -> i32;
        fn DispatchMessageW(m: *const [u64; 8]) -> isize;
    }

    unsafe fn pump(p: *const clap_plugin, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut m = [0u64; 8];
        while Instant::now() < end {
            while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            (*p).on_main_thread.unwrap()(p);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub unsafe fn run(mut inst: Inst) {
        inst.start();
        inst.block(&[]);
        let p = inst.p;
        let g = &*((*p).get_extension.unwrap()(p, CLAP_EXT_GUI.as_ptr()) as *const clap_plugin_gui);
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let win = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0x00CF_0000, 0, 0, 1300, 900, 0, 0, 0, null());
        assert_ne!(win, 0);
        for (i, ms) in [6000u64, 0, 60, 3000].into_iter().enumerate() {
            let t = Instant::now();
            assert!(g.create.unwrap()(p, CLAP_WINDOW_API_WIN32.as_ptr(), false), "gui create");
            let (mut w, mut h) = (0, 0);
            assert!(g.get_size.unwrap()(p, &mut w, &mut h));
            let cw = clap_window { api: CLAP_WINDOW_API_WIN32.as_ptr(), specific: clap_window_handle { win32: win as *mut c_void } };
            assert!(g.set_parent.unwrap()(p, &cw), "gui set_parent");
            g.show.unwrap()(p);
            println!("window {}: {w}x{h}, open in {:.0} ms", i + 1, t.elapsed().as_secs_f64() * 1000.0);
            pump(p, ms);
            if i == 0 {
                println!("resize: {}", g.set_size.unwrap()(p, 900, 600));
                println!("restoring a state with the window open");
                inst.load(&inst.save());
                pump(p, 3000);
                for _ in 0..50 {
                    inst.block(&[]);
                }
            }
            let t = Instant::now();
            g.destroy.unwrap()(p);
            println!("closed in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
            pump(p, 200);
        }
        DestroyWindow(win);
        inst.close();
    }
}

fn peak(d: &[Vec<f32>]) -> f32 {
    d.iter().flatten().fold(0.0, |m, s| m.max(s.abs()))
}

fn main() {
    let path = std::env::args().nth(1).expect("path to the .clap");
    unsafe {
        let lib = libloading::Library::new(&path).expect("load");
        let entry: *const clap_plugin_entry = *lib.get::<*const clap_plugin_entry>(b"clap_entry\0").expect("clap_entry");
        let cpath = CString::new(path).unwrap();
        assert!((*entry).init.unwrap()(cpath.as_ptr()));
        let factory = (*entry).get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
        let desc = (*factory).get_plugin_descriptor.unwrap()(factory, 0);
        println!("plugin: {} ({})", CStr::from_ptr((*desc).name).to_string_lossy(), CStr::from_ptr((*desc).id).to_string_lossy());
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"probe".as_ptr(),
            vendor: c"".as_ptr(),
            url: c"".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: Some(host_ext),
            request_restart: Some(host_nop),
            request_process: Some(host_nop),
            request_callback: Some(host_nop),
        };
        let create = || {
            let p = (*factory).create_plugin.unwrap()(factory, &host, (*desc).id);
            assert!(!p.is_null() && (*p).init.unwrap()(p));
            Inst { p, pos: 0 }
        };

        #[cfg(target_os = "windows")]
        if std::env::args().any(|a| a == "--gui") {
            gui::run(create());
            (*entry).deinit.unwrap()();
            drop(lib);
            std::thread::sleep(Duration::from_millis(500));
            println!("OK");
            return;
        }

        // what a scan does: create and destroy
        let t = Instant::now();
        let scan = create();
        println!("empty state: {} bytes", scan.save().len());
        (*scan.p).destroy.unwrap()(scan.p);
        println!("scan: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);

        let mut a = create();
        let t = Instant::now();
        a.start();
        println!("first activation: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        let idle = peak(&a.block(&[])).max(peak(&a.block(&[])));
        // (sequencers / drums of the app's session set to TRANSPORT do play here)
        println!("before the first note: peak {idle:.3}");
        let chord: Vec<(u32, [u8; 3])> = (0..16).map(|c| (c * 7, [0x90 | c as u8, 48 + c as u8 * 2, 100])).collect();
        let t = Instant::now();
        let mut pk = peak(&a.block(&chord));
        for _ in 0..187 {
            pk = pk.max(peak(&a.block(&[])));
        }
        println!("16 notes: peak {pk:.3}, {:.1} % of real time", t.elapsed().as_secs_f64() / (188.0 * N as f64 / SR) * 100.0);
        assert!(pk > 0.001 && pk < 4.0, "silent or broken output");
        // a macro CC and a Program Change (preset 3 on part 1), then what the project would save
        a.block(&[(0, [0xB0, 20, 100]), (10, [0xC0, 2, 0])]);
        std::thread::sleep(Duration::from_millis(300));
        a.block(&[]);
        let t = Instant::now();
        let saved = a.save();
        println!("state: {} KB in {:.0} ms", saved.len() / 1024, t.elapsed().as_secs_f64() * 1000.0);

        // a second instance, beside the first: restored before activation, as when a project opens
        let mut b = create();
        let t = Instant::now();
        b.load(&saved);
        println!("restore: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        let again = b.save();
        println!("same state after restore: {}", again == saved);
        b.start();
        // a third, from the same project, must sound the same as the second
        let mut c = create();
        c.load(&saved);
        c.start();
        let mut pk = 0f32;
        let mut same = true;
        for i in 0..200 {
            let ev: &[_] = if i == 0 { &chord } else { &[] };
            let (x, y) = (b.block(ev), c.block(ev));
            same &= x == y;
            pk = pk.max(peak(&x));
            a.block(&[]);
        }
        println!("restored: peak {pk:.3}, two copies render the same: {same}");
        assert!(again == saved && pk > 0.001 && same);

        // re-activation keeps the parts
        (*b.p).stop_processing.unwrap()(b.p);
        (*b.p).deactivate.unwrap()(b.p);
        b.start();
        b.block(&[]);
        assert_eq!(b.save(), saved, "state lost on re-activation");
        for i in [a, b, c] {
            i.close();
        }
        (*entry).deinit.unwrap()();
        drop(lib);
        std::thread::sleep(Duration::from_millis(200)); // a thread left behind would crash here
        println!("OK");
    }
}
