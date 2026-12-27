//! What a module can tell the panel. The panel knows these hooks and no module in particular.
//! Pure text parsing, without system calls: docs/modules.md describes the format.
use std::collections::HashMap;

pub const MAX_LINE: usize = 256;
const MAX_DATA: usize = 8;
const MAX_GRAPHS: usize = 2;
const MAX_ACTIONS: usize = 6;
const MAX_OPTIONS: usize = 8;
const MAX_THEMES: usize = 4;
/// Colors of a theme, in the order of docs/modules.md.
pub const THEME: usize = 17;
type Rgb = (u8, u8, u8);
const MAX_ICONS: usize = 512;
const MAX_CELLS: usize = 4096;

/// Texts of a module, in English and Spanish.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card { pub id: String, pub version: String, pub name: [String; 2], pub about: [String; 2] }
impl Card {
    /// Only the identifier is known: a local module that has not spoken yet, or a damaged one.
    pub fn unknown(id: &str) -> Self { Self { id: id.into(), name: [id.into(), id.into()], ..Self::default() } }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Datum { pub label: String, pub value: String, pub level: Option<f64> }
/// A graph like those of the CPU and the memory, next to them.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph { pub title: String, pub value: String, pub level: f64, pub note: String, pub color: Option<Rgb> }
#[derive(Clone, Debug, PartialEq)]
pub struct Action { pub key: String, pub label: String }

/// A setting of the module: its possible values, each with the text to show. The first one is the default.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice { pub key: String, pub label: String, pub values: Vec<(String, String)> }
#[derive(Clone, Debug, PartialEq)]
pub struct Colors { pub key: String, pub name: [String; 2], pub colors: [Rgb; THEME] }
/// Text of a process in a column, and the number behind it, to sort and to draw its bar.
#[derive(Clone, Debug, PartialEq)]
pub struct CellText { pub text: String, pub number: Option<f64> }
pub type Cells = HashMap<u32, CellText>;

/// Everything a module has said so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    pub name: Option<[String; 2]>,
    pub about: Option<[String; 2]>,
    pub data: Vec<Option<Datum>>,
    pub graphs: Vec<Option<Graph>>,
    /// Extra column of the process list: its title and the text of each PID.
    pub column: Option<(String, Cells)>,
    pub options: Vec<Choice>,
    pub themes: Vec<Colors>,
    /// One more fact for the graphs of the program: "cpu", "gpu" or "ram".
    pub details: HashMap<String, String>,
    pub icons: HashMap<String, char>,
    pub actions: Vec<Action>,
    pub note: String,
    /// The module may end: what it said still counts.
    pub keep: bool,
    /// Turning it off needs a last call, to undo something that outlives the program.
    pub undo: bool,
    /// What it has done is only seen in a new window of this program.
    pub reopen: bool,
    pub next_cells: Cells,
    /// Changes with each reading, even if the values are the same.
    pub readings: u64,
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.as_bytes()[0].is_ascii_lowercase() && !id.ends_with('-')
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// Value of a setting: it travels in taskmon.ini and in the arguments of the module.
pub fn valid_value(text: &str) -> bool { !text.is_empty() && text.len() <= 24 && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) }
/// Up to `max` characters that take one cell each and cannot control the terminal.
pub fn clean(text: &str, max: usize) -> String {
    let plain = |c: char| matches!(c, ' '..='~' | '\u{a1}'..='\u{24f}' | '\u{2010}'..='\u{2027}' | '\u{20ac}' | '\u{2190}'..='\u{21ff}');
    text.trim().chars().map(|c| if plain(c) { c } else { '?' }).take(max).collect()
}
/// "English|Spanish". One text serves both.
pub fn pair(text: &str, max: usize) -> [String; 2] {
    let (en, es) = text.split_once('|').unwrap_or((text, text));
    [clean(en, max), clean(es, max)]
}
/// Icon fonts use the private area. Arrows, blocks, shapes and stars are also accepted: they take one cell.
fn icon(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let ch = chars.next().filter(|c| matches!(c, '\u{2190}'..='\u{25ff}' | '\u{2605}' | '\u{2606}' | '\u{e000}'..='\u{f8ff}'))?;
    chars.next().is_none().then_some(ch)
}
pub fn greeting(line: &str, id: &str) -> bool { line == format!("TASKMON/2 {id}") }

