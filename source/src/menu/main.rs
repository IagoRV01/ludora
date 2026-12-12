//! Ludora menu: a small native overlay (Rust + wgpu, own widgets) that the INS key toggles
//! from anywhere, including while the game has focus. It lists the mods installed for the
//! game and applies them live through the game's console socket (CS2 in -tools mode),
//! plus camera and match controls, so a person can test mods one by one without typing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

#[path = "../vdf.rs"]
mod vdf;
#[path = "../steam.rs"]
mod steam;
#[path = "../vconsole.rs"]
mod vconsole;
mod gfx;
#[path = "../vpk.rs"]
mod vpk;
mod skins;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId, WindowLevel};

const CS2_APPID: u32 = 730;
const RELAY_PORT: u16 = 29010;
const W: f32 = 520.0;
const H: f32 = 740.0;

// ---------------------------------------------------------------- colours
const BG: [f32; 4] = [0.07, 0.075, 0.09, 1.0];
const PANEL: [f32; 4] = [0.11, 0.115, 0.14, 1.0];
const SEL: [f32; 4] = [0.20, 0.36, 0.78, 1.0];
const HOVER: [f32; 4] = [0.16, 0.17, 0.21, 1.0];
const TXT: [f32; 4] = [0.92, 0.93, 0.95, 1.0];
const DIM: [f32; 4] = [0.58, 0.61, 0.68, 1.0];
const HEAD: [f32; 4] = [0.98, 0.76, 0.32, 1.0];
const OK: [f32; 4] = [0.30, 0.78, 0.45, 1.0];
const WARN: [f32; 4] = [0.95, 0.64, 0.25, 1.0];
const OFF: [f32; 4] = [0.45, 0.47, 0.52, 1.0];

// ---------------------------------------------------------------- game state (worker thread)

#[derive(Default, Clone)]
struct GameState {
    cs2_dir: Option<PathBuf>,
    running_pid: Option<u32>,
    tools_mode: bool,
    addon: Option<String>,
    connected: bool,
    lines: VecDeque<String>,
    /// total console lines ever received (index of lines.back() + 1)
    total: u64,
    /// commands re-sent after every round reset (CS2 resets the player model on respawn)
    sticky: Option<Vec<String>>,
    /// set to make the worker close the console cleanly and exit the process
    quit: bool,
    /// message from a background job (compiling / installing a mod) for the notice bar
    async_note: Option<String>,
    /// path of the running cs2.exe (tells whether it runs from a Ludora test instance)
    exe: Option<PathBuf>,
    /// last `getpos` answer: eye x, y, z and view yaw (degrees)
    eye: Option<(f32, f32, f32, f32)>,
    /// entity index of the in-game menu panel (ent_setpos needs the index)
    panel_idx: Option<u32>,
}

/// Default agents the local player spawns with; a worn model replaces both (CT and T).
const AGENT_SLOTS: &[&str] = &["agents/models/ctm_sas/ctm_sas", "agents/models/tm_phoenix/tm_phoenix"];

/// Root of the Ludora test instance CS2 is running from, if it is one.
fn instance_of(st: &GameState) -> Option<PathBuf> {
    let exe = st.exe.as_ref()?;
    let s = exe.to_string_lossy().to_lowercase();
    if !s.contains("ludora_instances") {
        return None;
    }
    // <instance>/game/bin/win64/cs2.exe
    exe.parent()?.parent()?.parent()?.parent().map(|p| p.to_path_buf())
}

fn newer(a: &Path, than: &Path) -> bool {
    match (std::fs::metadata(a).and_then(|m| m.modified()), std::fs::metadata(than).and_then(|m| m.modified())) {
        (Ok(x), Ok(y)) => x >= y,
        _ => false,
    }
}

/// Compile `model` (addon content .vmdl) as a replacement for each default agent and put the
/// results as loose files into the test instance. Returns the console commands that reload them.
fn wear_model(cs2: &Path, inst: &Path, addon: &str, model: &str) -> Result<Vec<String>, String> {
    let content = cs2.join("content").join("csgo_addons").join(addon);
    let src = content.join(model);
    let src_text = std::fs::read_to_string(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    let rc = cs2.join("game").join("bin").join("win64").join("resourcecompiler.exe");
    let mut cmds = Vec::new();
    for slot in AGENT_SLOTS {
        let vmdl = content.join(format!("{slot}.vmdl"));
        let out = cs2.join("game").join("csgo_addons").join(addon).join(format!("{slot}.vmdl_c"));
        let stale = !out.is_file() || std::fs::read_to_string(&vmdl).map(|t| t != src_text).unwrap_or(true) || !newer(&out, &src);
        if stale {
            std::fs::create_dir_all(vmdl.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&vmdl, &src_text).map_err(|e| e.to_string())?;
            let mut c = std::process::Command::new(&rc);
            c.arg("-i").arg(&vmdl).current_dir(rc.parent().unwrap());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x08000000);
            }
            let o = c.output().map_err(|e| format!("resourcecompiler: {e}"))?;
            if !out.is_file() {
                return Err(format!("the model did not compile ({})", String::from_utf8_lossy(&o.stdout).lines().last().unwrap_or("")));
            }
        }
        // CS2 reads the override from the TEST INSTANCE's addon folder (verified); loose copies in
        // game/csgo from older builds are removed so they can't shadow anything
        let _ = std::fs::remove_file(inst.join("game").join("csgo").join(format!("{slot}.vmdl_c")));
        let dest = inst.join("game").join("csgo_addons").join(addon).join(format!("{slot}.vmdl_c"));
        std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&dest); // never write through a hardlink
        std::fs::copy(&out, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        cmds.push(format!("reload_model {slot}.vmdl"));
    }
    Ok(cmds)
}

/// Remove worn models from the instance: the overrides in every addon folder of the instance
/// (that is the copy CS2 uses) and any loose copy; reloading then brings the stock agents back.
fn unwear(inst: &Path) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut places = vec![inst.join("game").join("csgo")];
    if let Ok(rd) = std::fs::read_dir(inst.join("game").join("csgo_addons")) {
        places.extend(rd.flatten().map(|e| e.path()));
    }
    for slot in AGENT_SLOTS {
        let mut removed = false;
        for base in &places {
            let f = base.join(format!("{slot}.vmdl_c"));
            if f.is_file() && std::fs::remove_file(&f).is_ok() {
                removed = true;
            }
        }
        if removed {
            cmds.push(format!("reload_model {slot}.vmdl"));
        }
    }
    cmds
}

/// `ent_setpos` that puts the menu panel 55 units in front of the eyes, slightly left and down.
fn panel_pos_cmd(shared: &Arc<Mutex<GameState>>) -> Option<String> {
    let g = shared.lock().unwrap();
    let (x, y, z, yaw) = g.eye?;
    let idx = g.panel_idx?;
    drop(g);
    let r = yaw.to_radians();
    let (fx, fy) = (r.cos(), r.sin());
    let (lx, ly) = (-fy, fx); // left vector
    let (px, py, pz) = (x + fx * 55.0 + lx * 8.0, y + fy * 55.0 + ly * 8.0, z - 4.0);
    Some(format!("ent_setpos {idx} {px:.1} {py:.1} {pz:.1}"))
}

/// Append a line to ludora-data/menu.log (diagnostics for the in-game menu).
fn mlog(msg: &str) {
    use std::io::Write;
    let p = data_dir().join("menu.log");
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} {msg}");
    }
}

/// Same data folder as ludora.exe (both live in target/).
fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("LUDORA_HOME") {
        return PathBuf::from(p);
    }
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ludora-data"))).unwrap_or_else(|| PathBuf::from("ludora-data"))
}

fn find_cs2() -> Option<PathBuf> {
    let root = steam::steam_root().ok()?;
    steam::installed_apps(&root).into_iter().find(|a| a.appid == CS2_APPID).map(|a| a.install_path())
}

