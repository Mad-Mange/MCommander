//! Persistent settings (`%APPDATA%\MCommander\mcommander.ini`) and the
//! one-time import of an existing Total Commander configuration.

use crate::ini::Ini;
use crate::vfs::{SortColumn, SortSpec};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickSearchMode {
    CtrlAlt = 0,
    Alt = 1,
    Letters = 2,
    LettersDialog = 3,
    Disabled = 4,
}

impl QuickSearchMode {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Self::Alt,
            2 => Self::Letters,
            3 => Self::LettersDialog,
            4 => Self::Disabled,
            _ => Self::CtrlAlt,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAlt => "Ctrl+Alt+Letters",
            Self::Alt => "Alt+Letters",
            Self::Letters => "Letter only",
            Self::LettersDialog => "Letters, with search dialog",
            Self::Disabled => "Disabled",
        }
    }

    pub const ALL: [QuickSearchMode; 5] =
        [Self::CtrlAlt, Self::Alt, Self::Letters, Self::LettersDialog, Self::Disabled];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Full,
    Brief,
    Thumbs,
}

#[derive(Clone, Debug)]
pub struct PanelConfig {
    pub tabs: Vec<String>,
    pub locked_tabs: std::collections::HashMap<usize, String>,
    pub active_tab: usize,
    pub sort: SortSpec,
    pub view: ViewMode,
}

impl PanelConfig {
    fn new(path: String) -> Self {
        PanelConfig { tabs: vec![path], locked_tabs: Default::default(), active_tab: 0, sort: SortSpec::default(), view: ViewMode::Full }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HotlistEntry {
    pub name: String,
    /// Target directory; empty for a separator line.
    pub path: String,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub file: PathBuf,
    pub theme: ThemeMode,
    pub quick_search: QuickSearchMode,
    /// Quick search hides non-matching names (TC's QuickSearchAutoFilter, Ctrl+S).
    pub filter_while_searching: bool,
    /// Quick search text must match the start of names (TC's QuickSearchMatchBeginning).
    pub quick_search_beginning: bool,
    /// A typed dot must follow the text directly instead of meaning `*.`
    /// (TC's QuickSearchExactMatch).
    pub quick_search_exact_end: bool,
    /// Accept quick search text that matches nothing (TC's QuickSearchAllowNoMatch).
    pub quick_search_allow_no_match: bool,
    pub show_hidden: bool,
    pub show_system: bool,
    pub dir_brackets: bool,
    pub use_recycle_bin: bool,
    pub confirm_delete: bool,
    pub space_calculates_dirs: bool,
    pub num_plus_selects_dirs: bool,
    /// Total Commander's mouse mode: the right button selects files and
    /// holding it opens the context menu (false = Explorer style).
    pub right_button_select: bool,
    /// How long the right button must be held for the context menu (ms).
    pub popup_delay_ms: u32,
    pub editor: String,
    pub terminal: String,
    pub font_family: String,
    pub font_size: f32,
    pub show_toolbar: bool,
    pub show_drive_buttons: bool,
    pub show_middle_bar: bool,
    pub show_cmdline: bool,
    pub show_fkeys: bool,
    pub show_status: bool,
    /// Widths of the Ext, Size, Date and Attr columns; Name takes the rest.
    pub columns: [f32; 4],
    /// Left panel share of the width (0..1).
    pub divider: f32,
    /// Separate folder trees: 0 none, 1 one for the active panel, 2 one per panel.
    pub separate_tree: u8,
    /// Width of a separate tree (points).
    pub tree_width: f32,
    /// The panel follows the cursor of a separate tree (after a short rest).
    pub tree_follows_cursor: bool,
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub left: PanelConfig,
    pub right: PanelConfig,
    pub active_right: bool,
    pub hotlist: Vec<HotlistEntry>,
    pub cmd_history: Vec<String>,
    pub select_history: Vec<String>,
    pub search_history: Vec<String>,
    pub search_presets: Vec<crate::search::Preset>,
    pub imported_from: Option<String>,
    /// Saved FTP/SFTP connections.
    pub sites: Vec<crate::remote::sites::Site>,
    /// URLs typed into "new connection".
    pub ftp_history: Vec<String>,
}

pub const MAX_HISTORY: usize = 30;

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into());
        Config {
            file: default_config_path(),
            theme: ThemeMode::System,
            quick_search: QuickSearchMode::CtrlAlt,
            filter_while_searching: false,
            quick_search_beginning: true,
            quick_search_exact_end: false,
            quick_search_allow_no_match: false,
            show_hidden: false,
            show_system: false,
            dir_brackets: true,
            use_recycle_bin: true,
            confirm_delete: true,
            space_calculates_dirs: true,
            num_plus_selects_dirs: true,
            right_button_select: true,
            popup_delay_ms: 500,
            editor: "notepad.exe".into(),
            terminal: "cmd.exe".into(),
            font_family: crate::fonts::DEFAULT_UI_FONT.into(),
            font_size: 12.0,
            show_toolbar: true,
            show_drive_buttons: true,
            show_middle_bar: true,
            show_cmdline: true,
            show_fkeys: true,
            show_status: true,
            columns: [100.0, 82.0, 108.0, 40.0],
            divider: 0.5,
            separate_tree: 0,
            tree_width: 160.0,
            tree_follows_cursor: true,
            window: None,
            maximized: false,
            left: PanelConfig::new(format!("{home}\\")),
            right: PanelConfig::new("C:\\".into()),
            active_right: false,
            hotlist: Vec::new(),
            cmd_history: Vec::new(),
            select_history: vec!["*.*".into()],
            search_history: Vec::new(),
            search_presets: Vec::new(),
            imported_from: None,
            sites: Vec::new(),
            ftp_history: Vec::new(),
        }
    }
}

