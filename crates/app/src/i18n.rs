//! The small things mdv remembers between runs: the interface language, the theme,
//! and the path a bare launch reopens.
//!
//! The frontend keeps its own dictionary (it owns far more strings); this module
//! only covers text Rust sends over IPC or puts into a window title. Two
//! dictionaries is a deliberate trade: sharing one resource file would need a
//! build step, and this project has none. Keep `web/app.js`'s I18N in sync.
//!
//! The current values are process-wide state rather than something threaded
//! through every call. There is exactly one window, so a global is honest here
//! and keeps `window_title` and friends readable.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::Mutex;

/// A concrete language to render in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh = 0,
    En = 1,
}

impl Lang {
    /// Code handed to the frontend.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
        }
    }

    fn from_u8(v: u8) -> Lang {
        if v == 0 {
            Lang::Zh
        } else {
            Lang::En
        }
    }
}

/// What the user chose. `Auto` follows the system locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LangPref {
    #[default]
    Auto,
    Zh,
    En,
}

impl LangPref {
    /// Auto -> 中文 -> English -> Auto, for the toolbar button.
    pub fn next(self) -> Self {
        match self {
            LangPref::Auto => LangPref::Zh,
            LangPref::Zh => LangPref::En,
            LangPref::En => LangPref::Auto,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            LangPref::Auto => "auto",
            LangPref::Zh => "zh",
            LangPref::En => "en",
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            LangPref::Auto => 0,
            LangPref::Zh => 1,
            LangPref::En => 2,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => LangPref::Zh,
            2 => LangPref::En,
            _ => LangPref::Auto,
        }
    }

    fn resolve(self) -> Lang {
        match self {
            LangPref::Zh => Lang::Zh,
            LangPref::En => Lang::En,
            LangPref::Auto => resolve_system(),
        }
    }
}

/// Explicit light/dark override, or follow the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    Auto,
    Light,
    Dark,
}

impl ThemePref {
    /// Auto -> light -> dark -> auto, for the toolbar button.
    pub fn next(self) -> Self {
        match self {
            ThemePref::Auto => ThemePref::Light,
            ThemePref::Light => ThemePref::Dark,
            ThemePref::Dark => ThemePref::Auto,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ThemePref::Auto => "auto",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            ThemePref::Auto => 0,
            ThemePref::Light => 1,
            ThemePref::Dark => 2,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => ThemePref::Light,
            2 => ThemePref::Dark,
            _ => ThemePref::Auto,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);
static PREF: AtomicU8 = AtomicU8::new(0);
/// Theme preference only. Which theme that resolves to is decided by the
/// frontend, the only place that can see `prefers-color-scheme`.
static THEME: AtomicU8 = AtomicU8::new(0);
/// Where the last launch pointed, so a bare `mdv` lands there again. A path rather
/// than a small integer, so it is a mutex instead of another atomic.
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Files opened recently, most recent first, for quick open's empty query.
static RECENT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Page zoom in percent: a reader's font size, remembered like the theme.
static ZOOM: AtomicUsize = AtomicUsize::new(100);
/// Whether long code lines wrap. Off by default: a reader of code wants the columns
/// the author typed, and Alt+Z is there for the lines longer than the window.
static WRAP: AtomicBool = AtomicBool::new(false);
/// The tabs that were open when the window last closed, so a bare `mdv` puts the
/// reading back the way it was.
static SESSION: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// How many recent files to keep: enough to cover a working session, few enough to
/// stay out of the way of the catalog.
const RECENT_LIMIT: usize = 8;

/// Zoom bounds in percent. Below 80 the article is unreadable, above 200 it is a
/// magnifying glass.
pub const MIN_ZOOM: usize = 80;
pub const MAX_ZOOM: usize = 200;

/// Map the system locale to one of our two languages. Anything not Chinese
/// falls back to English.
fn resolve_system() -> Lang {
    if let Ok(forced) = std::env::var("MDV_LANG") {
        match forced.to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh_cn" => return Lang::Zh,
            "en" | "en-us" | "en_us" => return Lang::En,
            _ => {}
        }
    }

    match sys_locale::get_locale() {
        Some(tag) if tag.to_ascii_lowercase().starts_with("zh") => Lang::Zh,
        _ => Lang::En,
    }
}

/// Read the saved preferences (a missing or broken config means "follow the
/// system" for both) and make the language live.
pub fn load() {
    let cfg = config_candidates()
        .iter()
        .find_map(|path| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str::<Config>(&text).ok())
        })
        .unwrap_or_default();

    apply_lang(cfg.lang);
    THEME.store(cfg.theme.as_u8(), Ordering::Relaxed);
    *last_slot() = cfg.last.map(PathBuf::from);
    *recent_slot() = cfg.recent.into_iter().map(PathBuf::from).collect();
    ZOOM.store(cfg.zoom.clamp(MIN_ZOOM, MAX_ZOOM), Ordering::Relaxed);
    WRAP.store(cfg.wrap, Ordering::Relaxed);
    *session_slot() = cfg.session.into_iter().map(PathBuf::from).collect();
}

