//! Settings: values, steps and the text of taskmon.ini. No system calls.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang { En, Es }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colors { Night, Amber, Light, Contrast, Windows }
/// Auto: braille if the font has it, blocks otherwise.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drawing { Auto, Braille, Blocks, Ascii }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item { Lang, Colors, Drawing, GraphTime, Smooth, Interval, Gpu, Disk, Network }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModuleKind { Disk, Network }
impl ModuleKind {
    pub const ALL: [Self; 2] = [Self::Disk, Self::Network];
    pub fn index(self) -> usize { match self { Self::Disk => 0, Self::Network => 1 } }
    pub fn id(self) -> &'static str { match self { Self::Disk => "disk", Self::Network => "network" } }
    pub fn item(self) -> Item { match self { Self::Disk => Item::Disk, Self::Network => Item::Network } }
}
pub const ITEMS: [Item; 7] = [Item::Lang, Item::Colors, Item::Drawing, Item::GraphTime, Item::Smooth, Item::Interval, Item::Gpu];

const LANGS: [(Lang, &str); 2] = [(Lang::En, "en"), (Lang::Es, "es")];
const COLORS: [(Colors, &str); 5] = [(Colors::Night, "night"), (Colors::Amber, "amber"), (Colors::Light, "light"), (Colors::Contrast, "contrast"), (Colors::Windows, "windows")];
const DRAWINGS: [(Drawing, &str); 4] = [(Drawing::Auto, "auto"), (Drawing::Braille, "braille"), (Drawing::Blocks, "blocks"), (Drawing::Ascii, "ascii")];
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
    pub gpu: bool,
    pub disk: bool,
    pub network: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { lang: Lang::En, colors: Colors::Night, drawing: Drawing::Auto, graph_time: 2, smooth: false, interval: 1000, gpu: true, disk: false, network: false }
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
    pub fn module_active(&self, kind: ModuleKind) -> bool { match kind { ModuleKind::Disk => self.disk, ModuleKind::Network => self.network } }
    pub fn set_module(&mut self, kind: ModuleKind, active: bool) { match kind { ModuleKind::Disk => self.disk = active, ModuleKind::Network => self.network = active } }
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
                "gpu" => s.gpu = find(&SWITCH, &value).unwrap_or(s.gpu),
                "module_disk" => s.disk = find(&SWITCH, &value).unwrap_or(s.disk),
                "module_network" => s.network = find(&SWITCH, &value).unwrap_or(s.network),
                _ => {}
            }
        }
        s
    }
    /// Contents of taskmon.ini.
    pub fn text(&self) -> String {
        let lines = [
            "# Rust Terminal Task Monitor settings. Press S in the program to change them there.".to_string(),
            "# Changes made here apply the next time it starts. Delete this file to go back to the defaults.".into(),
            String::new(),
            "# en, es".into(), format!("language = {}", name(&LANGS, self.lang)),
            "# night, amber, light, contrast, windows".into(), format!("colors = {}", name(&COLORS, self.colors)),
            "# auto, braille, blocks, ascii".into(), format!("graphs = {}", name(&DRAWINGS, self.drawing)),
            "# Time shown in the graphs: 1 (least) to 4 (most)".into(), format!("graph_time = {}", self.graph_time),
            "# Always 30 frames per second, at about twice the CPU cost: yes, no".into(), format!("smooth = {}", name(&SWITCH, self.smooth)),
            "# Time between readings of the process list: 500 to 5000".into(), format!("interval_ms = {}", self.interval),
            "# Monitor the graphics card (disable collection and display): yes, no".into(), format!("gpu = {}", name(&SWITCH, self.gpu)),
            "# Optional downloaded modules. Never downloaded automatically.".into(),
            format!("module_disk = {}", name(&SWITCH, self.disk)), format!("module_network = {}", name(&SWITCH, self.network)),
        ];
        lines.join("\r\n") + "\r\n"
    }
    pub fn step(&mut self, item: Item, forward: bool) {
        match item {
            Item::Lang => self.lang = turn(&LANGS, self.lang, forward),
            Item::Colors => self.colors = turn(&COLORS, self.colors, forward),
            Item::Drawing => self.drawing = turn(&DRAWINGS, self.drawing, forward),
            Item::GraphTime => self.graph_time = (self.graph_time - 1 + if forward { 1 } else { GRAPH_TIMES - 1 }) % GRAPH_TIMES + 1,
            Item::Smooth => self.smooth = !self.smooth,
            Item::Gpu => self.gpu = !self.gpu,
            Item::Disk => self.disk = !self.disk,
            Item::Network => self.network = !self.network,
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
            Item::Gpu => self.gpu = from.gpu,
            Item::Disk => self.disk = from.disk,
            Item::Network => self.network = from.network,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn text_and_values_match() {
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
        let mut s = Settings::default();
        for item in ITEMS {
            let before = s;
            s.step(item, true);
            assert_ne!(s, before);
            assert_eq!(Settings::parse(&s.text()), s);
            let mut back = s; back.step(item, false); assert_eq!(back, before, "{item:?}");
            let mut copy = before; copy.copy(item, &s); assert_eq!(copy, s);
        }
    }
    #[test] fn windows_theme_roundtrips_and_cycles() {
        let mut s = Settings::parse("colors = windows");
        assert_eq!(s.colors, Colors::Windows);
        assert_eq!(Settings::parse(&s.text()), s);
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