fn scan_process(st: &mut GameState) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    // the command line is not read by default; we need it for -tools / -addon
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_exe(UpdateKind::Always));
    let p = sys.processes().values().find(|p| p.name().to_string_lossy().eq_ignore_ascii_case("cs2.exe"));
    match p {
        Some(p) => {
            let args: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect();
            st.running_pid = Some(p.pid().as_u32());
            st.exe = p.exe().map(|e| e.to_path_buf());
            st.tools_mode = args.iter().any(|a| a.eq_ignore_ascii_case("-tools"));
            st.addon = args.iter().position(|a| a.eq_ignore_ascii_case("-addon")).and_then(|i| args.get(i + 1)).cloned();
        }
        None => {
            st.exe = None;
            st.running_pid = None;
            st.tools_mode = false;
            st.addon = None;
        }
    }
}

fn worker(shared: Arc<Mutex<GameState>>, rx: Receiver<Vec<String>>, proxy: EventLoopProxy<UserEvent>) {
    let mut con: Option<vconsole::VConsole> = None;
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let mut reapply_at: Option<Instant> = None;
    // never (re)connect right after another client left: CS2's console server can't take it
    let mut connect_after = Instant::now() + Duration::from_secs(4);
    {
        shared.lock().unwrap().cs2_dir = find_cs2();
    }
    let with_game = std::env::args().any(|a| a == "--with-game");
    let started = Instant::now();
    let mut seen_game = false;
    let mut gone_since: Option<Instant> = None;
    loop {
        if with_game {
            let running = shared.lock().unwrap().running_pid.is_some();
            seen_game |= running;
            if running {
                gone_since = None;
            } else if seen_game || started.elapsed() > Duration::from_secs(180) {
                let t = *gone_since.get_or_insert_with(Instant::now);
                if t.elapsed() > Duration::from_secs(15) {
                    mlog("game closed: menu exits with it");
                    shared.lock().unwrap().quit = true;
                }
            }
        }
        if shared.lock().unwrap().quit {
            if let Some(c) = con.as_mut() {
                c.close();
            }
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(0);
        }
        if last_scan.elapsed() > Duration::from_millis(1500) {
            let mut st = shared.lock().unwrap().clone();
            scan_process(&mut st);
            let mut g = shared.lock().unwrap();
            g.running_pid = st.running_pid;
            g.tools_mode = st.tools_mode;
            g.addon = st.addon;
            g.exe = st.exe;
            if g.running_pid.is_none() {
                con = None;
                g.connected = false;
                connect_after = Instant::now() + Duration::from_secs(4);
            }
            drop(g);
            last_scan = Instant::now();
            if con.is_none() && shared.lock().unwrap().tools_mode && Instant::now() >= connect_after {
                if let Ok(mut c) = vconsole::VConsole::connect(vconsole::DEFAULT_PORT, Duration::from_millis(300)) {
                    let backlog = c.read_lines(Duration::from_millis(500), Duration::from_millis(200));
                    let mut g = shared.lock().unwrap();
                    g.connected = true;
                    for l in backlog.into_iter().rev().take(20).rev() {
                        g.lines.push_back(l);
                        g.total += 1;
                    }
                    con = Some(c);
                    mlog("connected to the game console");
                    let _ = proxy.send_event(UserEvent::Connected);
                }
            }
        }
        if let Some(c) = con.as_mut() {
            if let Some(t) = reapply_at {
                if Instant::now() >= t {
                    reapply_at = None;
                    let sticky = shared.lock().unwrap().sticky.clone();
                    for cmd in sticky.unwrap_or_default() {
                        let _ = c.send(&cmd);
                    }
                }
            }
            while let Ok(cmds) = rx.try_recv() {
                for cmd in cmds {
                    if c.send(&cmd).is_err() {
                        break;
                    }
                    shared.lock().unwrap().lines.push_back(format!("> {cmd}"));
                }
            }
            let mut lines = c.read_lines(Duration::from_millis(40), Duration::from_millis(20));
            lines.retain(|l| {
                if let Some(rest) = l.trim().strip_prefix("setpos ") {
                    // "setpos x y z;setang pitch yaw roll"
                    let nums: Vec<f32> = rest.replace(";setang", " ").split_whitespace().filter_map(|n| n.parse().ok()).collect();
                    if nums.len() >= 5 {
                        shared.lock().unwrap().eye = Some((nums[0], nums[1], nums[2], nums[4]));
                    }
                    return false;
                }
                if l.contains("'lmw' (entindex") {
                    if let Some(n) = l.rsplit("entindex ").next().and_then(|t| t.trim_end_matches(')').trim().parse().ok()) {
                        shared.lock().unwrap().panel_idx = Some(n);
                        mlog(&format!("panel entity index {n}"));
                    }
                    return false;
                }
                if l.starts_with("Searching for entities") || l.trim() == "\"lmw\"" || l.starts_with("Found 1 matches") {
                    return false;
                }
                if l.contains("LUDORA") {
                    mlog(&format!("console line: {l:?}"));
                }
                if let Some(k) = l.trim().strip_prefix("LUDORA:") {
                    let _ = proxy.send_event(UserEvent::GameKey(k.trim().to_string()));
                    false
                } else {
                    true
                }
            });
            if lines.iter().any(|l| l.contains("OnPreResetRound") || l.contains("player_spawn")) {
                reapply_at = Some(Instant::now() + Duration::from_millis(1500));
            }
            if !lines.is_empty() {
                let mut g = shared.lock().unwrap();
                for l in lines {
                    g.lines.push_back(l);
                    g.total += 1;
                }
                while g.lines.len() > 400 {
                    g.lines.pop_front();
                }
                drop(g);
                let _ = proxy.send_event(UserEvent::Changed);
            }
            if c.closed {
                con = None;
                shared.lock().unwrap().connected = false;
                connect_after = Instant::now() + Duration::from_secs(5);
            }
        } else {
            while rx.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_millis(120));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

// ---------------------------------------------------------------- global INS hotkey

#[derive(Debug, Clone)]
enum UserEvent {
    Toggle,
    Changed,
    HotkeyFailed,
    /// a key pressed inside the game (CS2 bind -> `echo LUDORA:<key>` -> console)
    GameKey(String),
    /// the console connection was (re)established: install the in-game INS bind
    Connected,
}

#[cfg(windows)]
fn hotkey_thread(proxy: EventLoopProxy<UserEvent>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_NOREPEAT, VK_INSERT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    std::thread::spawn(move || unsafe {
        if RegisterHotKey(std::ptr::null_mut(), 1, MOD_NOREPEAT, VK_INSERT as u32) == 0 {
            let _ = proxy.send_event(UserEvent::HotkeyFailed);
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                let _ = proxy.send_event(UserEvent::Toggle);
            }
        }
    });
}
#[cfg(not(windows))]
fn hotkey_thread(_proxy: EventLoopProxy<UserEvent>) {}

// ---------------------------------------------------------------- menu items

#[derive(Clone)]
enum Act {
    Model { addon: String, path: String },
    Exec(String),
    Cmds(Vec<String>),
    Dist,
    Pitch,
    Yaw,
    Front,
    Launch(Option<String>),
    Instance { appid: u32, name: String, game: String },
    Reset,
    WeaponSel,
    SkinSel,
    ApplySkin,
    GiveWeapon,
    RemoveSkin,
    Refresh,
    Hide,
    Quit,
}

#[derive(Clone)]
struct Item {
    label: String,
    detail: String,
    act: Option<Act>, // None = section header
}

fn header(t: &str) -> Item {
    Item { label: t.into(), detail: String::new(), act: None }
}
fn item(l: &str, d: &str, a: Act) -> Item {
    Item { label: l.into(), detail: d.into(), act: Some(a) }
}

/// Models (*.vmdl_c under models/, outside ref/) of every local addon, and Ludora's cfg files.
fn discover(cs2: &Path) -> (Vec<(String, String)>, Vec<String>) {
    let mut models = Vec::new();
    let addons = cs2.join("game").join("csgo_addons");
    if let Ok(rd) = std::fs::read_dir(&addons) {
        for a in rd.flatten() {
            let name = a.file_name().to_string_lossy().to_string();
            let mdir = a.path().join("models");
            for e in walkdir::WalkDir::new(&mdir).max_depth(4).into_iter().flatten() {
                let p = e.path();
                let rel = p.strip_prefix(a.path()).unwrap_or(p).to_string_lossy().replace('\\', "/");
                if rel.ends_with(".vmdl_c") && !rel.contains("/ref/") && !rel.contains("_physics") {
                    models.push((name.clone(), rel.trim_end_matches("_c").to_string()));
                }
            }
        }
    }
    let mut cfgs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(cs2.join("game").join("csgo").join("cfg")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("ludora_") && n.ends_with(".cfg") {
                cfgs.push(n.trim_end_matches(".cfg").to_string());
            }
        }
    }
    models.sort();
    cfgs.sort();
    (models, cfgs)
}