/// Switch preference, persist it, return the language now in effect.
pub fn set_pref(pref: LangPref) -> Lang {
    apply_lang(pref);
    save();
    lang()
}

/// Remember the theme choice. `auto` is resolved in the frontend, so this only
/// stores what was asked for.
pub fn set_theme(pref: ThemePref) -> ThemePref {
    THEME.store(pref.as_u8(), Ordering::Relaxed);
    save();
    theme()
}

fn apply_lang(pref: LangPref) {
    PREF.store(pref.as_u8(), Ordering::Relaxed);
    LANG.store(pref.resolve() as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    Lang::from_u8(LANG.load(Ordering::Relaxed))
}

pub fn pref() -> LangPref {
    LangPref::from_u8(PREF.load(Ordering::Relaxed))
}

pub fn theme() -> ThemePref {
    ThemePref::from_u8(THEME.load(Ordering::Relaxed))
}

/// Where a bare `mdv` should open next: whatever the last launch was pointed at.
pub fn last_path() -> Option<PathBuf> {
    last_slot().clone()
}

/// Remember the path a bare launch reopens. `None` forgets it.
pub fn set_last_path(path: Option<&Path>) {
    {
        // Dropped before `save()`: it reads this state back, and the lock is not
        // reentrant.
        let mut slot = last_slot();
        *slot = path.map(Path::to_path_buf);
    }
    save();
}

/// The live slot, with a poisoned lock treated as "the other thread died holding a
/// path", which must not take the window down with it.
fn last_slot() -> std::sync::MutexGuard<'static, Option<PathBuf>> {
    LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Files opened recently, most recent first. Quick open shows these before the rest of
/// the catalog when nothing has been typed yet.
pub fn recent_paths() -> Vec<PathBuf> {
    recent_slot().clone()
}

/// Move a file to the front of the recent list and persist it.
pub fn remember_recent(path: &Path) {
    {
        // Dropped before `save()`: it reads this state back, and the lock is not
        // reentrant.
        let mut slot = recent_slot();
        slot.retain(|p| p != path);
        slot.insert(0, path.to_path_buf());
        slot.truncate(RECENT_LIMIT);
    }
    save();
}

fn recent_slot() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    RECENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The zoom a reader gets when nothing has been chosen yet.
fn default_zoom() -> usize {
    100
}

pub fn zoom() -> usize {
    ZOOM.load(Ordering::Relaxed)
}

/// The files that were open, in tab order.
pub fn session_paths() -> Vec<PathBuf> {
    session_slot().clone()
}

/// Record the open tabs. Written only when the list actually changed: every tab
/// switch would otherwise rewrite the config file.
pub fn set_session(paths: &[PathBuf]) {
    {
        let mut slot = session_slot();
        if *slot == paths {
            return;
        }
        *slot = paths.to_vec();
    }
    save();
}

fn session_slot() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    SESSION.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn wrap() -> bool {
    WRAP.load(Ordering::Relaxed)
}

pub fn set_wrap(on: bool) {
    WRAP.store(on, Ordering::Relaxed);
    save();
}

/// Persist a zoom level, clamped, so a broken config or a stray message cannot leave
/// the window unreadable.
pub fn set_zoom(level: usize) {
    ZOOM.store(level.clamp(MIN_ZOOM, MAX_ZOOM), Ordering::Relaxed);
    save();
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    lang: LangPref,
    #[serde(default)]
    theme: ThemePref,
    /// The target of the last launch, as text: a path that no longer parses is worth
    /// forgetting, not worth failing over. Missing from configs written before it
    /// existed, hence the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last: Option<String>,
    /// Files opened recently, most recent first, for quick open's empty query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    recent: Vec<String>,
    /// Page zoom in percent, missing from configs written before it existed too.
    #[serde(default = "default_zoom")]
    zoom: usize,
    /// Whether long code lines wrap; off unless it was turned on.
    #[serde(default)]
    wrap: bool,
    /// The tabs that were open, in order, for session restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    session: Vec<String>,
}

fn save() {
    let json = match serde_json::to_string_pretty(&Config {
        lang: pref(),
        theme: theme(),
        last: last_path().map(|p| p.display().to_string()),
        recent: recent_paths()
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        zoom: zoom(),
        wrap: wrap(),
        session: session_paths()
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
    }) {
        Ok(j) => j,
        Err(_) => return,
    };

    let mut last_error = String::from("no writable candidate");
    for path in config_candidates() {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    last_error = format!("{}: {e}", parent.display());
                    continue;
                }
            }
        }
        match std::fs::write(&path, &json) {
            Ok(()) => return,
            Err(e) => last_error = format!("{}: {e}", path.display()),
        }
    }

    eprintln!("could not persist the preferences ({last_error})");
}

