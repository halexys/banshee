//! Global shortcuts and the MSI scenario key (F7).
//!
//! Shortcuts are stored as GNOME custom keybindings (the same ones Settings → Keyboard shows),
//! so they work with Banshee closed and both places stay in sync. Each one runs
//! `banshee --<action>`, which hands the action to the running instance.
//!
//! The scenario key (F7 in multimedia mode) reaches the internal keyboard as scancode 0x91 =
//! KEY_PROG1, i.e. XF86Launch1, so it is one more GNOME custom keybinding. (msi_wmi also logs
//! "Unknown event received" for it, but it logs the same for every Fn key: volume, brightness…
//! so that message cannot tell them apart.)

use serde::Serialize;
use std::process::{Command, Stdio};

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

/// (id, label shown in GNOME Settings, CLI flag, default accelerator)
pub const ACTIONS: [(&str, &str, &str, &str); 9] = [
    ("cycle", "Banshee: siguiente perfil", "--cycle", "<Control><Alt>p"),
    ("silent", "Banshee: Silencioso", "--profile silent", "<Control><Alt>1"),
    ("balanced", "Banshee: Equilibrado", "--profile balanced", "<Control><Alt>2"),
    ("extreme", "Banshee: Extremo", "--profile extreme", "<Control><Alt>3"),
    ("superbatt", "Banshee: Super Batería", "--profile superbatt", "<Control><Alt>4"),
    ("boost", "Banshee: Fan Boost", "--boost", "<Control><Alt>b"),
    ("curve", "Banshee: curva propia", "--curve", "<Control><Alt>c"),
    ("panel", "Banshee: panel rápido", "--panel", "<Super>g"),
    ("open", "Banshee: abrir", "", ""),
];

fn path(id: &str) -> String {
    format!("{BASE}banshee-{id}/")
}

fn gs_get(schema: &str, key: &str) -> Option<String> {
    let o = Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn gs_set(schema: &str, key: &str, val: &str) -> Result<(), String> {
    let ok = Command::new("gsettings").args(["set", schema, key, val]).status().map(|s| s.success()).unwrap_or(false);
    if ok { Ok(()) } else { Err(format!("gsettings set {key}")) }
}

/// GVariant string literal ('...' with escapes).
fn gv(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn list() -> Vec<String> {
    gs_get(SCHEMA, "custom-keybindings")
        .map(|s| s.split('\'').skip(1).step_by(2).map(String::from).collect())
        .unwrap_or_default()
}

fn set_list(v: &[String]) -> Result<(), String> {
    let s = format!("[{}]", v.iter().map(|x| gv(x)).collect::<Vec<_>>().join(", "));
    gs_set(SCHEMA, "custom-keybindings", &s)
}

fn reloc(id: &str) -> String {
    format!("{SCHEMA}.custom-keybinding:{}", path(id))
}

#[derive(Serialize, Clone)]
pub struct Shortcut {
    pub id: &'static str,
    pub accel: String,
}

pub fn get_all() -> Vec<Shortcut> {
    let l = list();
    ACTIONS
        .iter()
        .map(|(id, ..)| {
            let accel = if l.contains(&path(id)) {
                gs_get(&reloc(id), "binding").map(|s| s.trim_matches('\'').to_string()).unwrap_or_default()
            } else {
                String::new()
            };
            Shortcut { id, accel }
        })
        .collect()
}

/// Sets (or with an empty `accel`, removes) the shortcut for action `id`.
pub fn set(id: &str, accel: &str) -> Result<(), String> {
    let (_, name, flag, _) = ACTIONS.iter().find(|a| a.0 == id).ok_or("unknown action")?;
    let p = path(id);
    let mut l = list();
    if accel.is_empty() {
        if l.contains(&p) {
            l.retain(|x| x != &p);
            set_list(&l)?;
        }
        return Ok(());
    }
    // the same keys on another Banshee action would fire both: take them over
    for (other, ..) in ACTIONS.iter().filter(|a| a.0 != id) {
        if l.contains(&path(other))
            && gs_get(&reloc(other), "binding").map(|s| s.trim_matches('\'') == accel).unwrap_or(false)
        {
            l.retain(|x| x != &path(other));
        }
    }
    write_binding(l, id, name, flag, accel)
}

fn write_binding(mut l: Vec<String>, id: &str, name: &str, flag: &str, accel: &str) -> Result<(), String> {
    let p = path(id);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = format!("{} {flag}", exe.display()).trim().to_string();
    gs_set(&reloc(id), "name", &gv(name))?;
    gs_set(&reloc(id), "command", &gv(&cmd))?;
    gs_set(&reloc(id), "binding", &gv(accel))?;
    if !l.contains(&p) {
        l.push(p);
    }
    set_list(&l)
}

/// MSI scenario key: (id, label, CLI flag, accelerator).
const SCENARIO: (&str, &str, &str, &str) = ("scenario", "Banshee: tecla de escenario (F7)", "--cycle", "XF86Launch1");

/// Turns the scenario key (cycle profile) on or off.
pub fn set_scenario(on: bool) -> Result<(), String> {
    let (id, name, flag, accel) = SCENARIO;
    let mut l = list();
    if gs_get(SCHEMA, "custom-keybindings").is_none() {
        return Ok(()); // not GNOME
    }
    if on {
        write_binding(l, id, name, flag, accel)
    } else if l.contains(&path(id)) {
        l.retain(|x| x != &path(id));
        set_list(&l)
    } else {
        Ok(())
    }
}

/// First run on GNOME: put the default shortcuts in place.
pub fn install_defaults() {
    if gs_get(SCHEMA, "custom-keybindings").is_none() {
        return; // not GNOME
    }
    for (id, _, _, accel) in ACTIONS {
        if !accel.is_empty() {
            let _ = set(id, accel);
        }
    }
}

/// Re-points existing shortcuts at this executable (after it moved or was renamed).
pub fn refresh_commands() {
    let l = list();
    let Ok(exe) = std::env::current_exe() else { return };
    for (id, _, flag, _) in ACTIONS.into_iter().chain([SCENARIO]) {
        if l.contains(&path(id)) {
            let cmd = format!("{} {flag}", exe.display()).trim().to_string();
            if gs_get(&reloc(id), "command").map(|c| c.trim_matches('\'') != cmd).unwrap_or(false) {
                let _ = gs_set(&reloc(id), "command", &gv(&cmd));
            }
        }
    }
}

pub fn open_gnome_settings() {
    let _ = Command::new("gnome-control-center").arg("keyboard").stdin(Stdio::null()).spawn();
}
