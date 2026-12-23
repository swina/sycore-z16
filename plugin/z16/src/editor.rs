//! The plugin's window: the standalone app's page (`web/`) in a webview, child of the window the
//! host gives. `shim.js` stands in for Tauri; its commands go to `z16_core::commands`.

use crate::Z16Params;
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::{LogicalSize, NativeSize, PhysicalPosition, Size};
use nice_plug::editor::{EditorHandle, HostMethods, SpawnedEditor};
use nice_plug::prelude::*;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::error::Error;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use wry::http::{Request, Response};
use wry::{Rect, RequestAsyncResponder, WebContext, WebView, WebViewBuilder};
use z16_core::commands;
use z16_core::commands_files::{is_slow, FileQuery, UiHost};

/// Size the page is laid out for; in a smaller window it is scaled down to fit.
const PAGE: (f64, f64) = (1200.0, 800.0);

#[cfg(target_os = "windows")]
mod dpi_scale {
    #[link(name = "user32")]
    extern "system" {
        fn GetDpiForSystem() -> u32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
    }

    pub fn system() -> f64 {
        unsafe { GetDpiForSystem() }.max(48) as f64 / 96.0
    }

    pub fn window(parent: &nice_plug::prelude::ParentWindowHandle) -> f64 {
        match parent {
            nice_plug::prelude::ParentWindowHandle::Win32Hwnd(h) => match unsafe { GetDpiForWindow(h.get()) } {
                0 => system(),
                d => d as f64 / 96.0,
            },
            _ => 1.0,
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod dpi_scale {
    pub fn system() -> f64 {
        1.0
    }

    pub fn window(_: &nice_plug::prelude::ParentWindowHandle) -> f64 {
        1.0
    }
}

struct Job {
    cmd: String,
    body: Vec<u8>,
    responder: RequestAsyncResponder,
}

fn reply(status: u16, mime: &str, body: impl Into<Cow<'static, [u8]>>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .body(body.into())
        .unwrap_or_default()
}

/// The page's fonts (`web/fonts`), listed in `fonts.css`.
const FONTS: &[(&str, &[u8])] = &[
    ("IBMPlexMono-400-latin-ext.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-400-latin-ext.woff2")),
    ("IBMPlexMono-400-latin.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-400-latin.woff2")),
    ("IBMPlexMono-500-latin-ext.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-500-latin-ext.woff2")),
    ("IBMPlexMono-500-latin.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-500-latin.woff2")),
    ("IBMPlexMono-600-latin-ext.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-600-latin-ext.woff2")),
    ("IBMPlexMono-600-latin.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-600-latin.woff2")),
    ("IBMPlexMono-700-latin-ext.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-700-latin-ext.woff2")),
    ("IBMPlexMono-700-latin.woff2", include_bytes!("../../../web/fonts/IBMPlexMono-700-latin.woff2")),
    ("IBMPlexSans-400-latin-ext.woff2", include_bytes!("../../../web/fonts/IBMPlexSans-400-latin-ext.woff2")),
    ("IBMPlexSans-400-latin.woff2", include_bytes!("../../../web/fonts/IBMPlexSans-400-latin.woff2")),
    ("Orbitron-600-latin.woff2", include_bytes!("../../../web/fonts/Orbitron-600-latin.woff2")),
];

fn asset(path: &str) -> Response<Cow<'static, [u8]>> {
    match path {
        "/" | "/index.html" => reply(200, "text/html; charset=utf-8", include_bytes!("../../../web/index.html").as_slice()),
        "/patch_matrix.js" => reply(200, "text/javascript", include_bytes!("../../../web/patch_matrix.js").as_slice()),
        "/pin_matrix.js" => reply(200, "text/javascript", include_bytes!("../../../web/pin_matrix.js").as_slice()),
        "/sycore-splash-backdrop.jpg" => reply(200, "image/jpeg", include_bytes!("../../../web/sycore-splash-backdrop.jpg").as_slice()),
        "/fonts/fonts.css" => reply(200, "text/css", include_bytes!("../../../web/fonts/fonts.css").as_slice()),
        _ => match path.strip_prefix("/fonts/").and_then(|n| FONTS.iter().find(|f| f.0 == n)) {
            Some((_, data)) => reply(200, "font/woff2", *data),
            None => reply(404, "text/plain", b"".as_slice()),
        },
    }
}

