//! The built-in browser: Microsoft Edge (or Chrome) running hidden, drawn inside Praxel and driven over its
//! DevTools connection. It's a real, up-to-date browser with its own profile folder, so sites work normally, sign-ins
//! are remembered between visits, and your everyday browser is left alone.
//!
//! Pictures are fetched the most reliable way available: from the page's own memory, then directly with the
//! browser's identity, then by letting the browser itself open them. The connection only listens on this PC.

use crate::settings::data_dir;
use base64::Engine;
use egui::ColorImage;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

const MAX_IMAGE: usize = 60 << 20;
const HELPER_WAIT: Duration = Duration::from_secs(25);

const TO_PNG: &str = r#"(async () => {
  const im = new Image(); im.src = location.href;
  try { await im.decode(); } catch (e) { return null; }
  let w = im.naturalWidth || 1024, h = im.naturalHeight || 1024;
  const c = document.createElementNS('http://www.w3.org/1999/xhtml', 'canvas'); c.width = w; c.height = h;
  c.getContext('2d').drawImage(im, 0, 0, w, h);
  return c.toDataURL('image/png').split(',')[1];
})()"#;

#[derive(Clone, Default)]
pub struct TabInfo {
    pub title: String,
    pub url: String,
    pub loading: bool,
}

#[derive(Default)]
pub struct Shared {
    pub tabs: Vec<TabInfo>,
    pub active: usize,
    pub alive: bool,
    pub errors: Vec<String>,
    pub user_agent: String,
    /// The newest picture of the page, taken by the window when it draws.
    pub frame: Option<ColorImage>,
    /// Bumped when the active tab finishes loading.
    pub loads: u64,
    /// Text the page was asked to copy.
    pub copied: Option<String>,
}

type Reply<T> = Sender<Result<T, String>>;

pub enum Req {
    Go(String),
    Back,
    Forward,
    Reload,
    NewTab(String),
    Close(usize),
    Activate(usize),
    Resize(u32, u32, f32),
    Cast(bool),
    Mouse(Value),
    Key(Value),
    Text(String),
    Copy,
    Eval(String, bool, Reply<Value>),
    Cookies(String, Reply<String>),
    Fetch(String, bool, Reply<Vec<u8>>),
    Cached(String, Reply<Vec<u8>>),
    Quit,
}

#[derive(Clone)]
pub struct Browser {
    tx: Sender<Req>,
    pub shared: Arc<Mutex<Shared>>,
    /// False when it's open in its own window.
    pub embedded: bool,
}

pub fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PRAXEL_BROWSER").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let mut c = Vec::new();
    for (vars, tail) in [(["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"], r"Microsoft\Edge\Application\msedge.exe"), (["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"], r"Google\Chrome\Application\chrome.exe")] {
        for v in vars {
            if let Some(b) = std::env::var_os(v) {
                c.push(PathBuf::from(b).join(tail));
            }
        }
    }
    if cfg!(unix) {
        c.extend(["/usr/bin/microsoft-edge", "/usr/bin/google-chrome", "/usr/bin/chromium"].map(PathBuf::from));
    }
    c.into_iter().find(|p| p.is_file())
}

fn profile() -> PathBuf {
    if std::env::var_os("PRAXEL_DATA_DIR").is_some() { data_dir().join("browser") } else { dirs::data_local_dir().unwrap_or_else(data_dir).join("Praxel").join("browser") }
}
/// Forget sign-ins, cookies and history. The browser must be closed.
pub fn clear_profile() -> std::io::Result<()> {
    if profile().exists() { std::fs::remove_dir_all(profile()) } else { Ok(()) }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn port_file() -> Option<(u16, String)> {
    let s = std::fs::read_to_string(profile().join("DevToolsActivePort")).ok()?;
    let mut l = s.lines();
    let port = l.next()?.trim().parse().ok()?;
    let path = l.next()?.trim().to_string();
    path.starts_with("/devtools/browser/").then_some((port, path))
}

fn connect(port: u16, path: &str) -> Option<Ws> {
    let cfg = tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(256 << 20)).max_frame_size(Some(256 << 20));
    let (ws, _) = tungstenite::client::connect_with_config(format!("ws://127.0.0.1:{port}{path}"), Some(cfg), 0).ok()?;
    if let MaybeTlsStream::Plain(s) = ws.get_ref() {
        let _ = s.set_read_timeout(Some(Duration::from_millis(8)));
        let _ = s.set_nodelay(true);
    }
    Some(ws)
}

