// Panel islands: the panel itself is transparent and each run of plugins between
// two separators is drawn as a rounded block. The transparency is the panel's own
// background setting, which it hands on to the plugins that run in their own
// process. The blocks have no setting in Xfce: they are CSS in a block of its own inside ~/.config/gtk-3.0/gtk.css; the rest of the
// file is the user's and is left alone. The first line of the block keeps the
// settings of each panel, and the block is written again from them every time
// the panel starts, so it follows the order of the plugins.

use super::themes::home;
use super::xfconf;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BEGIN: &str = "/* >>> soplos-theme-manager islands */";
const END: &str = "/* <<< soplos-theme-manager islands */";
const SETTINGS: &str = "/* settings: ";
// What each panel had as background before it was made transparent.
const BACKGROUNDS: &str = "/* backgrounds: ";
// Kept in the block when the dock shadow was on, to turn it on again later.
const SHADOW_WAS_ON: &str = "/* the dock shadow was on */";
const SHADOW: &str = "/general/show_dock_shadow";
/// Room between the rounded ends of an island and what it holds.
const END_PADDING: u32 = 6;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Islands {
    pub enabled: bool,
    /// Corner radius, in pixels.
    pub radius: u32,
    /// Room between an island and the edges of the panel, in pixels.
    pub margin: u32,
    /// Percent.
    pub opacity: u32,
    /// "#rrggbb", or empty for the background color of the GTK theme.
    pub color: String,
}

impl Default for Islands {
    fn default() -> Self {
        Islands { enabled: false, radius: 12, margin: 3, opacity: 95, color: String::new() }
    }
}

impl Islands {
    // The values come from a theme file too, and end up in the user's CSS.
    fn sanitized(mut self) -> Self {
        self.radius = self.radius.min(64);
        self.margin = self.margin.min(16);
        self.opacity = self.opacity.min(100);
        let hex = self.color.len() == 7 && self.color.starts_with('#') && self.color[1..].chars().all(|c| c.is_ascii_hexdigit());
        if !hex {
            self.color.clear();
        }
        self
    }
}

pub type Settings = BTreeMap<u32, Islands>;

/// The background of a panel as xfconf has it; none for a property that is not there.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Background {
    pub style: Option<u32>,
    pub rgba: Option<Vec<f64>>,
}

impl Background {
    // A theme file can carry one too.
    fn sanitized(mut self) -> Self {
        self.style = self.style.filter(|s| *s <= 2);
        self.rgba = self.rgba.filter(|c| c.len() == 4 && c.iter().all(|v| (0.0..=1.0).contains(v)));
        self
    }

    // The one the islands put: a solid color that cannot be seen.
    fn is_clear(&self) -> bool {
        self.style == Some(1) && self.rgba.as_ref().is_some_and(|c| c.len() == 4 && c[3] == 0.0)
    }
}

pub type Backgrounds = BTreeMap<u32, Background>;

// What the islands read and change of the desktop.
trait Desktop {
    fn background(&self, id: u32) -> Background;
    fn set_background(&self, id: u32, background: &Background) -> bool;
    fn dock_shadow(&self) -> bool;
    fn set_dock_shadow(&self, on: bool) -> bool;
    fn panels(&self, settings: &Settings) -> Vec<Panel>;
}

/// A panel with islands, as the CSS is made from it.
pub struct Panel {
    pub id: u32,
    pub vertical: bool,
    pub islands: Islands,
    /// The plugins in order: number and module.
    pub plugins: Vec<(u32, String)>,
}