impl Output {
    /// One line of the module. Unknown words are skipped, so newer modules work with an older program.
    /// False: the line breaks the format.
    pub fn read(&mut self, line: &str) -> bool {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "name" => self.name = Some(pair(rest, 20)),
            "about" => self.about = Some(pair(rest, 120)),
            "note" => self.note = clean(rest, 80),
            "keep" => self.keep = true,
            "undo" => self.undo = true,
            "reopen" => self.reopen = true,
            "data" => return self.read_data(rest).is_some(),
            "graph" => return self.read_graph(rest).is_some(),
            "column" => self.column = if rest.is_empty() { None } else { Some((clean(rest, 9), HashMap::new())) },
            "cell" => {
                let Some((pid, text)) = rest.split_once(' ') else { return false };
                let Ok(pid) = pid.parse() else { return false };
                let (text, number) = match text.split_once('|') {
                    Some((text, n)) => { let Some(n) = n.trim().parse::<f64>().ok().filter(|n| n.is_finite()) else { return false }; (text, Some(n.max(0.0))) }
                    None => (text, None),
                };
                if self.next_cells.len() < MAX_CELLS { self.next_cells.insert(pid, CellText { text: clean(text, 9), number }); }
            }
            // The cells are shown all at once, never half updated.
            "show" => { let cells = std::mem::take(&mut self.next_cells); if let Some(c) = &mut self.column { c.1 = cells; } }
            "icon" => {
                let Some((key, text)) = rest.rsplit_once(' ') else { return false };
                let Some(ch) = icon(text) else { return false };
                if key.len() > 64 { return false; }
                if self.icons.len() < MAX_ICONS { self.icons.insert(key.to_lowercase(), ch); }
            }
            "detail" => {
                let (key, text) = rest.split_once(' ').unwrap_or((rest, ""));
                if !matches!(key, "cpu" | "gpu" | "ram") { return false; }
                if text.is_empty() { self.details.remove(key); } else { self.details.insert(key.into(), clean(text, 24)); }
            }
            "option" => return self.read_option(rest).is_some(),
            "theme" => return self.read_theme(rest).is_some(),
            "action" => {
                let Some((key, label)) = rest.split_once(' ') else { return false };
                if !valid_id(key) { return false; }
                let action = Action { key: key.into(), label: clean(label, 34) };
                match self.actions.iter_mut().find(|a| a.key == key) {
                    Some(old) => *old = action,
                    None => if self.actions.len() < MAX_ACTIONS { self.actions.push(action); }
                }
            }
            _ => {}
        }
        true
    }
    /// "slot label|value" or "slot label|value|percent". Only the slot: it becomes empty.
    fn read_data(&mut self, text: &str) -> Option<()> {
        let (slot, rest) = text.split_once(' ').unwrap_or((text, ""));
        let slot = slot.parse::<usize>().ok().filter(|n| *n < MAX_DATA)?;
        let datum = if rest.is_empty() { None } else {
            let mut parts = rest.split('|');
            let (label, value) = (clean(parts.next()?, 16), clean(parts.next()?, 24));
            let level = match parts.next() { Some(n) => Some(percent(n)?), None => None };
            if parts.next().is_some() { return None; }
            Some(Datum { label, value, level })
        };
        if self.data.len() <= slot { self.data.resize(slot + 1, None); }
        self.data[slot] = datum;
        self.readings += 1;
        Some(())
    }
    /// "key Label|value=Text|value=Text"
    fn read_option(&mut self, text: &str) -> Option<()> {
        let (key, rest) = text.split_once(' ').filter(|(key, _)| valid_id(key))?;
        let mut parts = rest.split('|');
        let label = clean(parts.next()?, 18);
        let values: Vec<_> = parts.map(|p| p.split_once('=').filter(|(v, _)| valid_value(v)).map(|(v, t)| (v.to_string(), clean(t, 18)))).collect::<Option<_>>()?;
        if !(2..=12).contains(&values.len()) { return None; }
        let choice = Choice { key: key.into(), label, values };
        match self.options.iter_mut().find(|o| o.key == key) { Some(old) => *old = choice, None => if self.options.len() < MAX_OPTIONS { self.options.push(choice); } }
        Some(())
    }
    /// "key English|Spanish|" and the colors, separated by commas.
    fn read_theme(&mut self, text: &str) -> Option<()> {
        let (key, rest) = text.split_once(' ').filter(|(key, _)| valid_id(key))?;
        let (name, list) = rest.rsplit_once('|')?;
        let colors: Vec<_> = list.split(',').map(|c| color(c.trim())).collect::<Option<_>>()?;
        let theme = Colors { key: key.into(), name: pair(name, 18), colors: colors.try_into().ok()? };
        match self.themes.iter_mut().find(|t| t.key == key) { Some(old) => *old = theme, None => if self.themes.len() < MAX_THEMES { self.themes.push(theme); } }
        Some(())
    }
    /// "slot title|value|percent", and optionally "|note|color". Only the slot: the graph goes away.
    fn read_graph(&mut self, text: &str) -> Option<()> {
        let (slot, rest) = text.split_once(' ').unwrap_or((text, ""));
        let slot = slot.parse::<usize>().ok().filter(|n| *n < MAX_GRAPHS)?;
        let graph = if rest.is_empty() { None } else {
            let mut parts = rest.split('|');
            let graph = Graph { title: clean(parts.next()?, 12), value: clean(parts.next()?, 16), level: percent(parts.next()?)?, note: clean(parts.next().unwrap_or(""), 32),
                color: match parts.next().map(str::trim) { None | Some("") => None, Some(c) => Some(color(c)?) } };
            if parts.next().is_some() { return None; }
            Some(graph)
        };
        if self.graphs.len() <= slot { self.graphs.resize(slot + 1, None); }
        self.graphs[slot] = graph;
        self.readings += 1;
        Some(())
    }
}