/// Native file dialogs and the progress shown by the page.
#[derive(Default)]
struct Dialogs {
    progress: Mutex<Option<serde_json::Value>>,
}

impl Dialogs {
    fn dialog(q: FileQuery) -> rfd::FileDialog {
        // no owner window: it would tie the dialog's thread to the DAW's
        let mut d = rfd::FileDialog::new();
        if !q.extensions.is_empty() {
            d = d.add_filter(q.filter, q.extensions);
        }
        if let Some(dir) = q.dir.filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        match q.name {
            Some(n) => d.set_file_name(n),
            None => d,
        }
    }
}

impl UiHost for Dialogs {
    fn pick_files(&self, q: FileQuery, many: bool) -> Vec<PathBuf> {
        let d = Self::dialog(q);
        if many {
            d.pick_files().unwrap_or_default()
        } else {
            d.pick_file().into_iter().collect()
        }
    }

    fn pick_folder(&self, dir: Option<PathBuf>) -> Option<PathBuf> {
        Self::dialog(FileQuery { dir, ..Default::default() }).pick_folder()
    }

    fn save_file(&self, q: FileQuery) -> Option<PathBuf> {
        Self::dialog(q).save_file()
    }

    fn progress(&self, p: serde_json::Value) {
        *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    }
}

/// One command from the page: `(status, JSON)`.
fn run(params: &Z16Params, ui: &Dialogs, cmd: &str, body: &[u8]) -> (u16, Vec<u8>) {
    let engine = &params.engine;
    let inst = engine.start();
    let result = match cmd {
        "telemetry" => serde_json::to_value(inst.core.telemetry.snapshot())
            .map(|frame| {
                let progress = ui.progress.lock().unwrap_or_else(|e| e.into_inner()).take();
                serde_json::json!({ "frame": frame, "restored": engine.restored.load(Ordering::Acquire), "progress": progress })
            })
            .map_err(|e| e.to_string()),
        "ui_log" => {
            nice_log!("Z-16 page: {}", String::from_utf8_lossy(body));
            Ok(serde_json::Value::Null)
        }
        _ => serde_json::from_slice(body).map_err(|e| e.to_string()).and_then(|args| commands::dispatch(inst, ui, cmd, &args)),
    };
    match result {
        Ok(v) => (200, v.to_string().into_bytes()),
        Err(e) => (500, serde_json::Value::from(e).to_string().into_bytes()),
    }
}

/// The window's state, shared with the deferred creation of the webview.
struct Inner {
    params: Arc<Z16Params>,
    gui: GuiContext,
    view: RefCell<Option<WebView>>,
    worker: Cell<Option<JoinHandle<()>>>,
    parent: Cell<Option<ParentWindowHandle>>,
    size: Cell<NativeSize<u32>>,
    visible: Cell<bool>,
    creating: Cell<bool>,
    closed: Cell<bool>,
    #[cfg(target_os = "windows")]
    timer: Cell<usize>,
}

impl Inner {
    fn scale(&self) -> f64 {
        self.parent.get().map_or(1.0, |p| dpi_scale::window(&p))
    }

    fn resize(&self) -> Result<(), wry::Error> {
        let size = self.size.get();
        match &*self.view.borrow() {
            Some(v) => v.set_bounds(bounds(size)).and_then(|_| v.zoom(zoom(size, self.scale()))),
            None => Ok(()),
        }
    }

    fn set_visible(&self, on: bool) -> Result<(), wry::Error> {
        self.visible.set(on);
        self.view.borrow().as_ref().map_or(Ok(()), |v| v.set_visible(on))
    }

    /// Opens the page in the parent window.
    fn create(&self) {
        let Some(parent) = self.parent.get() else { return };
        if self.creating.replace(true) || self.view.borrow().is_some() {
            return;
        }
        match self.build(&parent) {
            Ok(view) => {
                *self.view.borrow_mut() = Some(view);
                let _ = self.resize();
                let _ = self.set_visible(self.visible.get());
            }
            Err(e) => nice_error!("Z-16: can't open the page: {}", e),
        }
        self.creating.set(false);
        if self.closed.get() {
            self.close(); // the host closed the window meanwhile
        }
    }