/// One of the few strings Rust itself emits.
///
/// An unknown key comes back as the key, not as a blank or a placeholder: a gap then
/// shows on screen as `toast.something` and gets noticed, which is the same rule the
/// frontend dictionary follows. That is why the key is `'static` here -- the argument
/// is always a literal, and handing it back costs nothing.
pub fn t(key: &'static str) -> &'static str {
    match (lang(), key) {
        (Lang::Zh, "toast.copied") => "已复制引用，粘回给 agent 即可",
        (Lang::En, "toast.copied") => "Quote copied - paste it back into your agent",
        (Lang::Zh, "toast.pathCopied") => "已复制文件路径",
        (Lang::En, "toast.pathCopied") => "File path copied",
        (Lang::Zh, "toast.revealFailed") => "打不开所在目录",
        (Lang::En, "toast.revealFailed") => "Could not open the containing folder",
        (Lang::Zh, "toast.saved") => "已保存",
        (Lang::En, "toast.saved") => "Saved",
        (Lang::Zh, "toast.saveFailed") => "保存失败",
        (Lang::En, "toast.saveFailed") => "Could not save the draft",
        (Lang::Zh, "toast.nameInvalid") => "文件名不能为空，也不能带路径分隔符",
        (Lang::En, "toast.nameInvalid") => "A file name cannot be empty or contain a path separator",
        (Lang::Zh, "toast.newFileFailed") => "新建文件失败",
        (Lang::En, "toast.newFileFailed") => "Could not create the file",
        (Lang::Zh, "toast.refMissing") => "找不到这个引用指向的文件",
        (Lang::En, "toast.refMissing") => "That reference points at a file that is not here",
        (Lang::Zh, "toast.editOnlyMarkdown") => "只有 Markdown 文档能这样改",
        (Lang::En, "toast.editOnlyMarkdown") => "Only Markdown documents can be edited here",
        (Lang::Zh, "toast.copyFailed") => "复制失败（剪贴板不可用）",
        (Lang::En, "toast.copyFailed") => "Copy failed (clipboard unavailable)",
        (Lang::Zh, "toast.mermaidFailed") => "图表渲染器解压失败",
        (Lang::En, "toast.mermaidFailed") => "Could not decompress the diagram renderer",
        (Lang::Zh, "toast.noClosedTab") => "没有可恢复的标签了",
        (Lang::En, "toast.noClosedTab") => "No closed tab left to restore",
        (Lang::Zh, "title.untitled") => "未命名",
        (Lang::En, "title.untitled") => "untitled",
        (Lang::Zh, "diff.title") => "代码改动",
        (Lang::En, "diff.title") => "Changes",
        (Lang::Zh, "diff.staged") => "已暂存的改动",
        (Lang::En, "diff.staged") => "staged changes",
        (Lang::Zh, "diff.workingTree") => "工作区改动",
        (Lang::En, "diff.workingTree") => "working tree",
        (Lang::Zh, "theme.auto") => "外观：自动",
        (Lang::En, "theme.auto") => "Appearance: auto",
        (Lang::Zh, "theme.light") => "外观：浅色",
        (Lang::En, "theme.light") => "Appearance: light",
        (Lang::Zh, "theme.dark") => "外观：深色",
        (Lang::En, "theme.dark") => "Appearance: dark",
        (Lang::Zh, "theme.hint") => "点击切换",
        (Lang::En, "theme.hint") => "click to switch",
        _ => key,
    }
}

/// Where the preference may live, in priority order.
///
/// Local app data is the normal home; next to the executable supports a portable
/// install; the working directory is the last resort for restricted accounts and
/// sandboxes, where the first two can be unwritable.
fn config_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();

    if let Ok(appdata) = std::env::var("LOCALAPPDATA") {
        if !appdata.is_empty() {
            out.push(PathBuf::from(appdata).join("mdv").join("config.json"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("mdv-config.json"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(".mdv-config.json"));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The language is process-wide, so tests that change it must serialize.
    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn preference_cycles_through_three_states() {
        assert_eq!(LangPref::Auto.next(), LangPref::Zh);
        assert_eq!(LangPref::Zh.next(), LangPref::En);
        assert_eq!(LangPref::En.next(), LangPref::Auto);
    }

    #[test]
    fn explicit_preference_wins_and_is_restorable() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        assert_eq!(set_pref(LangPref::En), Lang::En);
        assert_eq!(lang(), Lang::En);
        assert_eq!(pref(), LangPref::En);

        assert_eq!(set_pref(LangPref::Zh), Lang::Zh);
        assert_eq!(lang(), Lang::Zh);

        // Restore Auto so other tests and the user's config are not left skewed.
        set_pref(LangPref::Auto);
    }

    #[test]
    fn strings_differ_between_languages() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        set_pref(LangPref::Zh);
        let zh = t("toast.copied");
        set_pref(LangPref::En);
        let en = t("toast.copied");

        assert_ne!(zh, en);
        assert!(en.contains("copied"));
        set_pref(LangPref::Auto);
    }

    #[test]
    fn every_key_is_translated_in_both_languages() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let keys = [
            "toast.copied",
            "toast.copyFailed",
            "toast.pathCopied",
            "toast.revealFailed",
            "toast.saved",
            "toast.saveFailed",
            "toast.nameInvalid",
            "toast.newFileFailed",
        "toast.refMissing",
            "toast.editOnlyMarkdown",
            "toast.mermaidFailed",
            "toast.noClosedTab",
            "title.untitled",
        ];
        for key in keys {
            for pref in [LangPref::Zh, LangPref::En] {
                set_pref(pref);
                assert_ne!(t(key), key, "{key} is missing for {pref:?}");
            }
        }
        set_pref(LangPref::Auto);
    }

    #[test]
    fn unknown_key_is_flagged() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_pref(LangPref::En);
        assert_eq!(t("nope.nothing"), "nope.nothing", "the key is the visible gap");
        set_pref(LangPref::Auto);
    }

    #[test]
    fn theme_preference_cycles_through_three_states() {
        assert_eq!(ThemePref::Auto.next(), ThemePref::Light);
        assert_eq!(ThemePref::Light.next(), ThemePref::Dark);
        assert_eq!(ThemePref::Dark.next(), ThemePref::Auto);
    }

    #[test]
    fn theme_is_independent_of_language() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        set_pref(LangPref::En);
        set_theme(ThemePref::Dark);
        assert_eq!(theme(), ThemePref::Dark);
        assert_eq!(lang(), Lang::En, "changing the theme must not move the language");

        set_theme(ThemePref::Auto);
        set_pref(LangPref::Auto);
    }

    #[test]
    fn config_reads_both_fields_and_defaults_what_is_missing() {
        let c: Config = serde_json::from_str(r#"{"lang":"en","theme":"dark"}"#).unwrap();
        assert_eq!((c.lang, c.theme), (LangPref::En, ThemePref::Dark));

        // A config written before themes existed must still load.
        let c: Config = serde_json::from_str(r#"{"lang":"zh"}"#).unwrap();
        assert_eq!(c.theme, ThemePref::Auto);
    }

    #[test]
    fn the_last_path_is_remembered_next_to_the_language_and_theme() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        set_pref(LangPref::Zh);
        set_theme(ThemePref::Dark);
        set_last_path(Some(Path::new(r"C:\r\audit.md")));

        assert_eq!(last_path(), Some(PathBuf::from(r"C:\r\audit.md")));
        assert_eq!(lang(), Lang::Zh, "remembering a path must not move the language");
        assert_eq!(theme(), ThemePref::Dark, "nor the theme");

        set_last_path(None);
        assert_eq!(last_path(), None, "a forgotten path stays forgotten");

        set_theme(ThemePref::Auto);
        set_pref(LangPref::Auto);
    }

    #[test]
    fn recents_are_newest_first_deduped_and_bounded() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());

        for i in 0..RECENT_LIMIT + 3 {
            remember_recent(Path::new(&format!(r"C:\r\{i}.md")));
        }
        let recent = recent_paths();
        assert_eq!(recent.len(), RECENT_LIMIT, "the list is capped");
        assert_eq!(
            recent[0],
            PathBuf::from(format!(r"C:\r\{}.md", RECENT_LIMIT + 2)),
            "the newest open is first"
        );

        // Reopening an old file moves it up instead of duplicating it
        let again = format!(r"C:\r\{}.md", RECENT_LIMIT + 1);
        remember_recent(Path::new(&again));
        let recent = recent_paths();
        assert_eq!(recent[0], PathBuf::from(&again));
        assert_eq!(
            recent.iter().filter(|p| **p == PathBuf::from(&again)).count(),
            1
        );
    }

    #[test]
    fn config_carries_the_last_path_and_tolerates_one_from_an_older_version() {
        let c: Config = serde_json::from_str(r#"{"lang":"zh","last":"C:\\r\\a.md"}"#).unwrap();
        assert_eq!(c.last.as_deref(), Some(r"C:\r\a.md"));

        // A config written before the field existed must still load.
        let c: Config = serde_json::from_str(r#"{"lang":"en","theme":"dark"}"#).unwrap();
        assert_eq!(c.last, None);
    }

    #[test]
    fn config_roundtrips_and_defaults_to_auto() {
        let c: Config = serde_json::from_str(r#"{"lang":"en"}"#).unwrap();
        assert_eq!(c.lang, LangPref::En);

        let c: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(c.lang, LangPref::Auto);

        let bad = serde_json::from_str::<Config>(r#"{"lang":"klingon"}"#);
        assert!(bad.is_err(), "an unknown language must not be silently accepted");
    }

    #[test]
    fn codes_match_the_frontend() {
        assert_eq!(Lang::Zh.code(), "zh");
        assert_eq!(Lang::En.code(), "en");
        assert_eq!(LangPref::Auto.code(), "auto");
    }
}