fn pretty(path: &str) -> String {
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vmdl");
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => stem.into(),
    }
}

// ---------------------------------------------------------------- app

struct App {
    proxy: EventLoopProxy<UserEvent>,
    gfx: Option<gfx::Gfx>,
    shared: Arc<Mutex<GameState>>,
    tx: Sender<Vec<String>>,
    items: Vec<Item>,
    sel: usize,
    hover: Option<usize>,
    scroll: f32,
    mouse: (f32, f32),
    visible: bool,
    notice: String,
    notice_t: Instant,
    confirm: Option<usize>,
    dist: i32,
    pitch: i32,
    yaw: i32,
    hotkey_ok: bool,
    last_items: Instant,
    capture: Option<(PathBuf, Instant)>,
    /// draw the menu inside the game (default) instead of an external window
    ingame: bool,
    game_open: bool,
    last_game_draw: Instant,
    skins: Vec<skins::Skin>,
    weapon_idx: usize,
    skin_idx: usize,
    skin_serial: u32,
}

impl App {
    fn rebuild(&mut self) {
        let st = self.shared.lock().unwrap().clone();
        if let Some(cs2) = &st.cs2_dir {
            self.skins = skins::discover(cs2, &data_dir());
        }
        let mut v = vec![header("MODS")];
        if let Some(cs2) = &st.cs2_dir {
            let (models, cfgs) = discover(cs2);
            if models.is_empty() && cfgs.is_empty() {
                v.push(Item { label: "No hay mods instalados".into(), detail: "Pídele a tu IA que cree uno con Ludora".into(), act: Some(Act::Refresh) });
            }
            for (addon, path) in models {
                let active = st.tools_mode && st.addon.as_deref() == Some(addon.as_str()) && instance_of(&st).is_some();
                let d = if active { format!("Ponerte este modelo · {path}") } else { "Se prueba en la instancia de pruebas de CS2 (Enter para abrirla)".to_string() };
                v.push(item(&pretty(&path), &d, Act::Model { addon, path }));
            }
            v.push(item("Quitar mod", "Vuelves a tu agente normal al momento", Act::Reset));
            for c in cfgs {
                v.push(item(&format!("Config: {}", c.trim_start_matches("ludora_")), &format!("exec {c}"), Act::Exec(c)));
            }
        } else {
            v.push(Item { label: "Counter-Strike 2 no está instalado".into(), detail: String::new(), act: Some(Act::Refresh) });
        }
        v.push(header("SKINS DE ARMAS"));
        v.push(item("Arma", "← → para elegir el arma", Act::WeaponSel));
        v.push(item("Skin", "← → colores de Ludora, skins locales y de la Workshop", Act::SkinSel));
        v.push(item("Aplicar skin", "La pone en la instancia de pruebas y te da el arma", Act::ApplySkin));
        v.push(item("Darme el arma", "give del arma elegida", Act::GiveWeapon));
        v.push(item("Quitar skin", "Vuelve la skin normal del arma elegida", Act::RemoveSkin));
        v.push(header("CÁMARA"));
        v.push(item("Tercera persona", "Verte desde fuera", Act::Cmds(vec!["sv_cheats 1".into(), "thirdperson".into()])));
        v.push(item("Primera persona", "Volver a la vista normal", Act::Cmds(vec!["firstperson".into()])));
        v.push(item("Distancia", "← → para alejar o acercar", Act::Dist));
        v.push(item("Altura", "← → para mirar más desde arriba", Act::Pitch));
        v.push(item("Ángulo", "← → para girar alrededor", Act::Yaw));
        v.push(item("Ver de frente", "La cámara mira a tu cara", Act::Front));
        v.push(header("PARTIDA"));
        v.push(item("Terminar calentamiento", "mp_warmup_end", Act::Cmds(vec!["mp_warmup_end".into()])));
        v.push(item("Quitar bots", "bot_kick", Act::Cmds(vec!["bot_kick".into()])));
        v.push(item("Añadir bot CT", "bot_add_ct", Act::Cmds(vec!["bot_add_ct".into()])));
        v.push(item("Añadir bot T", "bot_add_t", Act::Cmds(vec!["bot_add_t".into()])));
        v.push(item("Volar (noclip)", "Atravesar paredes, otra vez para salir", Act::Cmds(vec!["sv_cheats 1".into(), "noclip".into()])));
        v.push(item("Reiniciar partida", "mp_restartgame 1", Act::Cmds(vec!["mp_restartgame 1".into()])));
        // test instances (any game) made by Ludora: launch them from here
        let reg: Vec<serde_json::Value> = std::fs::read(data_dir().join("instances.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if !reg.is_empty() {
            v.push(header("INSTANCIAS DE PRUEBA"));
            for r in reg {
                let (Some(appid), Some(name)) = (r["appid"].as_u64(), r["name"].as_str()) else { continue };
                let game = r["game"].as_str().unwrap_or("juego").to_string();
                v.push(item(&format!("{game} · {name}"), "Abrir esta copia de pruebas (el juego original no se toca)", Act::Instance { appid: appid as u32, name: name.into(), game }));
            }
        }
        v.push(header("LUDORA"));
        let default_addon = st.addon.clone().or_else(|| st.cs2_dir.as_ref().and_then(|c| discover(c).0.first().map(|m| m.0.clone())));
        v.push(item("Abrir CS2 en modo pruebas", "Workshop Tools, sin VAC (-insecure), de_dust2", Act::Launch(default_addon)));
        v.push(item("Actualizar lista de mods", "", Act::Refresh));
        v.push(item("Ocultar menú", "También con INS o Esc", Act::Hide));
        v.push(item("Cerrar Ludora menu", "Lo cierra del todo (la × de arriba a la derecha hace lo mismo)", Act::Quit));
        self.items = v;
        if self.sel >= self.items.len() || self.items[self.sel].act.is_none() {
            self.sel = self.items.iter().position(|i| i.act.is_some()).unwrap_or(0);
        }
        self.last_items = Instant::now();
    }

    fn note(&mut self, s: impl Into<String>) {
        self.notice = s.into();
        self.notice_t = Instant::now();
    }

    fn send(&mut self, cmds: Vec<String>) -> bool {
        let st = self.shared.lock().unwrap().clone();
        if !st.connected {
            if st.running_pid.is_some() && !st.tools_mode {
                self.note("CS2 está abierto en modo normal: usa «Abrir CS2 en modo pruebas».");
            } else if st.running_pid.is_some() {
                self.note("Conectando con la consola de CS2… espera a que cargue el mapa.");
            } else {
                self.note("CS2 está cerrado: usa «Abrir CS2 en modo pruebas».");
            }
            return false;
        }
        let _ = self.tx.send(cmds);
        true
    }

    fn launch(&mut self, addon: Option<String>, idx: usize) {
        let st = self.shared.lock().unwrap().clone();
        let Some(cs2) = st.cs2_dir.clone() else { return self.note("No encuentro Counter-Strike 2.") };
        if let Some(pid) = st.running_pid {
            if self.confirm != Some(idx) {
                self.confirm = Some(idx);
                return self.note("CS2 ya está abierto. Pulsa Enter otra vez para cerrarlo y abrirlo en modo pruebas.");
            }
            let mut sys = sysinfo::System::new();
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            if let Some(p) = sys.process(sysinfo::Pid::from_u32(pid)) {
                p.kill();
            }
            std::thread::sleep(Duration::from_secs(3));
        }
        self.confirm = None;
        let bin = cs2.join("game").join("bin").join("win64");
        let mut args = vec!["-steam".to_string(), "-tools".into(), "-insecure".into(), "-condebug".into()];
        if let Some(a) = &addon {
            args.push("-addon".into());
            args.push(a.clone());
        }
        args.extend(["+map".into(), "de_dust2".into()]);
        let mut c = std::process::Command::new(bin.join("cs2.exe"));
        c.args(&args).current_dir(&bin).env("SteamAppId", "730").env("SteamGameId", "730");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x00000008 | 0x00000200);
        }
        match c.spawn() {
            Ok(_) => self.note(format!("Abriendo CS2 en modo pruebas{}… tarda un poco.", addon.map(|a| format!(" con el addon '{a}'")).unwrap_or_default())),
            Err(e) => self.note(format!("No pude abrir CS2: {e}")),
        }
    }

    /// Open (creating it if needed) the CS2 test instance used for wearing mod models.
    fn open_mod_instance(&mut self, addon: Option<String>, idx: usize) {
        let reg: Vec<serde_json::Value> = std::fs::read(data_dir().join("instances.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let existing = reg.iter().find(|r| r["appid"].as_u64() == Some(CS2_APPID as u64)).and_then(|r| r["name"].as_str().map(|s| s.to_string()));
        if self.confirm != Some(idx) {
            self.confirm = Some(idx);
            return self.note(match &existing {
                Some(n) => format!("Los modelos se prueban en la instancia de pruebas '{n}'. Pulsa Enter otra vez para abrir CS2 desde ella."),
                None => "Los modelos se prueban en una instancia de pruebas (copia de CS2 que no ocupa espacio). Pulsa Enter otra vez para crearla y abrirla.".into(),
            });
        }
        let name = match existing {
            Some(n) => n,
            None => {
                let ludora = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ludora.exe")));
                let ok = ludora.map(|l| {
                    let mut c = std::process::Command::new(l);
                    c.args(["test_instance_create", "730", "name=mods"]);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        c.creation_flags(0x08000000);
                    }
                    c.output().map(|o| o.status.success()).unwrap_or(false)
                });
                if ok != Some(true) {
                    return self.note("No pude crear la instancia de pruebas.");
                }
                "mods".to_string()
            }
        };
        let _ = addon;
        self.confirm = Some(idx); // launch_instance asks again only if CS2 is running
        self.launch_instance(CS2_APPID, &name, "Counter-Strike 2", idx);
    }

    fn launch_instance(&mut self, appid: u32, name: &str, game: &str, idx: usize) {
        let st = self.shared.lock().unwrap().clone();
        let mut args = String::new();
        if appid == CS2_APPID {
            if let Some(pid) = st.running_pid {
                if self.confirm != Some(idx) {
                    self.confirm = Some(idx);
                    return self.note("CS2 ya está abierto. Pulsa Enter otra vez para cerrarlo y abrir la instancia.");
                }
                let mut sys = sysinfo::System::new();
                sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
                if let Some(p) = sys.process(sysinfo::Pid::from_u32(pid)) {
                    p.kill();
                }
                std::thread::sleep(Duration::from_secs(3));
            }
            let addon = st.cs2_dir.as_ref().and_then(|c| discover(c).0.first().map(|m| m.0.clone()));
            args = format!("-tools -insecure -condebug{} +map de_dust2", addon.map(|a| format!(" -addon {a}")).unwrap_or_default());
        }
        self.confirm = None;
        let ludora = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ludora.exe")));
        let Some(ludora) = ludora else { return };
        let mut c = std::process::Command::new(ludora);
        c.args(["test_instance_launch", &appid.to_string(), &format!("name={name}"), &format!("args={args}")]);
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        match c.spawn() {
            Ok(_) => self.note(format!("Abriendo {game} desde la instancia '{name}'…")),
            Err(e) => self.note(format!("No pude abrir la instancia: {e}")),
        }
    }

    fn activate(&mut self, idx: usize) {
        let Some(act) = self.items.get(idx).and_then(|i| i.act.clone()) else { return };
        if !matches!(act, Act::Launch(_) | Act::Model { .. }) {
            self.confirm = None;
        }
        match act {
            Act::Model { addon, path } => {
                let st = self.shared.lock().unwrap().clone();
                // Verified in game: `setmodel` and the SetModel input leave the player with no model.
                // What works: the mod model replaces the default agents (SAS / Phoenix) as loose files
                // inside a Ludora TEST INSTANCE (never the real install), then `reload_model`.
                match instance_of(&st) {
                    Some(inst) if st.tools_mode && st.addon.as_deref() == Some(addon.as_str()) => {
                        self.note(format!("Preparando {}… (compilando la primera vez, unos segundos)", pretty(&path)));
                        let shared = self.shared.clone();
                        let tx = self.tx.clone();
                        let cs2 = st.cs2_dir.clone().unwrap_or_default();
                        std::thread::spawn(move || {
                            let msg = match wear_model(&cs2, &inst, &addon, &path) {
                                Ok(cmds) => {
                                    let _ = tx.send(cmds);
                                    format!("Ahora eres {} (CT y T por defecto). Usa «Tercera persona» para verte.", pretty(&path))
                                }
                                Err(e) => format!("No pude poner el modelo: {e}"),
                            };
                            shared.lock().unwrap().async_note = Some(msg);
                        });
                    }
                    Some(_) => self.launch(Some(addon), idx),
                    None => self.open_mod_instance(Some(addon), idx),
                }
            }
            Act::Exec(c) => {
                if self.send(vec![format!("exec {c}")]) {
                    self.note(format!("Ejecutado {c}."));
                }
            }
            Act::Cmds(c) => {
                let label = self.items[idx].label.clone();
                if self.send(c) {
                    self.note(format!("{label}: hecho."));
                }
            }
            Act::Dist | Act::Pitch | Act::Yaw => self.adjust(idx, 0),
            Act::WeaponSel | Act::SkinSel => self.adjust(idx, 1),
            Act::GiveWeapon => {
                let w = &skins::WEAPONS[self.weapon_idx];
                if self.send(vec!["sv_cheats 1".into(), format!("give {}", w.give)]) {
                    self.note(format!("Te he dado {}.", w.label));
                }
            }
            Act::ApplySkin | Act::RemoveSkin => {
                let st = self.shared.lock().unwrap().clone();
                let Some(inst) = instance_of(&st).filter(|_| st.tools_mode) else {
                    return self.open_mod_instance(None, idx);
                };
                let cs2 = st.cs2_dir.clone().unwrap_or_default();
                let addon = st.addon.clone().or_else(|| discover(&cs2).0.first().map(|m| m.0.clone())).unwrap_or_else(|| "ludora".into());
                let w = &skins::WEAPONS[self.weapon_idx];
                if matches!(act, Act::RemoveSkin) {
                    let cmds = skins::remove(&inst, &addon, w);
                    if cmds.is_empty() {
                        self.note(format!("{} ya tiene su skin normal.", w.label));
                    } else if self.send(cmds) {
                        self.note(format!("Skin quitada: {} vuelve a la normal.", w.label));
                    }
                    return;
                }
                let list = skins::for_weapon(&self.skins, w.key);
                let Some(skin) = list.get(self.skin_idx.min(list.len().saturating_sub(1))).map(|s| (*s).clone()) else { return };
                self.skin_serial += 1;
                let serial = self.skin_serial;
                self.note(format!("Preparando {} {}… (la primera vez de cada arma tarda unos segundos)", w.label, skin.name));
                let (shared, tx) = (self.shared.clone(), self.tx.clone());
                let widx = self.weapon_idx;
                std::thread::spawn(move || {
                    let w = &skins::WEAPONS[widx];
                    let msg = match skins::apply(&cs2, &inst, &addon, w, &skin, serial) {
                        Ok(cmds) => {
                            let _ = tx.send(cmds);
                            format!("{} con skin {} lista: ya la tienes en la mano.", w.label, skin.name)
                        }
                        Err(e) => format!("No pude aplicar la skin: {e}"),
                    };
                    mlog(&msg);
                    shared.lock().unwrap().async_note = Some(msg);
                });
            }
            Act::Front => {
                self.yaw = 180;
                self.send(vec!["sv_cheats 1".into(), "thirdperson".into(), "cam_idealyaw 180".into()]);
            }
            Act::Launch(a) => self.launch(a, idx),
            Act::Instance { appid, name, game } => self.launch_instance(appid, &name, &game, idx),
            Act::Reset => {
                let st = self.shared.lock().unwrap().clone();
                self.shared.lock().unwrap().sticky = None;
                match instance_of(&st) {
                    Some(inst) => {
                        let cmds = unwear(&inst);
                        if self.send(cmds) {
                            self.note("Mod quitado: vuelves a tu agente normal.");
                        }
                    }
                    None => self.note("No hay ningún modelo puesto (los modelos solo se ponen en la instancia de pruebas)."),
                }
            }
            Act::Refresh => {
                self.rebuild();
                self.note("Lista actualizada.");
            }
            Act::Hide => {
                if self.ingame {
                    self.game_close();
                } else {
                    self.set_visible(false)
                }
            }
            Act::Quit => self.quit(),
        }
    }

    fn adjust(&mut self, idx: usize, dir: i32) {
        match self.items[idx].act {
            Some(Act::WeaponSel) => {
                let n = skins::WEAPONS.len() as i32;
                self.weapon_idx = ((self.weapon_idx as i32 + dir + n) % n) as usize;
                self.skin_idx = 0;
                return;
            }
            Some(Act::SkinSel) => {
                let n = skins::for_weapon(&self.skins, skins::WEAPONS[self.weapon_idx].key).len().max(1) as i32;
                self.skin_idx = ((self.skin_idx as i32 + dir + n) % n) as usize;
                return;
            }
            _ => {}
        }
        let cmd = match self.items[idx].act {
            Some(Act::Dist) => {
                self.dist = (self.dist + dir * 15).clamp(30, 400);
                format!("cam_idealdist {}", self.dist)
            }
            Some(Act::Pitch) => {
                self.pitch = (self.pitch + dir * 5).clamp(-60, 80);
                format!("cam_idealpitch {}", self.pitch)
            }
            Some(Act::Yaw) => {
                self.yaw = (self.yaw + dir * 15 + 360) % 360;
                format!("cam_idealyaw {}", if self.yaw > 180 { self.yaw - 360 } else { self.yaw })
            }
            _ => return,
        };
        self.send(vec!["sv_cheats 1".into(), "thirdperson".into(), cmd]);
    }

    fn value_of(&self, idx: usize) -> Option<String> {
        match self.items[idx].act {
            Some(Act::Dist) => Some(self.dist.to_string()),
            Some(Act::Pitch) => Some(format!("{}°", self.pitch)),
            Some(Act::Yaw) => Some(format!("{}°", if self.yaw > 180 { self.yaw - 360 } else { self.yaw })),
            Some(Act::WeaponSel) => Some(skins::WEAPONS[self.weapon_idx].label.to_string()),
            Some(Act::SkinSel) => {
                let list = skins::for_weapon(&self.skins, skins::WEAPONS[self.weapon_idx].key);
                list.get(self.skin_idx.min(list.len().saturating_sub(1))).map(|s| {
                    let mut t = format!("{} ({})", s.name, s.source);
                    if t.chars().count() > 24 {
                        t = t.chars().take(23).collect::<String>() + "…";
                    }
                    t
                })
            }
            _ => None,
        }
    }

    fn set_visible(&mut self, v: bool) {
        if !v && self.visible && self.shared.lock().unwrap().connected {
            // CS2 opens its pause menu when it loses focus; close it once the game has focus again
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(350));
                let _ = tx.send(vec!["gameui_hide".into()]);
            });
        }
        self.visible = v;
        if let Some(g) = &self.gfx {
            g.window.set_visible(v);
            if v {
                g.window.focus_window();
                g.window.request_redraw();
            }
        }
        if v {
            self.rebuild();
        }
    }

    // ------------------------------------------------------------ in-game menu

    const GAME_KEYS: &'static [(&'static str, &'static str)] = &[
        ("uparrow", "up"), ("downarrow", "down"), ("leftarrow", "left"), ("rightarrow", "right"),
        ("enter", "ok"), ("kp_enter", "ok"), ("backspace", "back"),
    ];

    fn game_key(&mut self, k: &str) {
        mlog(&format!("game key {k} (menu open: {})", self.game_open));
        match k {
            "menu" | "back" if self.game_open || k == "menu" => {
                if self.game_open {
                    self.game_close();
                } else {
                    self.game_open_menu();
                }
                return;
            }
            _ if !self.game_open => return,
            "up" => self.move_sel(-1),
            "down" => self.move_sel(1),
            "left" => self.adjust(self.sel, -1),
            "right" => {
                if self.value_of(self.sel).is_some() {
                    self.adjust(self.sel, 1)
                } else {
                    self.activate(self.sel)
                }
            }
            "ok" => self.activate(self.sel),
            _ => {}
        }
        self.game_draw(true);
    }

    fn game_open_menu(&mut self) {
        self.rebuild();
        self.game_open = true;
        let mut cmds: Vec<String> = Self::GAME_KEYS.iter().map(|(key, ev)| format!("bind {key} \"echo LUDORA:{ev}\"")).collect();
        cmds.push("gameui_hide".into());
        let _ = self.tx.send(cmds);
        self.note("INS cierra el menú · flechas para moverte · Enter o → para aplicar");
        self.game_draw(true);
    }

    fn game_close(&mut self) {
        self.game_open = false;
        // the menu keys were unbound before we opened (checked at design time); free them again
        let mut cmds: Vec<String> = Self::GAME_KEYS.iter().map(|(key, _)| format!("unbind {key}")).collect();
        cmds.push("ent_fire lmw Kill".into());
        let _ = self.tx.send(cmds);
    }

    /// Render the menu as a CS2 game_text (screen-space HUD text). `rebuild_entity` recreates it
    /// with the new text; otherwise only re-Display so it stays on screen.
    fn game_draw(&mut self, rebuild_entity: bool) {
        self.last_game_draw = Instant::now();
        if !rebuild_entity {
            let mut cmds = vec!["getpos".to_string()];
            if let Some(c) = panel_pos_cmd(&self.shared) {
                cmds.push(c);
            }
            let _ = self.tx.send(cmds);
            return;
        }
        let st = self.shared.lock().unwrap().clone();
        let _ = &st;
        let mut lines: Vec<String> = vec!["LUDORA".to_string()];
        // window of rows around the selection
        let rows: Vec<usize> = (0..self.items.len()).collect();
        let pos = rows.iter().position(|&i| i == self.sel).unwrap_or(0);
        let start = pos.saturating_sub(3).min(rows.len().saturating_sub(7));
        for &i in rows.iter().skip(start).take(7) {
            let it = &self.items[i];
            let line = match &it.act {
                None => format!("— {} —", it.label),
                Some(_) => {
                    let mark = if i == self.sel { ">> " } else { "   " };
                    match self.value_of(i) {
                        Some(v) => format!("{mark}{}   < {v} >", it.label),
                        None => format!("{mark}{}", it.label),
                    }
                }
            };
            lines.push(line);
        }
        if !self.notice.is_empty() && self.notice_t.elapsed() < Duration::from_secs(10) {
            lines.push(String::new());
            lines.push(self.notice.chars().take(44).collect());
        }
        lines.push("INS cerrar".into());
        let msg: String = lines.join("\\n").replace('"', "'");
        // the whole console command must stay under CS2's ~512 byte line limit
        let mut msg = msg;
        while msg.len() > 360 {
            msg.pop();
        }
        // world-space panel: CS2 draws point_worldtext (HUD-style game_text / env_hudhint are not
        // shown). Recreated with the new text, then kept in front of the player's eyes.
        // whole command < 512 bytes or CS2 creates a bare, nameless panel
        let mut msg = msg;
        while msg.len() > 280 {
            msg.pop();
        }
        let create = format!("ent_create point_worldtext {{\"targetname\" \"lmw\" \"message\" \"{msg}\" \"font_size\" \"40\" \"world_units_per_pixel\" \"0.06\" \"reorient_mode\" \"1\" \"color\" \"255 214 120 255\"}}");
        mlog(&format!("create ({} bytes): {create}", create.len()));
        let _ = self.tx.send(vec![
            "ent_fire lmw Kill".into(),
            create,
            "getpos".into(),
        ]);
        // move it once it exists (ent_create spawns at the end of the frame)
        self.shared.lock().unwrap().panel_idx = None;
        let tx = self.tx.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            let _ = tx.send(vec!["ent_find lmw".into()]);
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(80));
                if let Some(cmd) = panel_pos_cmd(&shared) {
                    let _ = tx.send(vec![cmd]);
                    break;
                }
            }
        });
    }

    fn move_sel(&mut self, d: i32) {
        let n = self.items.len() as i32;
        let mut i = self.sel as i32;
        for _ in 0..n {
            i = (i + d + n) % n;
            if self.items[i as usize].act.is_some() {
                break;
            }
        }
        self.sel = i as usize;
        self.ensure_visible();
    }

    // layout ------------------------------------------------------
    const LIST_TOP: f32 = 78.0;
    const LIST_BOTTOM: f32 = H - 168.0;

    fn row_h(it: &Item) -> f32 {
        if it.act.is_none() { 34.0 } else { 46.0 }
    }

    fn row_y(&self, idx: usize) -> f32 {
        Self::LIST_TOP + self.items[..idx].iter().map(Self::row_h).sum::<f32>() - self.scroll
    }

    fn ensure_visible(&mut self) {
        let y = self.row_y(self.sel);
        let h = Self::row_h(&self.items[self.sel]);
        if y < Self::LIST_TOP {
            self.scroll -= Self::LIST_TOP - y;
        } else if y + h > Self::LIST_BOTTOM {
            self.scroll += y + h - Self::LIST_BOTTOM;
        }
        self.scroll = self.scroll.max(0.0);
    }

    fn in_close(m: (f32, f32)) -> bool {
        m.0 >= W - 46.0 && m.0 <= W - 14.0 && m.1 >= 17.0 && m.1 <= 49.0
    }

    /// Close the menu completely: clean console disconnect, process exit (no copy left behind).
    fn quit(&mut self) {
        mlog("closed by the user");
        if let Some(g) = &self.gfx {
            g.window.set_visible(false);
        }
        self.shared.lock().unwrap().quit = true;
        // the worker closes the console socket and exits; this is a safety net if it is stuck
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            std::process::exit(0);
        });
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if !(Self::LIST_TOP..Self::LIST_BOTTOM).contains(&y) || !(12.0..W - 12.0).contains(&x) {
            return None;
        }
        (0..self.items.len()).find(|&i| {
            let ry = self.row_y(i);
            self.items[i].act.is_some() && y >= ry && y < ry + Self::row_h(&self.items[i])
        })
    }

    fn draw(&mut self) {
        let pending = self.shared.lock().unwrap().async_note.take();
        if let Some(n) = pending {
            self.note(n);
        }
        let st = self.shared.lock().unwrap().clone();
        if self.last_items.elapsed() > Duration::from_secs(3) {
            self.rebuild();
        }
        let items = self.items.clone();
        let values: Vec<Option<String>> = (0..items.len()).map(|i| self.value_of(i)).collect();
        let (sel, hover, notice, notice_age) = (self.sel, self.hover, self.notice.clone(), self.notice_t.elapsed());
        let close_hover = Self::in_close(self.mouse);
        let rows: Vec<f32> = (0..items.len()).map(|i| self.row_y(i)).collect();
        let Some(g) = self.gfx.as_mut() else { return };

        // list
        for (i, it) in items.iter().enumerate() {
            let y = rows[i];
            let h = Self::row_h(it);
            if y + h < Self::LIST_TOP || y > Self::LIST_BOTTOM {
                continue;
            }
            match &it.act {
                None => {
                    g.text(22.0, y + 12.0, &it.label, 12.0, HEAD);
                }
                Some(_) => {
                    let bg = if i == sel { Some(SEL) } else if Some(i) == hover { Some(HOVER) } else { None };
                    if let Some(c) = bg {
                        g.rect(12.0, y + 2.0, W - 24.0, h - 4.0, 9.0, c);
                    }
                    g.text(26.0, y + 6.0, &it.label, 16.0, TXT);
                    if !it.detail.is_empty() {
                        let d: String = it.detail.chars().take(62).collect();
                        g.text(26.0, y + 26.0, &d, 12.0, if i == sel { [0.85, 0.89, 1.0, 1.0] } else { DIM });
                    }
                    if let Some(v) = &values[i] {
                        let t = format!("‹  {v}  ›");
                        let tw = g.measure(&t, 15.0);
                        g.text(W - 34.0 - tw, y + 13.0, &t, 15.0, TXT);
                    }
                }
            }
        }
        // fade edges of the list
        g.rect(0.0, 64.0, W, Self::LIST_TOP - 64.0, 0.0, BG);
        g.rect(0.0, Self::LIST_BOTTOM, W, H - Self::LIST_BOTTOM, 0.0, BG);
        // header (after the list so scrolled rows never cover it)
        g.rect(0.0, 0.0, W, 64.0, 0.0, PANEL);
        g.text(20.0, 12.0, "Ludora", 24.0, TXT);
        g.text(20.0, 41.0, "Counter-Strike 2 · menú de mods", 13.0, DIM);
        let (pill, col) = if st.connected {
            (format!("Conectado{}", st.addon.as_ref().map(|a| format!(" · {a}")).unwrap_or_default()), OK)
        } else if st.running_pid.is_some() && st.tools_mode {
            ("Conectando…".to_string(), WARN)
        } else if st.running_pid.is_some() {
            ("CS2 en modo normal".to_string(), WARN)
        } else {
            ("CS2 cerrado".to_string(), OFF)
        };
        let pw = g.measure(&pill, 13.0) + 30.0;
        let px = W - pw - 60.0;
        g.rect(px, 20.0, pw, 26.0, 13.0, [col[0] * 0.25, col[1] * 0.25, col[2] * 0.25, 1.0]);
        g.rect(px + 12.0, 29.0, 8.0, 8.0, 4.0, col);
        g.text(px + 26.0, 24.0, &pill, 13.0, col);
        // close button: quits the menu completely (not just hides it)
        let close_bg = if close_hover { [0.78, 0.22, 0.22, 1.0] } else { [0.20, 0.21, 0.26, 1.0] };
        g.rect(W - 46.0, 17.0, 32.0, 32.0, 9.0, close_bg);
        let cw = g.measure("×", 26.0);
        g.text(W - 30.0 - cw / 2.0, 16.0, "×", 26.0, TXT);


        // notice + console
        let mut y = Self::LIST_BOTTOM + 8.0;
        if !notice.is_empty() && notice_age < Duration::from_secs(12) {
            g.rect(12.0, y, W - 24.0, 30.0, 8.0, [0.16, 0.13, 0.07, 1.0]);
            let n: String = notice.chars().take(70).collect();
            g.text(22.0, y + 7.0, &n, 13.0, HEAD);
        }
        y += 38.0;
        g.rect(12.0, y, W - 24.0, 84.0, 8.0, PANEL);
        g.text(22.0, y + 6.0, "Consola del juego", 11.0, DIM);
        let noise = |l: &str| l.trim().is_empty() || l.starts_with("====") || l.contains("VConsole") || l.contains("[VConComm]") || l.starts_with("Connection in progress");
        let tail: Vec<String> = st.lines.iter().rev().filter(|l| !noise(l)).take(4).cloned().collect();
        for (k, l) in tail.iter().rev().enumerate() {
            let mut s: String = l.chars().take(66).collect();
            if l.chars().count() > 66 {
                s.push('…');
            }
            let col = if s.starts_with('>') { [0.55, 0.75, 1.0, 1.0] } else if s.to_lowercase().contains("unknown") || s.to_lowercase().contains("error") || s.to_lowercase().contains("can't") { WARN } else { TXT };
            g.text(22.0, y + 22.0 + k as f32 * 15.0, &s, 12.0, col);
        }
        if tail.is_empty() {
            g.text(22.0, y + 26.0, "Sin conexión: abre CS2 en modo pruebas para ver aquí lo que responde.", 12.0, DIM);
        }
        let capture = self.capture.clone();
        let hint = if self.hotkey_ok { "↑↓ elegir   Enter aplicar   ← → ajustar   INS / Esc ocultar" } else { "INS no disponible (¿otra copia abierta?)   Esc ocultar" };
        let hw = g.measure(hint, 12.0);
        g.text((W - hw) / 2.0, H - 26.0, hint, 12.0, DIM);
        match capture {
            // wait for the worker's first scan so the status is real
            Some((path, t0)) if t0.elapsed() > Duration::from_millis(2500) => {
                let r = g.capture(BG, &path);
                println!("{}", r.map(|_| format!("captured {}", path.display())).unwrap_or_else(|e| e));
                std::process::exit(0);
            }
            Some(_) => {
                g.capture(BG, Path::new("NUL")).ok();
            }
            None => g.frame(BG),
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Ludora menu")
            .with_inner_size(LogicalSize::new(W as f64, H as f64))
            .with_position(LogicalPosition::new(40.0, 70.0))
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_visible(self.visible && self.capture.is_none());
        let window = Arc::new(el.create_window(attrs).expect("window"));
        self.gfx = Some(gfx::Gfx::new(window.clone(), (W, H)));
        self.rebuild();
        self.note("Ludora menu listo: INS lo abre y lo cierra, también dentro del juego.");
        // --select <text>: preselect an item (used for documentation captures)
        if let Some(q) = std::env::args().skip_while(|a| a != "--select").nth(1) {
            if let Some(i) = self.items.iter().position(|it| it.act.is_some() && it.label.to_lowercase().contains(&q.to_lowercase())) {
                self.sel = i;
                self.ensure_visible();
            }
        }
        if self.visible {
            window.request_redraw();
        }
    }

    fn user_event(&mut self, _el: &ActiveEventLoop, ev: UserEvent) {
        match ev {
            UserEvent::Toggle => {
                let v = !self.visible;
                self.set_visible(v);
            }
            UserEvent::Changed => {
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            UserEvent::Connected => {
                if self.ingame {
                    let _ = self.tx.send(vec!["bind INS \"echo LUDORA:menu\"".into()]);
                    self.game_open = false;
                } else {
                    // a previous in-game build bound INS inside CS2; the window menu owns INS globally
                    let _ = self.tx.send(vec!["unbind INS".into()]);
                }
            }
            UserEvent::GameKey(k) => self.game_key(&k),
            UserEvent::HotkeyFailed => {
                self.hotkey_ok = false;
                self.note("No pude registrar la tecla INS (¿hay otra copia de Ludora menu abierta?).");
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => {
                let _ = el;
                self.quit();
            }
            WindowEvent::Resized(s) => {
                // ignore bogus sizes Windows reports for hidden/odd states; the menu has a fixed size
                if let Some(g) = self.gfx.as_mut() {
                    let want = ((W * g.scale).round() as u32, (H * g.scale).round() as u32);
                    if (s.width, s.height) == want || (s.width > 0 && s.width < 4096 && s.height < 4096 && self.capture.is_none()) {
                        g.resize(s.width.min(want.0.max(s.width)), s.height);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(g) = self.gfx.as_mut() {
                    g.scale = scale_factor as f32;
                }
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.logical_key {
                    Key::Named(NamedKey::ArrowUp) => self.move_sel(-1),
                    Key::Named(NamedKey::ArrowDown) => self.move_sel(1),
                    Key::Named(NamedKey::ArrowLeft) => self.adjust(self.sel, -1),
                    Key::Named(NamedKey::ArrowRight) => self.adjust(self.sel, 1),
                    Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => self.activate(self.sel),
                    Key::Named(NamedKey::Escape) => self.set_visible(false),
                    Key::Named(NamedKey::PageDown) => (0..6).for_each(|_| self.move_sel(1)),
                    Key::Named(NamedKey::PageUp) => (0..6).for_each(|_| self.move_sel(-1)),
                    _ => {}
                }
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let s = self.gfx.as_ref().map(|g| g.scale).unwrap_or(1.0);
                self.mouse = (position.x as f32 / s, position.y as f32 / s);
                let h = self.hit(self.mouse.0, self.mouse.1);
                if h != self.hover {
                    self.hover = h;
                    if let Some(g) = &self.gfx {
                        g.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if Self::in_close(self.mouse) {
                    self.quit();
                } else if self.mouse.1 < 64.0 {
                    if let Some(g) = &self.gfx {
                        let _ = g.window.drag_window();
                    }
                } else if let Some(i) = self.hit(self.mouse.0, self.mouse.1) {
                    self.sel = i;
                    // click on the ‹ › arrows adjusts values
                    if self.value_of(i).is_some() && self.mouse.0 > W - 160.0 {
                        let dir = if self.mouse.0 > W - 70.0 { 1 } else { -1 };
                        self.adjust(i, dir);
                    } else {
                        self.activate(i);
                    }
                }
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 46.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                let content: f32 = self.items.iter().map(Self::row_h).sum();
                self.scroll = (self.scroll - d).clamp(0.0, (content - (Self::LIST_BOTTOM - Self::LIST_TOP)).max(0.0));
                if let Some(g) = &self.gfx {
                    g.window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.ingame {
            if self.game_open {
                if self.last_game_draw.elapsed() > Duration::from_millis(250) {
                    self.game_draw(false);
                }
                el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(120)));
            } else {
                el.set_control_flow(ControlFlow::Wait);
            }
            return;
        }
        if self.capture.is_some() {
            // hidden windows get no WM_PAINT: draw directly
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(200)));
            if self.gfx.is_some() {
                self.draw();
            }
            return;
        }
        if self.visible {
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(400)));
            if let Some(g) = &self.gfx {
                g.window.request_redraw();
            }
        } else {
            el.set_control_flow(ControlFlow::Wait);
        }
    }
}

/// Only one menu may own the INS hotkey and the game's single console connection:
/// a newly started menu replaces older copies.
fn replace_older_copies() {
    use std::io::Write;
    use sysinfo::{ProcessesToUpdate, System};
    // 1. ask the running menu to close its console connection cleanly and exit
    if let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], RELAY_PORT).into(), Duration::from_millis(300)) {
        let _ = writeln!(s, "{}", serde_json::json!({"quit": true}));
        std::thread::sleep(Duration::from_millis(1200));
    }
    // 2. anything still running (old builds without the quit request) is terminated
    let me = std::process::id();
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut killed = false;
    for p in sys.processes().values() {
        if p.pid().as_u32() != me && p.name().to_string_lossy().eq_ignore_ascii_case("ludora-menu.exe") {
            killed |= p.kill();
        }
    }
    if killed {
        std::thread::sleep(Duration::from_millis(600));
    }
}

