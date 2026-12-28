//! Settings: values, steps and the text of taskmon.ini. No system calls.
use crate::module_api::{valid_id, valid_value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang { En, Es }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colors { Night, Amber, Light, Contrast, Windows }
/// Auto: braille if the font has it, blocks otherwise.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drawing { Auto, Braille, Blocks, Ascii }
/// How speeds are written, here and in the modules: 3.4 MiB/s or 28.5 Mbit/s.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Units { Bytes, Bits }
impl Units { pub fn code(self) -> &'static str { name(&UNITS, self) } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item { Lang, Colors, Drawing, GraphTime, Smooth, Interval, Units, Gpu, Font }
pub const ITEMS: [Item; 9] = [Item::Lang, Item::Colors, Item::Drawing, Item::GraphTime, Item::Smooth, Item::Interval, Item::Units, Item::Gpu, Item::Font];

const LANGS: [(Lang, &str); 2] = [(Lang::En, "en"), (Lang::Es, "es")];
const COLORS: [(Colors, &str); 5] = [(Colors::Night, "night"), (Colors::Amber, "amber"), (Colors::Light, "light"), (Colors::Contrast, "contrast"), (Colors::Windows, "windows")];
const DRAWINGS: [(Drawing, &str); 4] = [(Drawing::Auto, "auto"), (Drawing::Braille, "braille"), (Drawing::Blocks, "blocks"), (Drawing::Ascii, "ascii")];
const UNITS: [(Units, &str); 2] = [(Units::Bytes, "bytes"), (Units::Bits, "bits")];
const SWITCH: [(bool, &str); 2] = [(true, "yes"), (false, "no")];
const INTERVALS: [u64; 4] = [500, 1000, 2000, 5000];
/// From least to most time in the graphs.
pub const GRAPH_TIMES: usize = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub lang: Lang,
    pub colors: Colors,
    pub drawing: Drawing,
    pub graph_time: usize, // 1 to GRAPH_TIMES
    pub smooth: bool,
    pub interval: u64, // 500 to 5000 ms
    pub units: Units,
    pub gpu: bool,
    /// Our font in the classic console, and labels where the terminal can draw them.
    pub font: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { lang: Lang::En, colors: Colors::Night, drawing: Drawing::Auto, graph_time: 2, smooth: false, interval: 1000, units: Units::Bytes, gpu: true, font: true }
    }
}