// The runs of plugins between separators. The pager ends an island too: it draws
// itself and takes no margin or corners, so it stays as the theme has it.
fn groups(plugins: &[(u32, String)]) -> Vec<Vec<(u32, &str)>> {
    plugins
        .split(|(_, module)| module == "separator" || module == "pager")
        .map(|run| {
            run.iter()
                // The name goes into a selector: nothing that could break out of it.
                .filter(|(_, m)| !m.is_empty() && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                .map(|(id, m)| (*id, m.as_str()))
                .collect::<Vec<_>>()
        })
        .filter(|run| !run.is_empty())
        .collect()
}

/// The CSS of the islands of these panels.
fn rules(panels: &[Panel]) -> String {
    if panels.is_empty() {
        return String::new();
    }
    let mut css = String::new();
    for panel in panels {
        let i = &panel.islands;
        let base = if i.color.is_empty() { "@theme_bg_color".to_string() } else { i.color.clone() };
        let color = format!("alpha({base}, {:.2})", i.opacity as f64 / 100.0);
        css.push_str(&format!(".xfce4-panel.background.panel-{} {{\n  border: none;\n  box-shadow: none;\n}}\n", panel.id));
        for group in groups(&panel.plugins) {
            for (position, (id, module)) in group.iter().enumerate() {
                let first = position == 0;
                let last = position + 1 == group.len();
                let start = if first { i.radius } else { 0 };
                let end = if last { i.radius } else { 0 };
                // The same room at the ends of the panel as at its sides.
                let outer_start = if panel.plugins.first().is_some_and(|p| p.0 == *id) { i.margin } else { 0 };
                let outer_end = if panel.plugins.last().is_some_and(|p| p.0 == *id) { i.margin } else { 0 };
                let m = i.margin;
                // Corners: top-left, top-right, bottom-right, bottom-left.
                // Margin: top, right, bottom, left.
                let (corners, margin) = if panel.vertical {
                    ([start, start, end, end], format!("{outer_start}px {m}px {outer_end}px {m}px"))
                } else {
                    ([start, end, end, start], format!("{m}px {outer_end}px {m}px {outer_start}px"))
                };
                let selector = format!("#{module}-{id} > *");
                css.push_str(&format!(
                    "{selector} {{\n  background-color: {color};\n  background-image: none;\n  border: none;\n  box-shadow: none;\n  border-radius: {}px {}px {}px {}px;\n  margin: {margin};\n",
                    corners[0], corners[1], corners[2], corners[3]
                ));
                let (before, after) = if panel.vertical { ("top", "bottom") } else { ("left", "right") };
                if first {
                    css.push_str(&format!("  padding-{before}: {END_PADDING}px;\n"));
                }
                if last {
                    css.push_str(&format!("  padding-{after}: {END_PADDING}px;\n"));
                }
                css.push_str("}\n");
                // What the mouse is over, over the color of the island.
                css.push_str(&format!(
                    "#{module}-{id} > button:hover,\n#{module}-{id} > button:checked {{\n  background-image: linear-gradient(alpha(@theme_fg_color, 0.12), alpha(@theme_fg_color, 0.12));\n}}\n"
                ));
            }
        }
    }
    css
}

// ── The file ─────────────────────────────────────────────────────────────────

fn css_file() -> PathBuf {
    home().join(".config").join("gtk-3.0").join("gtk.css")
}

// The file without the block, and the block if there is one.
fn split(text: &str) -> (String, Option<&str>) {
    let Some(from) = text.find(BEGIN) else { return (text.to_string(), None) };
    // Without its end mark the file was edited by hand: nothing of it is touched.
    let Some(length) = text[from..].find(END) else { return (text.to_string(), None) };
    let to = from + length + END.len();
    let after = text[to..].strip_prefix('\n').unwrap_or(&text[to..]);
    (format!("{}{after}", &text[..from]), Some(&text[from..to]))
}

fn settings_of(block: &str) -> Settings {
    block
        .lines()
        .find_map(|l| l.strip_prefix(SETTINGS)?.strip_suffix(" */"))
        .and_then(|json| serde_json::from_str::<Settings>(json).ok())
        .map(sanitized)
        .unwrap_or_default()
}

fn sanitized(settings: Settings) -> Settings {
    settings.into_iter().map(|(id, i)| (id, i.sanitized())).collect()
}

/// The settings of every panel that has islands.
pub fn load() -> Settings {
    let text = fs::read_to_string(css_file()).unwrap_or_default();
    split(&text).1.map(settings_of).unwrap_or_default()
}

/// Settings as a saved theme carries them.
pub fn parse(json: &str) -> Settings {
    serde_json::from_str::<Settings>(json).map(sanitized).unwrap_or_default()
}

fn block(settings: &Settings, backgrounds: &Backgrounds, panels: &[Panel], shadow_was_on: bool) -> String {
    let json = serde_json::to_string(settings).unwrap_or_default();
    let shadow = if shadow_was_on { format!("{SHADOW_WAS_ON}\n") } else { String::new() };
    let before = serde_json::to_string(backgrounds).unwrap_or_default();
    format!("{BEGIN}\n{SETTINGS}{json} */\n{BACKGROUNDS}{before} */\n{shadow}{}{END}\n", rules(panels))
}

// What xfconf has of each panel with islands.
fn panels_of(settings: &Settings) -> Vec<Panel> {
    let Ok(out) = Command::new("xfconf-query").args(["-c", "xfce4-panel", "-lv"]).output() else { return Vec::new() };
    let values: std::collections::HashMap<String, String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (property, value) = l.split_once(char::is_whitespace)?;
            Some((property.to_string(), value.trim().to_string()))
        })
        .collect();
    settings
        .iter()
        .map(|(&id, islands)| {
            let mode = values.get(&format!("/panels/panel-{id}/mode")).map(String::as_str);
            let list = values.get(&format!("/panels/panel-{id}/plugin-ids")).map(String::as_str).unwrap_or("");
            let plugins = list
                .trim_matches(['[', ']'])
                .split(',')
                .filter_map(|n| n.trim().parse::<u32>().ok())
                .map(|n| (n, values.get(&format!("/plugins/plugin-{n}")).cloned().unwrap_or_default()))
                .collect();
            Panel { id, vertical: matches!(mode, Some("1" | "2")), islands: islands.clone(), plugins }
        })
        .collect()
}