fn percent(text: &str) -> Option<f64> { text.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(0.0, 100.0)) }
/// "7ad1c4"
fn color(text: &str) -> Option<Rgb> {
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let part = |i: usize| u8::from_str_radix(&text[i..i + 2], 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

/// State of a module, as the panel shows it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Status { Available, Downloading { received: u64, total: Option<u64> }, Installing, Off, On, Invalid, Failed }
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub card: Card,
    pub status: Status,
    /// From the folder given with --local-modules: not signed.
    pub local: bool,
    /// Newer version in the list.
    pub update: Option<String>,
    /// Chosen value of each option of `output`, by position.
    pub chosen: Vec<usize>,
    pub output: Output,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Listing { Idle, Checking, Ready { rejected: usize }, Failed }
/// What the user asks for from the panel.
#[derive(Clone, PartialEq, Debug)]
pub enum Request { Toggle(String), Update(String), Remove(String), Act(String, String), Set(String, String, String), List }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reads_every_hook() {
        let mut o = Output::default();
        for line in ["name Disk|Disco", "about Reads|Lee", "data 1 Write|3.4 MiB/s|40", "graph 0 NPU|12%|12|1.0 GiB|7ad1c4", "graph 1 Fan|900 rpm|30", "data 0 Read|1 B/s", "column I/O", "cell 7 1.2 MiB|1258291", "show", "detail cpu 62 °C", "option unit Unit|bytes=MiB|bits=Mbit",
            "theme sea Sea|Mar|000000,010203,000000,ffffff,000000,000000,000000,000000,000000,000000,000000,000000,000000,000000,000000,000000,000000",
            "icon cpu \u{f2db}", "icon exe:My App.exe \u{e745}", "action install Install font", "action install Remove font", "note Done", "undo", "reopen", "keep", "future thing"] {
            assert!(o.read(line), "{line}");
        }
        assert_eq!(o.name.as_ref().unwrap()[1], "Disco");
        assert_eq!((o.data[0].as_ref().unwrap().level, o.data[1].as_ref().unwrap().level), (None, Some(40.0)));
        assert_eq!(o.column.as_ref().unwrap().1[&7], CellText { text: "1.2 MiB".into(), number: Some(1258291.0) });
        assert_eq!((o.details["cpu"].as_str(), o.options[0].values[1].0.as_str(), o.themes[0].colors[1]), ("62 °C", "bits", (1, 2, 3)));
        assert!(o.read("detail cpu") && o.details.is_empty());
        assert_eq!((o.icons["cpu"], o.icons["exe:my app.exe"]), ('\u{f2db}', '\u{e745}'));
        assert_eq!((o.actions.len(), o.actions[0].label.as_str(), o.keep), (1, "Remove font", true));
        assert!(o.undo && o.reopen && !Output::default().undo);
        let npu = o.graphs[0].as_ref().unwrap();
        assert_eq!((npu.title.as_str(), npu.level, npu.color, o.graphs[1].as_ref().unwrap().color), ("NPU", 12.0, Some((0x7a, 0xd1, 0xc4)), None));
        assert!(o.read("graph 0") && o.graphs[0].is_none());
        assert!(o.read("data 1") && o.data[1].is_none());
        let long = "Abrir en una ventana con iconos";
        assert!(o.read(&format!("action window {long}")) && o.actions[1].label == long);
    }
    #[test] fn cells_change_together() {
        let mut o = Output::default();
        o.read("column A"); o.read("cell 1 x"); assert!(o.column.as_ref().unwrap().1.is_empty());
        o.read("show"); o.read("cell 2 y"); assert_eq!(o.column.as_ref().unwrap().1.len(), 1);
        o.read("show"); assert!(!o.column.as_ref().unwrap().1.contains_key(&1));
    }
    #[test] fn rejects_what_breaks_the_format_and_cleans_the_rest() {
        for line in ["data 9 a|b", "data x a|b", "data 0 a", "data 0 a|b|c", "data 0 a|b|NaN", "data 0 a|b|1|2", "graph 2 a|b|1", "graph 0 a|b", "graph 0 a|b|x", "graph 0 a|b|1|n|red", "graph 0 a|b|1|n|ffffff|z", "cell x y", "cell 5", "cell 5 a|b", "detail disk 1", "option a A|one=1", "option a A|x=1|y", "option a A|x y=1|z=2", "theme a A|B|ffffff", "icon cpu ab", "icon cpu \u{1b}", "icon cpu \u{4e2d}", "action Bad! x"] {
            assert!(!Output::default().read(line), "{line}");
        }
        assert_eq!(clean(" a\u{1b}[31m\u{202e}\u{4e2d}ñ ", 20), "a?[31m??ñ");
        assert!(valid_id("disk-2") && !valid_id("Disk") && !valid_id("a/b") && !valid_id("") && !valid_id("-a") && !valid_id(".."));
    }
}