fn find<T: Copy>(list: &[(T, &str)], text: &str) -> Option<T> { list.iter().find(|x| x.1 == text).map(|x| x.0) }
fn name<T: PartialEq>(list: &[(T, &'static str)], value: T) -> &'static str { list.iter().find(|x| x.0 == value).map_or("", |x| x.1) }
/// Next or previous value, going round at the ends.
fn turn<T: Copy + PartialEq>(list: &[(T, &str)], value: T, forward: bool) -> T {
    let i = list.iter().position(|x| x.0 == value).unwrap_or(0);
    list[(i + if forward { 1 } else { list.len() - 1 }) % list.len()].0
}

impl Settings {
    /// Anything missing, unknown or out of range keeps its default value.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            if line.trim_start().starts_with(['#', ';']) { continue; }
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim().to_lowercase();
            match key.trim().to_lowercase().as_str() {
                "language" => s.lang = find(&LANGS, &value).unwrap_or(s.lang),
                "colors" => s.colors = find(&COLORS, &value).unwrap_or(s.colors),
                "graphs" => s.drawing = find(&DRAWINGS, &value).unwrap_or(s.drawing),
                "graph_time" => s.graph_time = value.parse().ok().filter(|n| (1..=GRAPH_TIMES).contains(n)).unwrap_or(s.graph_time),
                "smooth" => s.smooth = find(&SWITCH, &value).unwrap_or(s.smooth),
                "interval_ms" => s.interval = value.parse().ok().filter(|n| (500..=5000).contains(n)).unwrap_or(s.interval),
                "units" => s.units = find(&UNITS, &value).unwrap_or(s.units),
                "gpu" => s.gpu = find(&SWITCH, &value).unwrap_or(s.gpu),
                "own_font" => s.font = find(&SWITCH, &value).unwrap_or(s.font),
                _ => {}
            }
        }
        s
    }
    /// Contents of taskmon.ini, with what it keeps for the modules.
    pub fn text(&self, extras: &Extras) -> String {
        let mut lines = vec![
            "# Rust Terminal Task Monitor settings. Press S in the program to change them there.".to_string(),
            "# Changes made here apply the next time it starts. Delete this file to go back to the defaults.".into(),
            String::new(),
            "# en, es".into(), format!("language = {}", name(&LANGS, self.lang)),
            "# night, amber, light, contrast, windows".into(), format!("colors = {}", name(&COLORS, self.colors)),
            "# auto, braille, blocks, ascii".into(), format!("graphs = {}", name(&DRAWINGS, self.drawing)),
            "# Time shown in the graphs: 1 (least) to 4 (most)".into(), format!("graph_time = {}", self.graph_time),
            "# Always 30 frames per second, at about twice the CPU cost: yes, no".into(), format!("smooth = {}", name(&SWITCH, self.smooth)),
            "# Time between readings of the process list: 500 to 5000".into(), format!("interval_ms = {}", self.interval),
            "# Speeds of disks and networks in MiB/s or in Mbit/s: bytes, bits".into(), format!("units = {}", self.units.code()),
            "# Monitor the graphics card (disable collection and display): yes, no".into(), format!("gpu = {}", name(&SWITCH, self.gpu)),
            "# Own font while the panel is open, in the classic console: yes, no".into(), format!("own_font = {}", name(&SWITCH, self.font)),
            "# Modules that start with the program, one line each: module_NAME = yes".into(),
        ];
        lines.extend(extras.on.iter().map(|id| format!("module_{id} = yes")));
        lines.extend(extras.options.iter().map(|((id, key), value)| format!("module_{id}.{key} = {value}")));
        if !extras.theme.is_empty() { lines.push(format!("module_theme = {}", extras.theme)); }
        lines.join("\r\n") + "\r\n"
    }
    pub fn step(&mut self, item: Item, forward: bool) {
        match item {
            Item::Lang => self.lang = turn(&LANGS, self.lang, forward),
            Item::Colors => self.colors = turn(&COLORS, self.colors, forward),
            Item::Drawing => self.drawing = turn(&DRAWINGS, self.drawing, forward),
            Item::GraphTime => self.graph_time = (self.graph_time - 1 + if forward { 1 } else { GRAPH_TIMES - 1 }) % GRAPH_TIMES + 1,
            Item::Smooth => self.smooth = !self.smooth,
            Item::Units => self.units = turn(&UNITS, self.units, forward),
            Item::Gpu => self.gpu = !self.gpu,
            Item::Font => self.font = !self.font,
            // The file and the command line accept values between these.
            Item::Interval => self.interval = if forward { INTERVALS.into_iter().find(|n| *n > self.interval).unwrap_or(INTERVALS[0]) }
                else { INTERVALS.into_iter().rev().find(|n| *n < self.interval).unwrap_or(INTERVALS[3]) },
        }
    }
    /// Takes one value from other settings.
    pub fn copy(&mut self, item: Item, from: &Self) {
        match item {
            Item::Lang => self.lang = from.lang,
            Item::Colors => self.colors = from.colors,
            Item::Drawing => self.drawing = from.drawing,
            Item::GraphTime => self.graph_time = from.graph_time,
            Item::Smooth => self.smooth = from.smooth,
            Item::Interval => self.interval = from.interval,
            Item::Units => self.units = from.units,
            Item::Gpu => self.gpu = from.gpu,
            Item::Font => self.font = from.font,
        }
    }
}

/// What taskmon.ini keeps for the modules, whichever they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// Modules that are on.
    pub on: Vec<String>,
    /// Chosen settings: module, setting and value.
    pub options: BTreeMap<(String, String), String>,
    /// Theme of a module, as "module.theme". Empty: one of the program.
    pub theme: String,
}
impl Extras {
    pub fn parse(text: &str) -> Self {
        let mut options = BTreeMap::new();
        let mut theme = String::new();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let (key, value) = (key.trim(), value.trim());
            let named = |s: &str| s.split_once('.').filter(|(a, b)| valid_id(a) && valid_id(b)).map(|(a, b)| (a.to_string(), b.to_string()));
            if key == "module_theme" { if named(value).is_some() { theme = value.into(); } continue; }
            let Some(name) = key.strip_prefix("module_").and_then(named) else { continue };
            if valid_value(value) && options.len() < 256 { options.insert(name, value.into()); }
        }
        Self { on: modules(text), options, theme }
    }
}
/// Modules that are on in taskmon.ini, whichever they are.
fn modules(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let Some(id) = key.trim().strip_prefix("module_") else { continue };
        if value.trim().eq_ignore_ascii_case("yes") && valid_id(id) && !ids.iter().any(|x| x == id) && ids.len() < 64 { ids.push(id.into()); }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn text_and_values_match() {
        assert_eq!(Settings::parse(&Settings::default().text(&Extras::default())), Settings::default());
        let mut s = Settings::default();
        for item in ITEMS {
            let before = s;
            s.step(item, true);
            assert_ne!(s, before);
            assert_eq!(Settings::parse(&s.text(&Extras::default())), s);
            let mut back = s; back.step(item, false); assert_eq!(back, before, "{item:?}");
            let mut copy = before; copy.copy(item, &s); assert_eq!(copy, s);
        }
    }
    #[test] fn modules_are_any_valid_name() {
        let on = modules("module_disk = yes\r\nmodule_network = no\n# module_a = yes\nmodule_my-font=YES\nmodule_../x = yes\nmodule_disk = yes");
        assert_eq!(on, ["disk", "my-font"]);
        let mut extras = Extras { on, theme: "sea.deep".into(), ..Extras::default() };
        extras.options.insert(("network".into(), "unit".into()), "Mbit".into());
        let text = Settings::default().text(&extras);
        assert_eq!((Extras::parse(&text), Settings::parse(&text)), (extras, Settings::default()));
        assert_eq!(Extras::parse("module_a.b = x y\nmodule_theme = nothing\nmodule_.b = 1\nmodule_theme.x = no"), Extras { options: [(("theme".into(), "x".into()), "no".into())].into(), ..Extras::default() });
    }
    #[test] fn windows_theme_roundtrips_and_cycles() {
        let mut s = Settings::parse("colors = windows");
        assert_eq!(s.colors, Colors::Windows);
        assert_eq!(Settings::parse(&s.text(&Extras::default())), s);
        s.step(Item::Colors, true); assert_eq!(s.colors, Colors::Night);
        s.step(Item::Colors, false); assert_eq!(s.colors, Colors::Windows);
    }
    #[test] fn bad_values_keep_the_default() {
        let s = Settings::parse("\u{feff}LANGUAGE = ES \n# gpu = no\ngraph_time = 9\ninterval_ms=20\ncolors = pink\nnoise\nsmooth = yes\nother = 1");
        assert_eq!(s, Settings { lang: Lang::Es, smooth: true, ..Settings::default() });
        let mut odd = Settings { interval: 700, ..s };
        odd.step(Item::Interval, true); assert_eq!(odd.interval, 1000);
    }
}