struct Xfconf;

impl Desktop for Xfconf {
    fn background(&self, id: u32) -> Background {
        let style = xfconf::get("xfce4-panel", &format!("/panels/panel-{id}/background-style")).and_then(|v| v.parse().ok());
        let property = format!("/panels/panel-{id}/background-rgba");
        let rgba = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &property])
            .output()
            .ok()
            .filter(|out| out.status.success())
            // A heading and one number a line, with a comma in some languages.
            .map(|out| String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().replace(',', ".").parse().ok()).collect());
        Background { style, rgba }
    }

    fn set_background(&self, id: u32, background: &Background) -> bool {
        let style = format!("/panels/panel-{id}/background-style");
        let rgba = format!("/panels/panel-{id}/background-rgba");
        let remove = |property: &str| {
            let _ = Command::new("xfconf-query").args(["-c", "xfce4-panel", "-p", property, "-r"]).output();
        };
        let color = match &background.rgba {
            Some(values) => {
                let mut command = Command::new("xfconf-query");
                command.args(["-c", "xfce4-panel", "-p", &rgba, "--create", "--force-array"]);
                // xfconf-query reads a number as the language of the user writes it.
                command.env("LC_NUMERIC", "C").env_remove("LC_ALL");
                for value in values {
                    command.args(["-t", "double", "-s", &value.to_string()]);
                }
                command.output().is_ok_and(|o| o.status.success())
            }
            None => {
                remove(&rgba);
                true
            }
        };
        let kind = match background.style {
            Some(value) => xfconf::set_typed("xfce4-panel", &style, "uint", &value.to_string()),
            None => {
                remove(&style);
                true
            }
        };
        color && kind
    }

    fn dock_shadow(&self) -> bool {
        xfconf::get("xfwm4", SHADOW).as_deref() == Some("true")
    }

    fn set_dock_shadow(&self, on: bool) -> bool {
        xfconf::set_typed("xfwm4", SHADOW, "bool", if on { "true" } else { "false" })
    }

    fn panels(&self, settings: &Settings) -> Vec<Panel> {
        panels_of(settings)
    }
}

fn backgrounds_of(block: &str) -> Backgrounds {
    block.lines().find_map(|l| l.strip_prefix(BACKGROUNDS)?.strip_suffix(" */")).map(parse_backgrounds).unwrap_or_default()
}

/// Backgrounds as a saved theme carries them.
pub fn parse_backgrounds(json: &str) -> Backgrounds {
    serde_json::from_str::<Backgrounds>(json).map(|all| all.into_iter().map(|(id, b)| (id, b.sanitized())).collect()).unwrap_or_default()
}

/// The backgrounds the panels with islands had before.
pub fn load_backgrounds() -> Backgrounds {
    let text = fs::read_to_string(css_file()).unwrap_or_default();
    split(&text).1.map(backgrounds_of).unwrap_or_default()
}