/// Local relay on 127.0.0.1:29010 so Ludora's `game_console` (and AI agents) can use the
/// game console while this menu holds the game's only VConsole connection.
/// Protocol: one JSON line {"commands": [...], "wait_ms": n} -> one JSON line {"connected", "output": [...]}.
fn relay(shared: Arc<Mutex<GameState>>, tx: Sender<Vec<String>>) {
    use std::io::{BufRead, BufReader, Write};
    let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", RELAY_PORT)) else { return };
    for stream in listener.incoming().flatten() {
        let shared = shared.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            let mut rd = BufReader::new(stream.try_clone().ok()?);
            rd.read_line(&mut line).ok()?;
            let req: serde_json::Value = serde_json::from_str(&line).ok()?;
            if req["quit"] == serde_json::json!(true) {
                let mut s = stream;
                let _ = writeln!(s, "{}", serde_json::json!({"quitting": true}));
                shared.lock().unwrap().quit = true;
                return Some(());
            }
            let cmds: Vec<String> = req["commands"].as_array()?.iter().filter_map(|c| c.as_str().map(|s| s.to_string())).collect();
            let wait = req["wait_ms"].as_u64().unwrap_or(1500).min(30000);
            let (connected, start) = {
                let g = shared.lock().unwrap();
                (g.connected, g.total)
            };
            let mut out = Vec::new();
            if connected {
                let _ = tx.send(cmds);
                std::thread::sleep(Duration::from_millis(wait));
                let g = shared.lock().unwrap();
                let first = g.total.saturating_sub(g.lines.len() as u64);
                for (i, l) in g.lines.iter().enumerate() {
                    if first + i as u64 >= start && !l.starts_with("> ") {
                        out.push(l.clone());
                    }
                }
            }
            let resp = serde_json::json!({"connected": connected, "output": out});
            let mut s = stream;
            let _ = writeln!(s, "{}", resp);
            Some(())
        });
    }
}