impl Browser {
    /// Start the browser on `urls` (one tab each). Blocks for a few seconds: call it from a job.
    pub fn launch(ctx: &egui::Context, urls: Vec<String>, embedded: bool) -> Result<Browser, String> {
        let exe = find().ok_or("Web Images needs Microsoft Edge (it comes with Windows) or Google Chrome, and neither was found.")?;
        let dir = profile();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // one left over from a crash would hold the profile: ask it to close first
        if let Some(mut ws) = port_file().and_then(|(p, path)| connect(p, &path)) {
            let _ = ws.send(Message::text(json!({"id": 1, "method": "Browser.close"}).to_string()));
            let _ = ws.flush();
            std::thread::sleep(Duration::from_millis(900));
        }
        let _ = std::fs::remove_file(dir.join("DevToolsActivePort"));
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg(format!("--user-data-dir={}", dir.display())).args([
            "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--disable-sync", "--hide-crash-restore-bubble", "--disable-features=Translate,msEdgeSidebarV2",
            "--disable-background-networking", "--autoplay-policy=user-gesture-required",
        ]);
        if embedded {
            cmd.args(["--headless=new", "--window-size=1280,800", "--mute-audio"]);
        }
        if std::env::var_os("PRAXEL_BROWSER_NO_SANDBOX").is_some() {
            cmd.arg("--no-sandbox");
        }
        cmd.arg("about:blank").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let mut child = cmd.spawn().map_err(|e| format!("The browser couldn't start: {e}"))?;
        let t0 = Instant::now();
        let ws = loop {
            if let Some(w) = port_file().and_then(|(p, path)| connect(p, &path)) {
                break w;
            }
            if t0.elapsed() > Duration::from_secs(25) {
                let _ = child.kill();
                return Err("The browser started but didn't answer. Try again in a moment.".into());
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        let shared = Arc::new(Mutex::new(Shared { alive: true, ..Default::default() }));
        let (tx, rx) = channel();
        let mut w = Worker {
            ws, ctx: ctx.clone(), shared: shared.clone(), next: 1, wait: HashMap::new(), tabs: vec![], helper: None, queue: VecDeque::new(), size: (1280, 800, 1.0), cast: embedded, embedded,
            dead: false, child, decoding: Arc::default(),
        };
        w.setup(urls)?;
        std::thread::Builder::new().name("praxel-browser".into()).spawn(move || w.run(rx)).map_err(|e| e.to_string())?;
        Ok(Browser { tx, shared, embedded })
    }

    pub fn send(&self, r: Req) {
        let _ = self.tx.send(r);
    }
    pub fn alive(&self) -> bool {
        self.shared.lock().map(|s| s.alive).unwrap_or(false)
    }
    fn ask<T>(&self, secs: u64, f: impl FnOnce(Reply<T>) -> Req) -> Result<T, String> {
        let (tx, rx) = channel();
        self.tx.send(f(tx)).map_err(|_| "The browser was closed.".to_string())?;
        rx.recv_timeout(Duration::from_secs(secs)).map_err(|_| "The page took too long to answer.".to_string())?
    }
    pub fn eval(&self, js: &str, promise: bool, secs: u64) -> Result<Value, String> {
        self.ask(secs, |r| Req::Eval(js.into(), promise, r))
    }

    /// A picture's bytes. Blocks; call from a worker.
    pub fn fetch(&self, url: &str, referer: &str) -> Result<Vec<u8>, String> {
        if let Some((_, d)) = url.strip_prefix("data:").and_then(|d| d.split_once(',')) {
            return if url.contains(";base64,") {
                base64::engine::general_purpose::STANDARD.decode(d.trim()).map_err(|e| e.to_string())
            } else {
                Err("Drawings inside the page (SVG) can't be saved as pictures.".into())
            };
        }
        if !url.starts_with("http") {
            return Err("Only web addresses can be downloaded.".into());
        }
        if let Ok(b) = self.ask(20, |r| Req::Cached(url.into(), r)) {
            return Ok(b);
        }
        match self.direct(url, referer) {
            Ok(b) => Ok(b),
            Err(why) => self.ask(180, |r| Req::Fetch(url.into(), false, r)).map_err(|e| if e.is_empty() { why } else { e }),
        }
    }
    /// The browser redraws it as PNG (for formats Praxel can't read itself, such as SVG).
    pub fn fetch_png(&self, url: &str) -> Result<Vec<u8>, String> {
        self.ask(180, |r| Req::Fetch(url.into(), true, r))
    }

    fn direct(&self, url: &str, referer: &str) -> Result<Vec<u8>, String> {
        let ua = self.shared.lock().map(|s| s.user_agent.clone()).unwrap_or_default();
        let mut q = ureq::get(url).timeout(Duration::from_secs(25)).set("Accept", "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8").set("Accept-Language", "en-GB,en;q=0.9");
        if !ua.is_empty() {
            q = q.set("User-Agent", &ua);
        }
        if !referer.is_empty() {
            q = q.set("Referer", referer);
        }
        if let Ok(c) = self.ask(5, |r| Req::Cookies(url.into(), r)) {
            if !c.is_empty() {
                q = q.set("Cookie", &c);
            }
        }
        let r = q.call().map_err(|e| match e { ureq::Error::Status(c, _) => format!("the site answered {c}"), o => o.to_string() })?;
        if r.content_type().starts_with("text/html") {
            return Err("the site sent a page instead of the picture".into());
        }
        let mut b = Vec::new();
        r.into_reader().take(MAX_IMAGE as u64 + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        if b.len() > MAX_IMAGE { Err("The picture is larger than 60 MB.".into()) } else { Ok(b) }
    }
}

enum Wait {
    Nothing,
    Eval(Reply<Value>),
    Cookies(Reply<String>),
    Body(Reply<Vec<u8>>),
    History(i64),
    HelperBody,
    HelperPng,
    Selection,
    Title(String),
}

struct Tab {
    target: String,
    session: String,
    images: HashMap<String, (String, bool)>,
    urls: HashMap<String, String>,
}

struct Helper {
    target: String,
    session: String,
    job: Option<(bool, Reply<Vec<u8>>, Option<String>, Instant, String)>,
}

struct Worker {
    ws: Ws,
    ctx: egui::Context,
    shared: Arc<Mutex<Shared>>,
    next: u64,
    wait: HashMap<u64, Wait>,
    tabs: Vec<Tab>,
    helper: Option<Helper>,
    queue: VecDeque<(String, bool, Reply<Vec<u8>>)>,
    size: (u32, u32, f32),
    cast: bool,
    embedded: bool,
    dead: bool,
    child: Child,
    decoding: Arc<Mutex<Option<String>>>,
}

fn body(r: &Value) -> Result<Vec<u8>, String> {
    let s = r["body"].as_str().unwrap_or("");
    let b = if r["base64Encoded"] == true { base64::engine::general_purpose::STANDARD.decode(s).map_err(|e| e.to_string())? } else { s.as_bytes().to_vec() };
    match b.len() { 0 => Err("The browser had no data for it.".into()), n if n > MAX_IMAGE => Err("The picture is larger than 60 MB.".into()), _ => Ok(b) }
}

impl Worker {
    fn send(&mut self, m: &str, p: Value, s: &str, w: Wait) -> u64 {
        let id = self.next;
        self.next += 1;
        let mut msg = json!({"id": id, "method": m, "params": p});
        if !s.is_empty() {
            msg["sessionId"] = json!(s);
        }
        self.wait.insert(id, w);
        if self.ws.send(Message::text(msg.to_string())).is_err() {
            self.dead = true;
        }
        id
    }
    fn read(&mut self) -> Option<Value> {
        match self.ws.read() {
            Ok(Message::Text(t)) => serde_json::from_str(t.as_str()).ok(),
            Ok(_) => None,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => None,
            Err(_) => {
                self.dead = true;
                None
            }
        }
    }
    fn call(&mut self, m: &str, p: Value, s: &str) -> Result<Value, String> {
        let id = self.send(m, p, s, Wait::Nothing);
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(12) && !self.dead {
            if let Some(msg) = self.read() {
                if msg["id"].as_u64() == Some(id) {
                    self.wait.remove(&id);
                    return match msg.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("error").into()),
                        None => Ok(msg["result"].clone()),
                    };
                }
                self.handle(msg);
            }
        }
        Err("The browser didn't answer.".into())
    }
    fn share<R>(&self, f: impl FnOnce(&mut Shared) -> R) -> Option<R> {
        let r = self.shared.lock().ok().map(|mut s| f(&mut s));
        self.ctx.request_repaint();
        r
    }
    fn active(&self) -> usize {
        self.shared.lock().map(|s| s.active).unwrap_or(0).min(self.tabs.len().saturating_sub(1))
    }
    fn session(&self) -> String {
        self.tabs.get(self.active()).map(|t| t.session.clone()).unwrap_or_default()
    }

    fn setup(&mut self, urls: Vec<String>) -> Result<(), String> {
        let v = self.call("Browser.getVersion", json!({}), "")?;
        // the hidden mode names itself differently, which some sites refuse; this is the same browser's normal name
        let ua = v["userAgent"].as_str().unwrap_or("").replace("HeadlessChrome", "Chrome");
        self.share(|s| s.user_agent = ua);
        self.call("Target.setDiscoverTargets", json!({"discover": true}), "")?;
        let list = self.call("Target.getTargets", json!({}), "")?;
        let blank = list["targetInfos"].as_array().and_then(|a| a.iter().find(|t| t["type"] == "page")).and_then(|t| t["targetId"].as_str().map(str::to_string));
        let urls = if urls.is_empty() { vec!["about:blank".to_string()] } else { urls };
        for (i, u) in urls.iter().enumerate() {
            match (&blank, i) {
                (Some(t), 0) => self.adopt(t.clone(), Some(u), false)?,
                _ => self.open(u, false)?,
            }
        }
        self.show(0);
        Ok(())
    }

    fn open(&mut self, url: &str, front: bool) -> Result<(), String> {
        let r = self.call("Target.createTarget", json!({"url": "about:blank"}), "")?;
        let t = r["targetId"].as_str().unwrap_or("").to_string();
        self.adopt(t, Some(url), front)
    }

    /// Take over a page as a tab.
    fn adopt(&mut self, target: String, url: Option<&str>, front: bool) -> Result<(), String> {
        if self.tabs.iter().any(|t| t.target == target) {
            return Ok(());
        }
        let a = self.call("Target.attachToTarget", json!({"targetId": target, "flatten": true}), "")?;
        let s = a["sessionId"].as_str().unwrap_or("").to_string();
        self.tabs.push(Tab { target, session: s.clone(), images: HashMap::new(), urls: HashMap::new() });
        self.share(|x| x.tabs.push(TabInfo { title: "New tab".into(), url: url.unwrap_or("").into(), loading: url.is_some() }));
        self.send("Page.enable", json!({}), &s, Wait::Nothing);
        self.send("Runtime.enable", json!({}), &s, Wait::Nothing);
        self.send("Network.enable", json!({"maxTotalBufferSize": 200_000_000, "maxResourceBufferSize": 40_000_000}), &s, Wait::Nothing);
        if self.embedded {
            let ua = self.shared.lock().map(|s| s.user_agent.clone()).unwrap_or_default();
            self.send("Network.setUserAgentOverride", json!({"userAgent": ua}), &s, Wait::Nothing);
            self.send("Emulation.setFocusEmulationEnabled", json!({"enabled": true}), &s, Wait::Nothing);
        }
        if let Some(u) = url.filter(|u| *u != "about:blank") {
            self.send("Page.navigate", json!({"url": u}), &s, Wait::Nothing);
        } else {
            self.share(|x| if let Some(t) = x.tabs.last_mut() { t.loading = false });
        }
        if front {
            self.show(self.tabs.len() - 1);
        }
        Ok(())
    }

    fn metrics(&mut self, s: &str) {
        if self.embedded {
            let (w, h, k) = self.size;
            self.send("Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": k, "mobile": false}), s, Wait::Nothing);
        }
    }
    fn start_cast(&mut self, s: &str) {
        let (w, h, k) = self.size;
        self.send("Page.startScreencast", json!({"format": "jpeg", "quality": 86, "maxWidth": (w as f32 * k) as u32, "maxHeight": (h as f32 * k) as u32, "everyNthFrame": 1}), s, Wait::Nothing);
    }

    fn show(&mut self, i: usize) {
        if self.tabs.is_empty() {
            return;
        }
        let old = self.session();
        let i = i.min(self.tabs.len() - 1);
        self.share(|x| {
            x.active = i;
            x.frame = None;
        });
        let s = self.tabs[i].session.clone();
        if self.embedded && old != s {
            self.send("Page.stopScreencast", json!({}), &old, Wait::Nothing);
        }
        let t = self.tabs[i].target.clone();
        self.send("Target.activateTarget", json!({"targetId": t}), "", Wait::Nothing);
        self.metrics(&s);
        if self.embedded && self.cast {
            self.start_cast(&s);
        }
    }

    fn run(&mut self, rx: Receiver<Req>) {
        let mut titled = Instant::now();
        while !self.dead {
            if titled.elapsed() > Duration::from_millis(1500) && (self.cast || !self.embedded) {
                titled = Instant::now();
                let s = self.session();
                if !s.is_empty() {
                    self.send("Runtime.evaluate", json!({"expression": "document.title", "returnByValue": true}), &s, Wait::Title(s.clone()));
                }
            }
            loop {
                match rx.try_recv() {
                    Ok(Req::Quit) => return self.quit(),
                    Ok(r) => self.request(r),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => return self.quit(),
                }
            }
            for _ in 0..100 {
                match self.read() {
                    Some(m) => self.handle(m),
                    None => break,
                }
            }
            if self.helper.as_ref().and_then(|h| h.job.as_ref()).is_some_and(|j| j.3.elapsed() > HELPER_WAIT) {
                self.helper_done(Err("The browser couldn't load it in time.".into()));
            }
        }
        self.share(|s| s.alive = false);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    fn quit(&mut self) {
        self.send("Browser.close", json!({}), "", Wait::Nothing);
        let _ = self.ws.flush();
        self.share(|s| s.alive = false);
        for _ in 0..40 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn request(&mut self, r: Req) {
        let s = self.session();
        match r {
            Req::Go(u) => {
                if self.tabs.is_empty() {
                    let _ = self.open(&u, true);
                } else {
                    self.send("Page.navigate", json!({"url": u}), &s, Wait::Nothing);
                }
            }
            Req::Back => { self.send("Page.getNavigationHistory", json!({}), &s, Wait::History(-1)); }
            Req::Forward => { self.send("Page.getNavigationHistory", json!({}), &s, Wait::History(1)); }
            Req::Reload => { self.send("Page.reload", json!({}), &s, Wait::Nothing); }
            Req::NewTab(u) => { let _ = self.open(&u, true); }
            Req::Close(i) => {
                if let Some(t) = self.tabs.get(i) {
                    let t = t.target.clone();
                    self.send("Target.closeTarget", json!({"targetId": t}), "", Wait::Nothing);
                }
            }
            Req::Activate(i) => self.show(i),
            Req::Resize(w, h, k) => {
                if self.size != (w, h, k) {
                    self.size = (w, h, k);
                    self.metrics(&s);
                    if self.cast && self.embedded {
                        self.send("Page.stopScreencast", json!({}), &s, Wait::Nothing);
                        self.start_cast(&s);
                    }
                }
            }
            Req::Cast(on) => {
                if on != self.cast && self.embedded {
                    self.cast = on;
                    if on { self.start_cast(&s) } else { self.send("Page.stopScreencast", json!({}), &s, Wait::Nothing); }
                }
            }
            Req::Mouse(v) => { self.send("Input.dispatchMouseEvent", v, &s, Wait::Nothing); }
            Req::Key(v) => { self.send("Input.dispatchKeyEvent", v, &s, Wait::Nothing); }
            Req::Text(t) => { self.send("Input.insertText", json!({"text": t}), &s, Wait::Nothing); }
            Req::Copy => { self.send("Runtime.evaluate", json!({"expression": "(()=>{const a=document.activeElement;if(a&&a.type!=='password'&&a.selectionStart!=null&&a.selectionEnd>a.selectionStart)return a.value.slice(a.selectionStart,a.selectionEnd);return String(getSelection())})()", "returnByValue": true}), &s, Wait::Selection); }
            Req::Eval(js, promise, rep) => {
                if self.tabs.is_empty() {
                    let _ = rep.send(Err("Open a page first.".into()));
                } else {
                    self.send("Runtime.evaluate", json!({"expression": js, "returnByValue": true, "awaitPromise": promise, "userGesture": true}), &s, Wait::Eval(rep));
                }
            }
            Req::Cookies(u, rep) => { self.send("Network.getCookies", json!({"urls": [u]}), &s, Wait::Cookies(rep)); }
            Req::Cached(u, rep) => {
                let hit = self.tabs.get(self.active()).and_then(|t| t.images.get(&u)).filter(|x| x.1).map(|x| x.0.clone());
                match hit {
                    Some(id) => { self.send("Network.getResponseBody", json!({"requestId": id}), &s, Wait::Body(rep)); }
                    None => { let _ = rep.send(Err("not cached".into())); }
                }
            }
            Req::Fetch(u, png, rep) => {
                self.queue.push_back((u, png, rep));
                self.pump();
            }
            Req::Quit => {}
        }
    }

    // ------------------------------------------------------------------ a spare tab that opens stubborn pictures
    fn pump(&mut self) {
        if self.helper.as_ref().is_some_and(|h| h.job.is_some()) {
            return;
        }
        let Some((url, png, rep)) = self.queue.pop_front() else { return };
        if self.helper.is_none() {
            let made = (|| {
                let r = self.call("Target.createTarget", json!({"url": "about:blank", "background": true}), "")?;
                let t = r["targetId"].as_str().unwrap_or("").to_string();
                let a = self.call("Target.attachToTarget", json!({"targetId": t, "flatten": true}), "")?;
                let s = a["sessionId"].as_str().unwrap_or("").to_string();
                self.send("Network.enable", json!({"maxTotalBufferSize": 100_000_000, "maxResourceBufferSize": 60_000_000}), &s, Wait::Nothing);
                self.send("Page.enable", json!({}), &s, Wait::Nothing);
                let ua = self.shared.lock().map(|s| s.user_agent.clone()).unwrap_or_default();
                self.send("Network.setUserAgentOverride", json!({"userAgent": ua}), &s, Wait::Nothing);
                Ok::<_, String>(Helper { target: t, session: s, job: None })
            })();
            match made {
                Ok(h) => self.helper = Some(h),
                Err(e) => {
                    let _ = rep.send(Err(e));
                    return;
                }
            }
        }
        if let Some(h) = &mut self.helper {
            h.job = Some((png, rep, None, Instant::now(), String::new()));
            let s = h.session.clone();
            self.send("Page.navigate", json!({"url": url}), &s, Wait::Nothing);
        }
    }
    fn helper_done(&mut self, r: Result<Vec<u8>, String>) {
        if let Some(h) = &mut self.helper {
            if let Some(j) = h.job.take() {
                let _ = j.1.send(match r { Err(_) if !j.4.is_empty() => Err(j.4), r => r });
            }
            let s = h.session.clone();
            self.send("Page.navigate", json!({"url": "about:blank"}), &s, Wait::Nothing);
        }
        self.pump();
    }

    // ------------------------------------------------------------------ messages
    fn handle(&mut self, m: Value) {
        if let Some(id) = m["id"].as_u64() {
            let Some(w) = self.wait.remove(&id) else { return };
            let err = m.get("error").map(|e| e["message"].as_str().unwrap_or("error").to_string());
            let r = &m["result"];
            match w {
                Wait::Nothing => {}
                Wait::Eval(rep) => {
                    let _ = rep.send(match err {
                        Some(e) => Err(e),
                        None if r.get("exceptionDetails").is_some() => Err(r["exceptionDetails"]["exception"]["description"].as_str().unwrap_or("The page's script failed.").into()),
                        None => Ok(r["result"]["value"].clone()),
                    });
                }
                Wait::Cookies(rep) => {
                    let c = r["cookies"].as_array().map(|a| a.iter().filter_map(|c| Some(format!("{}={}", c["name"].as_str()?, c["value"].as_str()?))).collect::<Vec<_>>().join("; ")).unwrap_or_default();
                    let _ = rep.send(Ok(c));
                }
                Wait::Body(rep) => { let _ = rep.send(err.map_or_else(|| body(r), Err)); }
                Wait::HelperBody => self.helper_done(err.map_or_else(|| body(r), Err)),
                Wait::HelperPng => {
                    let v = r["result"]["value"].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
                    self.helper_done(v.ok_or_else(|| "The browser couldn't show that picture.".into()));
                }
                Wait::Selection => {
                    if let Some(t) = r["result"]["value"].as_str().filter(|t| !t.is_empty()) {
                        let t = t.to_string();
                        self.share(|s| s.copied = Some(t));
                    }
                }
                Wait::Title(sess) => {
                    if let (Some(t), Some(i)) = (r["result"]["value"].as_str(), self.tabs.iter().position(|t| t.session == sess)) {
                        let old = self.shared.lock().ok().and_then(|s| s.tabs.get(i).map(|t| t.title.clone()));
                        if !t.is_empty() && old.as_deref() != Some(t) {
                            let t = t.to_string();
                            self.share(|s| if let Some(x) = s.tabs.get_mut(i) { x.title = t });
                        }
                    }
                }
                Wait::History(d) => {
                    let i = r["currentIndex"].as_i64().unwrap_or(0) + d;
                    if let Some(e) = usize::try_from(i).ok().and_then(|i| r["entries"].get(i)) {
                        let (e, s) = (e["id"].clone(), self.session());
                        self.send("Page.navigateToHistoryEntry", json!({"entryId": e}), &s, Wait::Nothing);
                    }
                }
            }
            return;
        }
        let method = m["method"].as_str().unwrap_or("");
        let sess = m["sessionId"].as_str().unwrap_or("");
        let p = &m["params"];
        if let Some(i) = self.tabs.iter().position(|t| t.session == sess && !sess.is_empty()) {
            return self.page_event(i, method, p);
        }
        if self.helper.as_ref().is_some_and(|h| h.session == sess && !sess.is_empty()) {
            return self.helper_event(method, p);
        }
        match method {
            "Target.targetCreated" => {
                // a link that opens a new window becomes a tab
                let t = &p["targetInfo"];
                let id = t["targetId"].as_str().unwrap_or("").to_string();
                if t["type"] == "page" && t["openerId"].is_string() && self.helper.as_ref().is_none_or(|h| h.target != id) {
                    let _ = self.adopt(id, None, true);
                }
            }
            "Target.targetInfoChanged" => {
                let t = &p["targetInfo"];
                if let Some(i) = self.tabs.iter().position(|x| Some(x.target.as_str()) == t["targetId"].as_str()) {
                    let (title, url) = (t["title"].as_str().unwrap_or("").to_string(), t["url"].as_str().unwrap_or("").to_string());
                    self.share(|s| if let Some(x) = s.tabs.get_mut(i) {
                        x.title = title;
                        x.url = url;
                    });
                }
            }
            "Target.targetDestroyed" | "Target.targetCrashed" => {
                let id = p["targetId"].as_str().unwrap_or("");
                if self.helper.as_ref().is_some_and(|h| h.target == id) {
                    if let Some(j) = self.helper.take().and_then(|h| h.job) {
                        let _ = j.1.send(Err("The browser closed that picture.".into()));
                    }
                    self.pump();
                } else if let Some(i) = self.tabs.iter().position(|t| t.target == id) {
                    self.tabs.remove(i);
                    let a = self.share(|s| {
                        if i < s.tabs.len() {
                            s.tabs.remove(i);
                        }
                        if s.active > i || s.active >= s.tabs.len() {
                            s.active = s.active.saturating_sub(1);
                        }
                        s.active
                    }).unwrap_or(0);
                    if self.tabs.is_empty() {
                        if self.embedded { let _ = self.open("about:blank", true); }
                    } else {
                        self.show(a);
                    }
                }
            }
            _ => {}
        }
    }

    fn page_event(&mut self, i: usize, method: &str, p: &Value) {
        let s = self.tabs[i].session.clone();
        match method {
            "Page.screencastFrame" => {
                self.send("Page.screencastFrameAck", json!({"sessionId": p["sessionId"]}), &s, Wait::Nothing);
                if i == self.active() {
                    // decode off this thread; if it falls behind, only the newest picture is decoded
                    let data = p["data"].as_str().unwrap_or("").to_string();
                    let idle = self.decoding.lock().map(|mut d| d.replace(data).is_none()).unwrap_or(false);
                    if idle {
                        let (slot, sh, ctx) = (self.decoding.clone(), self.shared.clone(), self.ctx.clone());
                        rayon::spawn(move || {
                            loop {
                                let Some(d) = slot.lock().ok().and_then(|d| d.clone()) else { return };
                                let img = base64::engine::general_purpose::STANDARD.decode(&d).ok().and_then(|b| image::load_from_memory_with_format(&b, image::ImageFormat::Jpeg).ok());
                                if let Some(img) = img {
                                    let img = img.into_rgb8();
                                    let c = ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
                                    if let Ok(mut s) = sh.lock() {
                                        s.frame = Some(c);
                                    }
                                    ctx.request_repaint();
                                }
                                let Ok(mut now) = slot.lock() else { return };
                                if now.as_deref() == Some(d.as_str()) {
                                    *now = None;
                                    return;
                                }
                            }
                        });
                    }
                }
            }
            "Network.responseReceived" => {
                if p["type"] == "Image" || p["response"]["mimeType"].as_str().unwrap_or("").starts_with("image/") {
                    let (u, id) = (p["response"]["url"].as_str().unwrap_or("").to_string(), p["requestId"].as_str().unwrap_or("").to_string());
                    if !u.is_empty() && p["response"]["status"].as_i64().unwrap_or(0) < 400 {
                        self.tabs[i].urls.insert(id.clone(), u.clone());
                        self.tabs[i].images.insert(u, (id, false));
                    }
                }
            }
            "Network.loadingFinished" => {
                let t = &mut self.tabs[i];
                if let Some(e) = p["requestId"].as_str().and_then(|r| t.urls.get(r)).and_then(|u| t.images.get_mut(u)) {
                    e.1 = true;
                }
            }
            "Page.frameStartedLoading" => { self.share(|s| if let Some(t) = s.tabs.get_mut(i) { t.loading = true }); }
            "Page.loadEventFired" | "Page.frameStoppedLoading" => {
                self.share(|s| {
                    if let Some(t) = s.tabs.get_mut(i) {
                        t.loading = false;
                    }
                    s.loads += 1;
                });
            }
            "Page.frameNavigated" if p["frame"].get("parentId").is_none() => {
                let u = p["frame"]["url"].as_str().unwrap_or("").to_string();
                let t = &mut self.tabs[i];
                if t.images.len() > 4000 {
                    t.images.clear();
                    t.urls.clear();
                }
                self.share(|s| {
                    s.errors.clear();
                    if let Some(t) = s.tabs.get_mut(i) {
                        t.url = u;
                    }
                });
            }
            "Page.javascriptDialogOpening" => {
                // "Leave this page?" is allowed; anything else is dismissed so the page can carry on
                let ok = p["type"] == "beforeunload";
                self.send("Page.handleJavaScriptDialog", json!({"accept": ok}), &s, Wait::Nothing);
                let msg = p["message"].as_str().unwrap_or("").to_string();
                if !msg.is_empty() {
                    self.share(|x| x.errors.push(format!("The page said: {msg}")));
                }
            }
            "Runtime.exceptionThrown" => {
                let d = &p["exceptionDetails"];
                let e = d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or("Script error").chars().take(600).collect::<String>();
                self.share(|x| if x.errors.len() < 60 && !x.errors.contains(&e) { x.errors.push(e) });
            }
            _ => {}
        }
    }

    fn helper_event(&mut self, method: &str, p: &Value) {
        let Some(h) = &mut self.helper else { return };
        let s = h.session.clone();
        let Some(j) = &mut h.job else { return };
        let rid = p["requestId"].as_str().map(str::to_string);
        match method {
            "Network.responseReceived" if p["type"] == "Document" => {
                let st = p["response"]["status"].as_i64().unwrap_or(0);
                if p["response"]["mimeType"].as_str().unwrap_or("").starts_with("text/html") {
                    j.4 = "The site showed a page instead of the picture. Try opening the browser in its own window.".into();
                    j.2 = None;
                } else if st >= 400 {
                    self.helper_done(Err(format!("The site answered {st}.")));
                } else {
                    j.2 = rid;
                }
            }
            "Network.loadingFinished" if j.2.is_some() && j.2 == rid => {
                if j.0 {
                    self.send("Runtime.evaluate", json!({"expression": TO_PNG, "returnByValue": true, "awaitPromise": true}), &s, Wait::HelperPng);
                } else {
                    self.send("Network.getResponseBody", json!({"requestId": rid}), &s, Wait::HelperBody);
                }
            }
            "Network.loadingFailed" if j.2.is_some() && j.2 == rid => self.helper_done(Err("The browser couldn't load it.".into())),
            _ => {}
        }
    }
}

/// What someone typed in the address bar as a web address (or a search).
pub fn address(s: &str) -> String {
    let s = s.trim();
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("about:") {
        return s.into();
    }
    let host = s.split(['/', '?']).next().unwrap_or("");
    let looks = !s.contains(' ') && (host.contains('.') && !host.starts_with('.') && !host.ends_with('.') || host.starts_with("localhost"));
    if looks {
        return format!("{}{s}", if host.starts_with("localhost") || host.starts_with("127.") { "http://" } else { "https://" });
    }
    let q: String = s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect();
    format!("https://duckduckgo.com/?q={q}")
}

#[cfg(test)]
mod tests {
    use super::address;

    #[test]
    fn addresses_and_searches() {
        assert_eq!(address("example.com/a?b"), "https://example.com/a?b");
        assert_eq!(address("http://x.y"), "http://x.y");
        assert_eq!(address("localhost:80/x"), "http://localhost:80/x");
        assert_eq!(address("cod calling cards"), "https://duckduckgo.com/?q=cod+calling+cards");
        assert_eq!(address("what is a.b?"), "https://duckduckgo.com/?q=what+is+a.b%3F");
    }
}