    fn build(&self, parent: &ParentWindowHandle) -> Result<WebView, Box<dyn Error>> {
        // commands run in order on their own thread: loading a preset must not freeze the DAW
        let (tx, rx) = channel::<Job>();
        let params = Arc::clone(&self.params);
        let ui = Arc::new(Dialogs::default());
        let dialogs = Arc::clone(&ui);
        self.worker.set(Some(std::thread::Builder::new().name("z16-ui".into()).spawn(move || {
            let mut slow: Vec<JoinHandle<()>> = Vec::new();
            for job in rx {
                slow.retain(|t| !t.is_finished());
                if is_slow(&job.cmd) {
                    let (params, dialogs) = (Arc::clone(&params), Arc::clone(&dialogs));
                    slow.extend(std::thread::Builder::new().name("z16-files".into()).spawn(move || answer(&params, &dialogs, job)).ok());
                } else {
                    answer(&params, &dialogs, job);
                }
            }
            for t in slow {
                let _ = t.join();
            }
        })?));
        let data = z16_core::session::default_app_dir().map(|d| d.join("plugin-webview"));
        let mut context = WebContext::new(data);
        let params = Arc::clone(&self.params);
        let context_gui = self.gui.clone();
        Ok(WebViewBuilder::new_with_web_context(&mut context)
            .with_asynchronous_custom_protocol("z16".into(), move |_, request, responder| serve(&params, &ui, &context_gui, &tx, request, responder))
            .with_initialization_script(include_str!("shim.js"))
            .with_background_color((7, 10, 14, 255))
            .with_bounds(bounds(self.size.get()))
            .with_focused(false)
            .with_url("z16://localhost/")
            .build_as_child(parent)?)
    }

    fn close(&self) {
        self.closed.set(true);
        if self.creating.get() {
            return; // `create` closes when it is done
        }
        // closing the view drops its protocol handler, the only sender of the worker's queue
        let view = self.view.borrow_mut().take();
        drop(view);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// WebView2 runs the thread's message loop while it is created. Inside a call from the host that
/// would let the host call the plugin again, with its locks held: the page is opened by a timer,
/// just after the host's call returns.
#[cfg(target_os = "windows")]
mod deferred {
    use super::Inner;
    use std::cell::RefCell;
    use std::rc::{Rc, Weak};

    #[link(name = "user32")]
    extern "system" {
        fn SetTimer(hwnd: isize, id: usize, ms: u32, f: Option<unsafe extern "system" fn(isize, u32, usize, u32)>) -> usize;
        fn KillTimer(hwnd: isize, id: usize) -> i32;
    }

    thread_local! {
        static PENDING: RefCell<Vec<(usize, Weak<Inner>)>> = const { RefCell::new(Vec::new()) };
    }

    fn take(id: usize) -> Option<Weak<Inner>> {
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            p.iter().position(|(i, _)| *i == id).map(|i| p.swap_remove(i).1)
        })
    }