pub fn default_config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("MCommander").join("mcommander.ini")
}

/// Location of Total Commander's main ini file, if one exists.
pub fn find_tc_ini() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("COMMANDER_INI") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        candidates.push(PathBuf::from(a).join("GHISLER").join("wincmd.ini"));
    }
    for dir in [r"C:\Program Files\totalcmd", r"C:\totalcmd", r"C:\Program Files (x86)\totalcmd"] {
        candidates.push(Path::new(dir).join("wincmd.ini"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn sort_to_ini(s: SortSpec) -> String {
    format!("{},{}", s.column.index(), s.reverse as i32)
}

fn sort_from_ini(v: &str) -> SortSpec {
    let mut it = v.split(',');
    let col = it.next().and_then(|c| c.trim().parse().ok()).unwrap_or(0);
    let rev = it.next().map(|r| r.trim() == "1").unwrap_or(false);
    SortSpec { column: SortColumn::from_index(col), reverse: rev }
}

impl Config {
    /// Loads the configuration from `file`, importing Total Commander
    /// settings when the file does not exist yet.
    pub fn load(file: PathBuf) -> Config {
        if let Ok(ini) = Ini::load(&file) {
            let mut c = Config::from_ini(&ini);
            c.file = file;
            c.repair_tc_search_history(windows::Win32::Globalization::CP_ACP);
            return c;
        }
        let mut c = Config { file, ..Config::default() };
        if let Some(tc) = find_tc_ini() {
            if let Ok(ini) = Ini::load_tc(&tc) {
                c.import_tc(&ini);
                c.imported_from = Some(tc.to_string_lossy().into_owned());
            }
        }
        if let Some(ftp) = crate::remote::sites::find_tc_ftp_ini().and_then(|p| Ini::load(&p).ok()) {
            c.sites = crate::remote::sites::import_tc(&ftp);
        }
        c
    }

    fn from_ini(ini: &Ini) -> Config {
        let d = Config::default();
        let b = |k: &str, def: bool| ini.get_bool("Configuration", k, def);
        let s = |k: &str, def: &str| ini.get_or("Configuration", k, def).to_string();
        let theme = match ini.get_or("Configuration", "Theme", "system") {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        };
        let panel = |sec: &str, def: &PanelConfig| -> PanelConfig {
            let mut tabs = Vec::new();
            for i in 0..64 {
                match ini.get(sec, &format!("tab{i}")) {
                    Some(p) => tabs.push(p.to_string()),
                    None => break,
                }
            }
            if tabs.is_empty() {
                tabs = def.tabs.clone();
            }
            let active_tab = (ini.get_i64(sec, "activetab").unwrap_or(0).max(0) as usize).min(tabs.len() - 1);
            PanelConfig {
                locked_tabs: (0..tabs.len()).filter_map(|i| ini.get(sec, &format!("locked{i}")).map(|name| (i, name.to_owned()))).collect(),
                tabs,
                active_tab,
                sort: ini.get(sec, "sort").map(sort_from_ini).unwrap_or_default(),
                view: match ini.get_or(sec, "view", "full") {
                    "brief" => ViewMode::Brief,
                    "thumbs" => ViewMode::Thumbs,
                    _ => ViewMode::Full,
                },
            }
        };
        let list = |sec: &str| -> Vec<String> {
            ini.section(sec).map(|s| s.entries.iter().map(|(_, v)| v.clone()).collect()).unwrap_or_default()
        };
        let mut hotlist = Vec::new();
        if let Some(sec) = ini.section("Hotlist") {
            for i in 1..1000 {
                let (Some(n), Some(p)) = (sec.get(&format!("name{i}")), sec.get(&format!("path{i}"))) else { break };
                hotlist.push(HotlistEntry { name: n.to_string(), path: p.to_string() });
            }
        }
        let columns = ini
            .get("Layout", "columns")
            .map(|v| {
                let mut c = d.columns;
                for (i, w) in v.split(',').take(4).enumerate() {
                    if let Ok(w) = w.trim().parse::<f32>() {
                        c[i] = w.clamp(20.0, 600.0);
                    }
                }
                c
            })
            .unwrap_or(d.columns);
        let window = ini.get("Layout", "window").and_then(|v| {
            let mut fields = v.split(',');
            let mut window = [0.0_f32; 4];
            for value in &mut window {
                *value = fields.next()?.trim().parse().ok()?;
            }
            let [_, _, width, height] = window;
            (fields.next().is_none() && window.iter().all(|n| n.is_finite()) && width > 200.0 && height > 150.0)
                .then_some(window)
        });
        Config {
            file: d.file.clone(),
            theme,
            quick_search: QuickSearchMode::from_i64(ini.get_i64("Configuration", "QuickSearch").unwrap_or(0)),
            show_hidden: b("ShowHidden", d.show_hidden),
            // Older MCommander versions used ShowHidden for both attributes.
            show_system: b("ShowSystem", b("ShowHidden", d.show_system)),
            dir_brackets: b("DirBrackets", d.dir_brackets),
            filter_while_searching: b("FilterWhileSearching", d.filter_while_searching),
            quick_search_beginning: b("QuickSearchMatchBeginning", d.quick_search_beginning),
            quick_search_exact_end: b("QuickSearchExactMatch", d.quick_search_exact_end),
            quick_search_allow_no_match: b("QuickSearchAllowNoMatch", d.quick_search_allow_no_match),
            use_recycle_bin: b("UseRecycleBin", d.use_recycle_bin),
            confirm_delete: b("ConfirmDelete", d.confirm_delete),
            space_calculates_dirs: b("SpaceCalculatesDirs", d.space_calculates_dirs),
            num_plus_selects_dirs: b("NumPlusSelectsDirs", d.num_plus_selects_dirs),
            right_button_select: b("RightButtonSelect", d.right_button_select),
            popup_delay_ms: ini.get_i64("Configuration", "PopupDelay").map_or(d.popup_delay_ms, |v| v.clamp(100, 3000) as u32),
            editor: s("Editor", &d.editor),
            terminal: s("Terminal", &d.terminal),
            font_family: ini.get("Configuration", "FontFamily").filter(|name| !name.is_empty()).unwrap_or(&d.font_family).to_string(),
            font_size: ini
                .get("Configuration", "FontSize")
                .and_then(|v| v.parse().ok())
                .unwrap_or(d.font_size)
                .clamp(9.0, 24.0),
            show_toolbar: b("ShowToolbar", true),
            show_drive_buttons: b("ShowDriveButtons", true),
            show_middle_bar: b("ShowMiddleBar", true),
            show_cmdline: b("ShowCmdLine", true),
            show_fkeys: b("ShowFKeys", true),
            show_status: b("ShowStatus", true),
            columns,
            divider: ini
                .get("Layout", "divider")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.5f32)
                .clamp(0.1, 0.9),
            separate_tree: ini.get_i64("Layout", "SeparateTree").map_or(d.separate_tree, |v| v.clamp(0, 2) as u8),
            tree_width: ini
                .get("Layout", "SeparateTreeWidth")
                .and_then(|v| v.parse().ok())
                .unwrap_or(d.tree_width)
                .clamp(60.0, 800.0),
            tree_follows_cursor: b("TreeFollowsCursor", d.tree_follows_cursor),
            window,
            maximized: ini.get_bool("Layout", "maximized", false),
            left: panel("Left", &d.left),
            right: panel("Right", &d.right),
            active_right: ini.get_bool("Layout", "activeright", false),
            hotlist,
            cmd_history: list("CmdHistory"),
            select_history: {
                let l = list("SelectHistory");
                if l.is_empty() { d.select_history.clone() } else { l }
            },
            search_history: list("SearchHistory"),
            search_presets: crate::search::Preset::read(ini),
            imported_from: ini.get("Configuration", "ImportedFrom").map(str::to_string),
            sites: crate::remote::sites::from_ini(ini),
            ftp_history: list("FtpHistory"),
        }
    }

    pub fn to_ini(&self) -> Ini {
        let mut ini = Ini::default();
        let c = "Configuration";
        ini.set(c, "Theme", match self.theme {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
            ThemeMode::System => "system",
        });
        ini.set(c, "QuickSearch", self.quick_search as i32);
        let flags = [
            ("ShowHidden", self.show_hidden),
            ("ShowSystem", self.show_system),
            ("DirBrackets", self.dir_brackets),
            ("FilterWhileSearching", self.filter_while_searching),
            ("QuickSearchMatchBeginning", self.quick_search_beginning),
            ("QuickSearchExactMatch", self.quick_search_exact_end),
            ("QuickSearchAllowNoMatch", self.quick_search_allow_no_match),
            ("UseRecycleBin", self.use_recycle_bin),
            ("ConfirmDelete", self.confirm_delete),
            ("SpaceCalculatesDirs", self.space_calculates_dirs),
            ("NumPlusSelectsDirs", self.num_plus_selects_dirs),
            ("RightButtonSelect", self.right_button_select),
            ("ShowToolbar", self.show_toolbar),
            ("ShowDriveButtons", self.show_drive_buttons),
            ("ShowMiddleBar", self.show_middle_bar),
            ("ShowCmdLine", self.show_cmdline),
            ("ShowFKeys", self.show_fkeys),
            ("ShowStatus", self.show_status),
            ("TreeFollowsCursor", self.tree_follows_cursor),
        ];
        for (k, v) in flags {
            ini.set(c, k, v as i32);
        }
        ini.set(c, "PopupDelay", self.popup_delay_ms);
        ini.set(c, "Editor", &self.editor);
        ini.set(c, "Terminal", &self.terminal);
        ini.set(c, "FontFamily", &self.font_family);
        ini.set(c, "FontSize", self.font_size);
        if let Some(src) = &self.imported_from {
            ini.set(c, "ImportedFrom", src);
        }
        let l = "Layout";
        ini.set(l, "columns", self.columns.iter().map(|w| format!("{w:.0}")).collect::<Vec<_>>().join(","));
        ini.set(l, "divider", format!("{:.4}", self.divider));
        ini.set(l, "SeparateTree", self.separate_tree);
        ini.set(l, "SeparateTreeWidth", format!("{:.0}", self.tree_width));
        if let Some(w) = self.window {
            ini.set(l, "window", format!("{:.0},{:.0},{:.0},{:.0}", w[0], w[1], w[2], w[3]));
        }
        ini.set(l, "maximized", self.maximized as i32);
        ini.set(l, "activeright", self.active_right as i32);
        for (sec, p) in [("Left", &self.left), ("Right", &self.right)] {
            for (i, t) in p.tabs.iter().enumerate() {
                ini.set(sec, &format!("tab{i}"), t);
                if let Some(name) = p.locked_tabs.get(&i) {
                    ini.set(sec, &format!("locked{i}"), name);
                }
            }
            ini.set(sec, "activetab", p.active_tab);
            ini.set(sec, "sort", sort_to_ini(p.sort));
            ini.set(sec, "view", match p.view {
                ViewMode::Brief => "brief",
                ViewMode::Thumbs => "thumbs",
                ViewMode::Full => "full",
            });
        }
        for (i, h) in self.hotlist.iter().enumerate() {
            ini.set("Hotlist", &format!("name{}", i + 1), &h.name);
            ini.set("Hotlist", &format!("path{}", i + 1), &h.path);
        }
        for (sec, list) in [
            ("CmdHistory", &self.cmd_history),
            ("SelectHistory", &self.select_history),
            ("SearchHistory", &self.search_history),
            ("FtpHistory", &self.ftp_history),
        ] {
            for (i, v) in list.iter().take(MAX_HISTORY).enumerate() {
                ini.set(sec, &i.to_string(), v);
            }
        }
        for (i, preset) in self.search_presets.iter().enumerate() {
            preset.write(&mut ini, i);
        }
        crate::remote::sites::to_ini(&mut ini, &self.sites);
        ini
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.to_ini().save(&self.file)
    }

    /// Repairs only queries that match the old decoding of the original import.
    fn repair_tc_search_history(&mut self, code_page: u32) {
        let Some(source) = &self.imported_from else { return };
        if self.search_history.iter().all(|query| query.is_ascii()) {
            return;
        }
        let Ok(bytes) = std::fs::read(source) else { return };
        let legacy = crate::ini::decode_text(&bytes);
        let corrected = crate::ini::decode_tc_text(&bytes, code_page);
        if legacy == corrected {
            return;
        }
        let legacy = Ini::parse(&legacy);
        let corrected = Ini::parse(&corrected);
        let (Some(legacy), Some(corrected)) = (legacy.section("SearchName"), corrected.section("SearchName")) else { return };
        for query in &mut self.search_history {
            if corrected.entries.iter().any(|(_, value)| value == query) {
                continue;
            }
            if let Some((key, _)) = legacy.entries.iter().find(|(_, value)| value == query)
                && let Some(value) = corrected.get(key)
                && value != query
            {
                *query = value.to_owned();
            }
        }
    }

    /// Imports the parts of a `wincmd.ini` that map onto MCommander settings.
    pub fn import_tc(&mut self, ini: &Ini) {
        let cfg = "Configuration";
        if let Some(v) = ini.get_i64(cfg, "AltSearch") {
            self.quick_search = QuickSearchMode::from_i64(v);
        }
        // 1 and 2 turn the filter on (2 without saving the state; -1 is off).
        if let Some(v) = ini.get_i64(cfg, "QuickSearchAutoFilter") {
            self.filter_while_searching = v == 1 || v == 2;
        }
        if let Some(v) = ini.get_i64(cfg, "QuickSearchMatchBeginning") {
            self.quick_search_beginning = v != 0;
        }
        if let Some(v) = ini.get_i64(cfg, "QuickSearchExactMatch") {
            self.quick_search_exact_end = v != 0;
        }
        if let Some(v) = ini.get_i64(cfg, "QuickSearchAllowNoMatch") {
            self.quick_search_allow_no_match = v != 0;
        }
        if let Some(v) = ini.get_i64(cfg, "DarkMode") {
            self.theme = match v {
                0 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
        }
        if let Some(v) = ini.get_i64(cfg, "ShowHiddenSystem") {
            self.show_hidden = matches!(v, 1 | 2);
            self.show_system = matches!(v, 1 | 3);
        }
        if let Some(v) = ini.get_i64(cfg, "DirBrackets") {
            self.dir_brackets = v & 1 == 1;
        }
        if let Some(v) = ini.get_i64(cfg, "MarkDirectories") {
            self.num_plus_selects_dirs = v != 0;
        }
        // TC's default is the right button; the key is only written when changed.
        self.right_button_select = ini.get_i64(cfg, "UseRightButton").is_none_or(|v| v != 0);
        if let Some(v) = ini.get_i64(cfg, "PopupDelay") {
            self.popup_delay_ms = v.clamp(100, 3000) as u32;
        }
        if let Some(v) = ini.get_i64(cfg, "SeparateTree") {
            self.separate_tree = v.clamp(0, 2) as u8;
        }
        if let Some(v) = ini.get_i64(cfg, "SeparateTreeWidth") {
            self.tree_width = (v as f32).clamp(60.0, 800.0);
        }
        for (sec, tabs_sec, target) in [("left", "lefttabs", &mut self.left), ("right", "righttabs", &mut self.right)] {
            let mut tabs = Vec::new();
            for i in 0..64 {
                match ini.get(tabs_sec, &format!("{i}_path")) {
                    Some(p) => tabs.push(p.to_string()),
                    None => break,
                }
            }
            let active_path = ini.get(sec, "path").map(str::to_string);
            let active = ini.get_i64(tabs_sec, "activetab").unwrap_or(0).max(0) as usize;
            if let Some(p) = active_path {
                // The active tab's path lives in [left]/[right], not in the tabs section.
                if tabs.is_empty() {
                    tabs.push(p);
                } else if active < tabs.len() {
                    tabs[active] = p;
                } else {
                    tabs.push(p);
                }
            }
            if !tabs.is_empty() {
                target.active_tab = active.min(tabs.len() - 1);
                target.tabs = tabs;
                target.locked_tabs.clear();
            }
            let col = match ini.get_i64(sec, "sortorder").unwrap_or(0) {
                1 => SortColumn::Ext,
                2 => SortColumn::Size,
                3 => SortColumn::Date,
                4 => SortColumn::Unsorted,
                _ => SortColumn::Name,
            };
            target.sort = SortSpec { column: col, reverse: ini.get_bool(sec, "negative Sortorder", false) };
        }
        if let Some(menu) = ini.section("DirMenu") {
            let mut list = Vec::new();
            for i in 1..1000 {
                let Some(name) = menu.get(&format!("menu{i}")) else { break };
                let cmd = menu.get(&format!("cmd{i}")).unwrap_or("");
                if name == "-" {
                    list.push(HotlistEntry { name: "-".into(), path: String::new() });
                } else if let Some(path) = cmd.strip_prefix("cd ").or_else(|| cmd.strip_prefix("CD ")) {
                    list.push(HotlistEntry { name: name.to_string(), path: path.trim().to_string() });
                }
            }
            if !list.is_empty() {
                self.hotlist = list;
            }
        }
        if let Some(h) = ini.section("Command line history") {
            self.cmd_history = h.entries.iter().map(|(_, v)| v.clone()).take(MAX_HISTORY).collect();
        }
        if let Some(h) = ini.section("SearchName") {
            let list: Vec<String> = h.entries.iter().map(|(_, v)| v.clone()).filter(|v| !v.is_empty()).collect();
            if !list.is_empty() {
                self.search_history = list;
            }
        }
    }

    pub fn push_history(list: &mut Vec<String>, value: &str) {
        if value.trim().is_empty() {
            return;
        }
        list.retain(|v| v != value);
        list.insert(0, value.to_string());
        list.truncate(MAX_HISTORY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TC_INI: &str = r"[Configuration]
AltSearch=2
QuickSearchAutoFilter=2
QuickSearchMatchBeginning=0
QuickSearchExactMatch=1
DarkMode=0
ShowHiddenSystem=2
DirBrackets=1
[DirMenu]
menu1=Downloads
cmd1=cd c:\Users\me\Downloads
menu2=-
menu3=Games
cmd3=cd D:\Games
[left]
path=d:\Work\Website\
sortorder=3
negative Sortorder=1
[right]
path=c:\Users\me\Downloads\
[Command line history]
0=code .
1=cmd
";

    #[test]
    fn file_visibility_migrates_legacy_ini_and_round_trips_both_options() {
        let legacy = Config::from_ini(&Ini::parse("[Configuration]\nShowHidden=1\n"));
        assert!(legacy.show_hidden && legacy.show_system);
        for (value, hidden, system) in [(0, false, false), (1, true, true), (2, true, false), (3, false, true)] {
            let mut cfg = legacy.clone();
            cfg.import_tc(&Ini::parse(&format!("[Configuration]\nShowHiddenSystem={value}\n")));
            let saved = Config::from_ini(&cfg.to_ini());
            assert_eq!((saved.show_hidden, saved.show_system), (hidden, system));
        }
    }

    #[test]
    fn imports_total_commander_settings() {
        let mut c = Config::default();
        c.import_tc(&Ini::parse(TC_INI));
        assert_eq!(c.quick_search, QuickSearchMode::Letters);
        assert!(c.filter_while_searching && !c.quick_search_beginning && c.quick_search_exact_end);
        assert_eq!(c.theme, ThemeMode::Light);
        assert!(c.show_hidden);
        assert_eq!(c.left.tabs, vec![r"d:\Work\Website\".to_string()]);
        assert_eq!(c.left.sort, SortSpec { column: SortColumn::Date, reverse: true });
        assert_eq!(c.right.tabs[0], r"c:\Users\me\Downloads\");
        assert_eq!(c.hotlist.len(), 3);
        assert_eq!(c.hotlist[0], HotlistEntry { name: "Downloads".into(), path: r"c:\Users\me\Downloads".into() });
        assert_eq!(c.hotlist[1].path, "");
        assert_eq!(c.cmd_history, vec!["code .".to_string(), "cmd".to_string()]);
        // TC's default mouse mode: the right button selects.
        assert!(c.right_button_select);
        c.import_tc(&Ini::parse("[Configuration]
UseRightButton=0
PopupDelay=800
"));
        assert!(!c.right_button_select);
        assert_eq!(c.popup_delay_ms, 800);
    }

    #[test]
    fn imported_cyrillic_search_history_is_restored_without_replacing_local_queries() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("wincmd.ini");
        let (ansi, _, errors) = encoding_rs::WINDOWS_1251.encode("[SearchName]\r\n0=Passengers\r\n1=Пассажиры\r\n2=Я легенда\r\n");
        assert!(!errors);
        std::fs::write(&source, &ansi).unwrap();
        let repaired = Ini::parse(&crate::ini::decode_tc_text(&ansi, 1251));
        let mut fresh = Config::default();
        fresh.import_tc(&repaired);
        assert_eq!(fresh.search_history, ["Passengers", "Пассажиры", "Я легенда"]);

        let legacy = Ini::parse(&crate::ini::decode_text(&ansi));
        let mut existing = Config {
            file: dir.path().join("mcommander.ini"),
            imported_from: Some(source.to_string_lossy().into_owned()),
            search_history: vec!["café".into(), legacy.get("SearchName", "1").unwrap().into(), "Локальный запрос".into(), "Passengers".into()],
            ..Config::default()
        };
        existing.repair_tc_search_history(1251);
        assert_eq!(existing.search_history, ["café", "Пассажиры", "Локальный запрос", "Passengers"]);
        existing.save().unwrap();
        assert_eq!(Config::load(existing.file).search_history, existing.search_history);
    }

    #[test]
    fn numpad_directory_selection_defaults_on_and_respects_saved_and_imported_settings() {
        assert!(Config::default().num_plus_selects_dirs);
        let mut c = Config::from_ini(&Ini::parse("[Configuration]\nNumPlusSelectsDirs=0\n"));
        assert!(!c.num_plus_selects_dirs);
        c.import_tc(&Ini::parse("[Configuration]\n"));
        assert!(!c.num_plus_selects_dirs);
        c.import_tc(&Ini::parse("[Configuration]\nMarkDirectories=1\n"));
        assert!(c.num_plus_selects_dirs);
        c.import_tc(&Ini::parse("[Configuration]\nMarkDirectories=0\n"));
        assert!(!c.num_plus_selects_dirs);
    }

    #[test]
    fn total_commander_import_keeps_local_window_placement() {
        let ini = Ini::parse("[5120x1440 (8x16)]\nx=2010\ny=66\ndx=4000\ndy=1201\nmaximized=1\n");
        for (window, maximized) in [(None, false), (Some([-850.0, 20.0, 900.0, 700.0]), true)] {
            let mut cfg = Config { window, maximized, ..Config::default() };
            cfg.import_tc(&ini);
            assert_eq!(cfg.window, window);
            assert_eq!(cfg.maximized, maximized);
        }
    }

    #[test]
    fn rejects_invalid_saved_window_placement() {
        for window in ["NaN,0,1100,820", "0,0,inf,820", "0,typo,0,1100,820", "0,0,1100,0"] {
            let ini = Ini::parse(&format!("[Layout]\nwindow={window}\n"));
            assert_eq!(Config::from_ini(&ini).window, None, "{window}");
        }
    }

    #[test]
    fn config_round_trips_through_ini() {
        let mut c = Config::default();
        c.theme = ThemeMode::Dark;
        c.font_family = "Yu Gothic UI".into();
        c.font_size = 16.0;
        c.quick_search = QuickSearchMode::Alt;
        c.filter_while_searching = true;
        c.left.tabs = vec!["c:\\".into(), "d:\\x\\".into()];
        c.left.active_tab = 1;
        c.left.locked_tabs.insert(0, String::new());
        c.left.locked_tabs.insert(1, "Проекты".into());
        c.left.sort = SortSpec { column: SortColumn::Size, reverse: true };
        c.right.view = ViewMode::Brief;
        c.hotlist.push(HotlistEntry { name: "Src".into(), path: "d:\\src".into() });
        c.cmd_history = vec!["code .".into()];
        c.columns = [90.0, 70.0, 120.0, 44.0];
        c.window = Some([10.0, 20.0, 1100.0, 900.0]);
        c.right_button_select = false;
        c.popup_delay_ms = 700;
        let back = Config::from_ini(&Ini::parse(&c.to_ini().to_string()));
        assert_eq!(back.theme, ThemeMode::Dark);
        assert_eq!(back.font_family, c.font_family);
        assert_eq!(back.font_size, c.font_size);
        assert_eq!(back.quick_search, QuickSearchMode::Alt);
        assert!(back.filter_while_searching);
        assert_eq!(back.left.tabs, c.left.tabs);
        assert_eq!(back.left.locked_tabs, c.left.locked_tabs);
        assert_eq!(back.left.active_tab, 1);
        assert_eq!(back.left.sort, c.left.sort);
        assert_eq!(back.right.view, ViewMode::Brief);
        assert_eq!(back.hotlist, c.hotlist);
        assert_eq!(back.cmd_history, c.cmd_history);
        assert_eq!(back.columns, c.columns);
        assert_eq!(back.window, c.window);
        assert!(!back.right_button_select);
        assert_eq!(back.popup_delay_ms, 700);
    }

    #[test]
    fn legacy_settings_keep_the_default_font_family() {
        let cfg = Config::from_ini(&Ini::parse("[Configuration]\nFontSize=14.5\n"));
        assert_eq!(cfg.font_family, crate::fonts::DEFAULT_UI_FONT);
        assert_eq!(cfg.font_size, 14.5);
    }

    #[test]
    fn history_dedupes_and_caps() {
        let mut h = vec!["a".to_string(), "b".to_string()];
        Config::push_history(&mut h, "b");
        assert_eq!(h, vec!["b", "a"]);
        for i in 0..50 {
            Config::push_history(&mut h, &i.to_string());
        }
        assert_eq!(h.len(), MAX_HISTORY);
    }
}