/// Writes the block for these settings, or takes it out when no panel has
/// islands. The panel reads it when it starts.
pub fn store(settings: &Settings) -> Result<(), String> {
    store_in(&Xfconf, &css_file(), settings, None)
}

/// The same after a saved theme has replaced every panel: what was kept of the
/// old panels says nothing about these, so the theme brings its own.
pub fn store_theme(settings: &Settings, backgrounds: &Backgrounds) -> Result<(), String> {
    store_in(&Xfconf, &css_file(), settings, Some(backgrounds))
}

fn store_in(desktop: &dyn Desktop, file: &Path, settings: &Settings, theme: Option<&Backgrounds>) -> Result<(), String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // A file that cannot be read is not overwritten.
        Err(e) => return Err(e.to_string()),
    };
    let (mut rest, old) = split(&text);
    let had = old.map(settings_of).unwrap_or_default();
    let kept = old.map(backgrounds_of).unwrap_or_default();
    let mut shadow_was_on = old.is_some_and(|block| block.contains(SHADOW_WAS_ON));
    let on: Settings = settings.iter().filter(|(_, i)| i.enabled).map(|(&id, i)| (id, i.clone().sanitized())).collect();

    // Every panel that stops having islands gets back what it had, unless a
    // background of its own was set since.
    if theme.is_none() {
        for &id in had.keys().filter(|id| !on.contains_key(id)) {
            if desktop.background(id).is_clear() {
                // Nothing kept (islands of 3.0.0-6 or older): the one of the theme.
                let before = kept.get(&id).cloned().unwrap_or_else(|| Background { style: Some(0), rgba: None });
                desktop.set_background(id, &before);
            }
        }
    }
    if on.is_empty() {
        if old.is_none() {
            return Ok(());
        }
        if shadow_was_on {
            desktop.set_dock_shadow(true);
        }
    } else {
        // Read before anything is made transparent. A panel that already has
        // islands keeps what was saved the first time.
        let backgrounds: Backgrounds = on
            .keys()
            .filter_map(|&id| {
                let before = match theme {
                    Some(theme) => theme.get(&id).cloned(),
                    None if had.contains_key(&id) => kept.get(&id).cloned(),
                    None => Some(desktop.background(id)),
                };
                Some((id, before?))
            })
            .collect();
        let clear = Background { style: Some(1), rgba: Some(vec![0.0; 4]) };
        for &id in on.keys() {
            if !desktop.set_background(id, &clear) {
                return Err("The panel could not be made transparent".to_string());
            }
        }
        // The window manager draws the shadow of the whole panel window, also
        // where it is transparent: the islands would look joined by a bar.
        if desktop.dock_shadow() {
            shadow_was_on |= desktop.set_dock_shadow(false);
        }
        if !rest.is_empty() && !rest.ends_with('\n') {
            rest.push('\n');
        }
        rest.push_str(&block(&on, &backgrounds, &desktop.panels(&on), shadow_was_on));
    }
    if rest.trim().is_empty() {
        return fs::remove_file(file).map_err(|e| e.to_string());
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(file, rest).map_err(|e| e.to_string())
}