fn main() {
    // --wear <addon> <models/x/x.vmdl> | --unwear : the menu's model action from the command line
    let argv: Vec<String> = std::env::args().collect();
    // --skin-template <weapon key> : export the weapon's UV colour texture for painting a skin
    if let Some(i) = argv.iter().position(|a| a == "--skin-template") {
        let cs2 = find_cs2().unwrap_or_default();
        let key = argv.get(i + 1).cloned().unwrap_or_default();
        let addon = argv.get(i + 2).cloned().unwrap_or_else(|| "puro".into());
        let r = match skins::WEAPONS.iter().find(|w| w.key == key) {
            None => Err(format!("unknown weapon '{key}' (keys: {})", skins::WEAPONS.iter().map(|w| w.key).collect::<Vec<_>>().join(", "))),
            Some(w) => skins::template(&cs2, &addon, w, &data_dir().join("skins").join("_templates")),
        };
        match r {
            Ok(p) => println!("{}", serde_json::json!({"template": p, "how_to": "paint over this PNG (same size and UV layout), save it next to a skin.json like {\"name\": \"My skin\", \"weapon\": \"KEY\", \"color\": \"color.png\"} in ludora-data/skins/<name>/ (or upload that folder with workshop_upload); the Ludora mod menu lists it under Skin".replace("KEY", &key)})),
            Err(e) => println!("{}", serde_json::json!({"error": e})),
        }
        return;
    }
    // --skin <weapon key> <skin name> | --unskin <weapon key> : the menu's skin actions from the command line
    if let Some(i) = argv.iter().position(|a| a == "--skin" || a == "--unskin") {
        let mut st = GameState { cs2_dir: find_cs2(), ..Default::default() };
        scan_process(&mut st);
        let cs2 = st.cs2_dir.clone().unwrap_or_default();
        let addon = st.addon.clone().unwrap_or_else(|| "puro".into());
        let key = argv.get(i + 1).cloned().unwrap_or_default();
        let r = match (instance_of(&st), skins::WEAPONS.iter().find(|w| w.key == key)) {
            (None, _) => Err("CS2 is not running from a Ludora test instance".to_string()),
            (_, None) => Err(format!("unknown weapon '{key}'")),
            (Some(inst), Some(w)) if argv[i] == "--unskin" => Ok(skins::remove(&inst, &addon, w)),
            (Some(inst), Some(w)) => {
                let name = argv.get(i + 2).cloned().unwrap_or_else(|| "Rojo".into());
                let all = skins::discover(&cs2, &data_dir());
                match all.iter().find(|s| s.name.eq_ignore_ascii_case(&name)) {
                    Some(skin) => skins::apply(&cs2, &inst, &addon, w, skin, (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 1000000) as u32),
                    None => Err(format!("no skin named '{name}'")),
                }
            }
        };
        match r {
            Ok(cmds) => {
                let out = vconsole::run(vconsole::DEFAULT_PORT, &cmds, 2500);
                println!("{}", serde_json::json!({"commands": cmds, "console": out.map(|o| o.len()).map_err(|e| e.to_string())}));
            }
            Err(e) => println!("{}", serde_json::json!({"error": e})),
        }
        return;
    }
    if let Some(i) = argv.iter().position(|a| a == "--wear" || a == "--unwear") {
        let mut st = GameState { cs2_dir: find_cs2(), ..Default::default() };
        scan_process(&mut st);
        let r = match (instance_of(&st), argv[i].as_str()) {
            (None, _) => Err("CS2 is not running from a Ludora test instance".to_string()),
            (Some(inst), "--unwear") => Ok(unwear(&inst)),
            (Some(inst), _) => wear_model(st.cs2_dir.as_deref().unwrap_or(Path::new(".")), &inst, argv.get(i + 1).map(|s| s.as_str()).unwrap_or(""), argv.get(i + 2).map(|s| s.as_str()).unwrap_or("")),
        };
        match r {
            Ok(cmds) => {
                let out = vconsole::run(vconsole::DEFAULT_PORT, &cmds, 2500);
                println!("{}", serde_json::json!({"commands": cmds, "console": out.map_err(|e| e.to_string())}));
            }
            Err(e) => println!("{}", serde_json::json!({"error": e})),
        }
        return;
    }
    if !std::env::args().any(|a| a == "--screenshot") {
        replace_older_copies();
    }
    let el = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let proxy = el.create_proxy();
    let shared = Arc::new(Mutex::new(GameState::default()));
    let (tx, rx) = channel();
    {
        let s = shared.clone();
        let p = proxy.clone();
        std::thread::spawn(move || worker(s, rx, p));
    }
    {
        let s = shared.clone();
        let t = tx.clone();
        std::thread::spawn(move || relay(s, t));
    }
    let capture_mode = std::env::args().any(|a| a == "--screenshot");
    let window_mode = !std::env::args().any(|a| a == "--ingame");
    if !capture_mode && window_mode {
        // only the external window uses a global INS; in-game mode lets CS2 receive INS
        hotkey_thread(proxy.clone());
    }
    let mut app = App {
        proxy,
        gfx: None,
        shared,
        tx,
        items: Vec::new(),
        sel: 1,
        hover: None,
        scroll: 0.0,
        mouse: (0.0, 0.0),
        visible: true,
        notice: String::new(),
        notice_t: Instant::now(),
        confirm: None,
        dist: 110,
        pitch: 12,
        yaw: 0,
        hotkey_ok: true,
        last_items: Instant::now(),
        capture: std::env::args().skip_while(|a| a != "--screenshot").nth(1).map(|p| (PathBuf::from(p), Instant::now())),
        ingame: std::env::args().any(|a| a == "--ingame"),
        game_open: false,
        last_game_draw: Instant::now(),
        skins: Vec::new(),
        weapon_idx: 0,
        skin_idx: 0,
        // unique per session: CS2 caches materials by name
        skin_serial: (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 100000) as u32 * 10,
    };
    if app.ingame {
        app.visible = false; // no external window: the menu lives inside the game
    }
    if app.capture.is_some() {
        app.visible = true;
    } else if std::env::args().any(|a| a == "--hidden") {
        app.visible = false; // start in the background; INS shows it
    }
    el.run_app(&mut app).expect("run");
}