    unsafe extern "system" fn fire(_: isize, _: u32, id: usize, _: u32) {
        KillTimer(0, id);
        if let Some(inner) = take(id).and_then(|w| w.upgrade()) {
            inner.timer.set(0);
            // a panic must not cross into the host
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.create()));
        }
    }

    pub fn create(inner: &Rc<Inner>) {
        cancel(inner);
        let id = unsafe { SetTimer(0, 0, 1, Some(fire)) };
        inner.timer.set(id);
        PENDING.with(|p| p.borrow_mut().push((id, Rc::downgrade(inner))));
    }

    pub fn cancel(inner: &Inner) {
        let id = inner.timer.replace(0);
        if id != 0 {
            unsafe { KillTimer(0, id) };
            take(id);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod deferred {
    pub fn create(inner: &std::rc::Rc<super::Inner>) {
        inner.create();
    }

    pub fn cancel(_: &super::Inner) {}
}

/// Dropped by the host when the window closes.
pub struct WebWindow(Rc<Inner>);

impl Drop for WebWindow {
    fn drop(&mut self) {
        deferred::cancel(&self.0);
        self.0.close();
    }
}

fn bounds(size: NativeSize<u32>) -> Rect {
    Rect { position: PhysicalPosition::new(0, 0).into(), size: Size::from(size) }
}

fn zoom(size: NativeSize<u32>, scale: f64) -> f64 {
    (size.width as f64 / scale / PAGE.0).min(size.height as f64 / scale / PAGE.1).clamp(0.3, 3.0)
}

pub struct WebHandle;

impl EditorHandle for WebHandle {
    type Window = WebWindow;
    type Error = wry::Error;

    fn run_until_closed(_window: WebWindow) -> Result<(), wry::Error> {
        Ok(()) // standalone builds of the plugin only
    }

    fn set_parent(&self, parent: ParentWindowHandle, window: &WebWindow) -> Result<(), wry::Error> {
        // CLAP gives the parent after creating the editor
        window.0.parent.set(Some(parent));
        deferred::create(&window.0);
        Ok(())
    }

    fn show(&self, window: &WebWindow) -> Result<(), wry::Error> {
        window.0.set_visible(true)
    }

    fn hide(&self, window: &WebWindow) -> Result<(), wry::Error> {
        window.0.set_visible(false)
    }

    fn set_size(&self, new_size: NativeSize<u32>, window: &WebWindow) -> Result<(), wry::Error> {
        window.0.size.set(new_size);
        window.0.resize()
    }

    fn host_main_thread_callback(&self, _window: &WebWindow) {}

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {}

    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}
}

pub struct WebEditor {
    params: Arc<Z16Params>,
}

impl WebEditor {
    pub(crate) fn new(params: Arc<Z16Params>) -> Self {
        Self { params }
    }
}

impl Editor for WebEditor {
    type Handle = WebHandle;

    fn spawn(
        &self,
        parent: Option<ParentWindowHandle>,
        _wait_for_parent: bool,
        _fallback_scale_factor: Option<f64>,
        gui_context: GuiContext,
        _host: Option<HostMethods>,
    ) -> Result<SpawnedEditor<WebHandle>, Box<dyn Error>> {
        let window = WebWindow(Rc::new(Inner {
            params: Arc::clone(&self.params),
            gui: gui_context,
            view: RefCell::new(None),
            worker: Cell::new(None),
            parent: Cell::new(parent),
            size: Cell::new(self.size()),
            visible: Cell::new(true),
            creating: Cell::new(false),
            closed: Cell::new(false),
            #[cfg(target_os = "windows")]
            timer: Cell::new(0),
        }));
        if parent.is_some() {
            deferred::create(&window.0);
        }
        Ok(SpawnedEditor { handle: WebHandle, window })
    }

    fn size(&self) -> NativeSize<u32> {
        NativeSize::from_size(LogicalSize::new(PAGE.0, PAGE.1).into(), dpi_scale::system())
    }

    fn resize_hint(&self) -> ResizeHint {
        ResizeHint::resizable().with_min_logical_size(LogicalSize::new(720.0, 480.0))
    }
}

fn answer(params: &Z16Params, ui: &Dialogs, job: Job) {
    let (status, json) = run(params, ui, &job.cmd, &job.body);
    job.responder.respond(reply(status, "application/json", json));
}

/// A macro knob moved in the page moves the host's parameter too (so it can be automated).
fn macro_to_host(params: &Z16Params, gui: &GuiContext, body: &[u8]) -> Option<()> {
    let args: serde_json::Value = serde_json::from_slice(body).ok()?;
    let param = &params.macros.get(args["index"].as_u64()? as usize)?.value;
    let value = (args["value"].as_f64()? as f32).clamp(0.0, 1.0);
    let set = gui.param_setter();
    set.begin_set_parameter(param);
    set.set_parameter(param, value);
    set.end_set_parameter(param);
    Some(())
}

/// Called on the host's main thread.
fn serve(params: &Z16Params, ui: &Dialogs, gui: &GuiContext, jobs: &Sender<Job>, request: Request<Vec<u8>>, responder: RequestAsyncResponder) {
    let path = request.uri().path().to_string();
    match path.strip_prefix("/ipc/") {
        None => responder.respond(asset(&path)),
        // meters, 30 times a second: not behind the queue
        Some("telemetry") => {
            let (status, json) = run(params, ui, "telemetry", &[]);
            responder.respond(reply(status, "application/json", json));
        }
        Some(cmd) => {
            if cmd == "macro_set_value" {
                let _ = macro_to_host(params, gui, request.body());
            }
            let _ = jobs.send(Job { cmd: cmd.to_string(), body: request.into_body(), responder });
        }
    }
}