/// Writes the block again with the plugins the panels have now.
pub fn refresh() {
    let settings = load();
    if !settings.is_empty() {
        let _ = store(&settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(vertical: bool) -> Panel {
        let plugins = [(23, "whiskermenu"), (1, "pager"), (3, "separator"), (12, "clock")];
        Panel { id: 1, vertical, islands: Islands { enabled: true, ..Islands::default() }, plugins: plugins.iter().map(|(i, m)| (*i, m.to_string())).collect() }
    }

    #[test]
    fn a_separator_splits_the_islands() {
        assert_eq!(groups(&panel(false).plugins), vec![vec![(23, "whiskermenu")], vec![(12, "clock")]]);
    }

    #[test]
    fn only_the_ends_of_an_island_are_rounded() {
        let css = rules(&[panel(false)]);
        assert!(css.contains("#whiskermenu-23 > * {"));
        assert!(css.contains("border-radius: 12px 12px 12px 12px;"));
        assert!(!css.contains("#separator-3") && !css.contains("#pager-1"));
        let mut two = panel(false);
        two.plugins = vec![(5, "launcher".to_string()), (6, "clock".to_string())];
        let ends = rules(&[two]);
        assert!(ends.contains("border-radius: 12px 0px 0px 12px;") && ends.contains("border-radius: 0px 12px 12px 0px;"));
        assert!(ends.contains("margin: 3px 0px 3px 3px;") && ends.contains("margin: 3px 3px 3px 0px;"));
        assert!(rules(&[]).is_empty());
    }

    #[test]
    fn the_settings_come_back_and_the_rest_of_the_file_is_kept() {
        let settings = Settings::from([(1, panel(false).islands)]);
        let mine = "button { color: red; }\n";
        let file = format!("{mine}{}", block(&settings, &Backgrounds::new(), &[panel(false)], true));
        let (rest, found) = split(&file);
        assert_eq!(rest, mine);
        assert_eq!(settings_of(found.unwrap()), settings);
        let broken = format!("{mine}{BEGIN}\nx");
        assert_eq!(split(&broken).0, broken);
    }

    #[test]
    fn a_theme_cannot_put_css_of_its_own() {
        let s = parse(r##"{"1":{"enabled":true,"radius":999,"color":"red} * {"}}"##);
        assert_eq!((s[&1].radius, s[&1].color.as_str()), (64, ""));
        let bad = vec![(1, "a } *".to_string())];
        assert!(groups(&bad).is_empty());
    }

    // The panels of a desktop kept in memory: the real ones are not touched.
    #[derive(Default)]
    struct Fake {
        panels: std::cell::RefCell<Backgrounds>,
    }

    impl Desktop for Fake {
        fn background(&self, id: u32) -> Background {
            self.panels.borrow().get(&id).cloned().unwrap_or_default()
        }
        fn set_background(&self, id: u32, background: &Background) -> bool {
            self.panels.borrow_mut().insert(id, background.clone());
            true
        }
        fn dock_shadow(&self) -> bool {
            false
        }
        fn set_dock_shadow(&self, _: bool) -> bool {
            true
        }
        fn panels(&self, _: &Settings) -> Vec<Panel> {
            Vec::new()
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!("islands-{name}-{}.css", std::process::id()));
        let _ = fs::remove_file(&file);
        file
    }

    fn on(radius: u32) -> Settings {
        Settings::from([(1, Islands { enabled: true, radius, ..Islands::default() })])
    }

    fn solid(alpha: f64) -> Background {
        Background { style: Some(1), rgba: Some(vec![0.2, 0.4, 0.6, alpha]) }
    }

    #[test]
    fn a_panel_gets_back_the_background_it_had() {
        for (name, before) in [("alpha", solid(0.6)), ("none", Background::default())] {
            let (desktop, file) = (Fake::default(), scratch(name));
            desktop.set_background(1, &before);
            store_in(&desktop, &file, &on(12), None).unwrap();
            assert!(desktop.background(1).is_clear());
            // Applied again and written again when the panel starts.
            store_in(&desktop, &file, &on(20), None).unwrap();
            store_in(&desktop, &file, &on(20), None).unwrap();
            store_in(&desktop, &file, &Settings::new(), None).unwrap();
            assert_eq!(desktop.background(1), before);
            assert!(!file.exists());
        }
    }

    #[test]
    fn a_background_changed_since_is_left_alone() {
        let (desktop, file) = (Fake::default(), scratch("changed"));
        desktop.set_background(1, &solid(0.6));
        store_in(&desktop, &file, &on(12), None).unwrap();
        desktop.set_background(1, &solid(0.9));
        store_in(&desktop, &file, &Settings::new(), None).unwrap();
        assert_eq!(desktop.background(1), solid(0.9));
    }

    #[test]
    fn a_theme_brings_the_backgrounds_of_its_panels() {
        let (desktop, file) = (Fake::default(), scratch("theme"));
        desktop.set_background(1, &solid(0.6));
        store_in(&desktop, &file, &on(12), None).unwrap();
        store_in(&desktop, &file, &on(12), Some(&Backgrounds::from([(1, solid(0.3))]))).unwrap();
        store_in(&desktop, &file, &Settings::new(), None).unwrap();
        assert_eq!(desktop.background(1), solid(0.3));
    }
}
