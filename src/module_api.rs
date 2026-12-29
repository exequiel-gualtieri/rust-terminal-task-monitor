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
const MAX_DRAWINGS: usize = 256;
const MAX_CELLS: usize = 4096;
/// Sets of drawn characters, from small to large, and the graphs that can use them.
const SIZES: usize = 3;
const GLYPHS: usize = 64;
/// Cells that a module draws dot by dot, and how many of them a character can take in each direction.
const MAX_TILES: usize = 128;
const FIGURE: usize = 6;
/// What fits in the detailed view of a module.
const MAX_CHARTS: usize = 4;
const MAX_FACTS: usize = 32;
const MAX_CARDS: usize = 6;
const MAX_GROUPS: usize = 4;
/// Facts of each group: the first eight go in the first one, and so on.
pub const GROUP: usize = MAX_FACTS / MAX_GROUPS;
const MAX_BARS: usize = 64;
const PLACES: [&str; 4] = ["cpu", "gpu", "ram", "modules"];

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
/// A history for the detailed view: levels from 0 to 100, from the oldest to the latest, and what each one means.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart { pub title: String, pub value: String, pub axis: Vec<String>, pub labels: Vec<String>, pub bars: Vec<(f64, Mark)>, pub legend: Vec<String>, pub trend: Vec<f64> }
/// The most important of the detailed view: a title, a line that stands out and another one, or a bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight { pub title: String, pub first: String, pub second: String, pub level: Option<f64> }
/// Kind of a bar: normal, `+` or `-`. The legend says what they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark { Plain, Plus, Minus }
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
/// A character drawn by a module with square dots, two per cell in height. Each row has its first dot in the highest bit.
/// For the ASCII style it has text instead, one character per cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glyph { pub width: usize, pub rows: Vec<u16>, pub text: Vec<Vec<char>> }
impl Glyph {
    /// Lines it takes. Dots have one of margin above and below.
    pub fn height(&self) -> usize { if self.text.is_empty() { (self.rows.len() + 2).div_ceil(2) } else { self.text.len() } }
}

/// A cell drawn dot by dot: 16 for each row, the left one in the highest bit.
pub type Tile = [u16; 32];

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
    pub icons: HashMap<String, Icon>,
    /// Icons that the module brings, by name.
    pub drawings: HashMap<String, Dots>,
    /// The one of the module itself.
    pub symbol: Option<Icon>,
    /// Left end, right end and separator to draw titles and keys as labels.
    pub label: Option<[char; 3]>,
    /// Corners of the boxes: top left, top right, bottom left and bottom right.
    pub corners: Option<[char; 4]>,
    /// Drawings for the large values, by size, and the graphs that show them.
    pub glyphs: [HashMap<char, Glyph>; SIZES],
    pub ascii: [HashMap<char, Glyph>; SIZES],
    /// Cells for the large values, by name, and which of them make each character, by rows.
    pub tiles: Vec<(String, Tile)>,
    pub figures: [HashMap<char, Vec<Vec<Option<usize>>>>; SIZES],
    pub large: Vec<String>,
    /// Light behind the large values, up to 100. 0: none.
    pub glow: u8,
    /// Detailed view, like the one of the CPU. Without any of these there is none.
    pub charts: Vec<Option<Chart>>,
    pub facts: Vec<Option<(String, String)>>,
    pub cards: Vec<Option<Highlight>>,
    /// Titles for the facts. Without them, they are a single table.
    pub groups: Vec<Option<String>>,
    pub actions: Vec<Action>,
    pub note: String,
    /// The module may end: what it said still counts.
    pub keep: bool,
    /// Turning it off needs a last call, to undo something that outlives the program.
    pub undo: bool,
    pub next_cells: Cells,
    /// Changes with each reading, even if the values are the same.
    pub readings: u64,
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.as_bytes()[0].is_ascii_lowercase() && !id.ends_with('-')
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// Value of a setting: it travels in dotop.ini and in the arguments of the module.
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
/// One symbol of ordinary text that takes one cell: arrows, technical signs, lines, shapes and others. Not those that
/// Windows draws as a wide emoji. Or one of the private area: only ours are shown.
fn symbol(text: &str) -> Option<char> {
    const WIDE: [char; 48] = ['\u{231a}', '\u{231b}', '\u{23e9}', '\u{23ea}', '\u{23eb}', '\u{23ec}', '\u{23f0}', '\u{23f3}', '\u{25fd}', '\u{25fe}', '\u{2614}', '\u{2615}', '\u{2648}', '\u{2649}', '\u{264a}', '\u{264b}',
        '\u{264c}', '\u{264d}', '\u{264e}', '\u{264f}', '\u{2650}', '\u{2651}', '\u{2652}', '\u{2653}', '\u{267f}', '\u{2693}', '\u{26a1}', '\u{26aa}', '\u{26ab}', '\u{26bd}', '\u{26be}', '\u{26c4}',
        '\u{26c5}', '\u{26ce}', '\u{26d4}', '\u{26ea}', '\u{26f2}', '\u{26f3}', '\u{26f5}', '\u{26fa}', '\u{26fd}', '\u{2705}', '\u{270a}', '\u{270b}', '\u{2728}', '\u{274c}', '\u{2753}', '\u{2757}'];
    let mut chars = text.chars();
    let ch = chars.next().filter(|c| matches!(c, '\u{2190}'..='\u{26ff}' | '\u{e000}'..='\u{f8ff}') && !WIDE.contains(c))?;
    chars.next().is_none().then_some(ch)
}
/// What goes before a name: a character, or a drawing of the module as "@name".
#[derive(Clone, Debug, PartialEq)]
pub enum Icon { Char(char), Drawing(String) }
impl Icon {
    fn read(text: &str) -> Option<Self> {
        if let Some(name) = text.strip_prefix('@') { return valid_id(name).then(|| Self::Drawing(name.into())); }
        symbol(text).map(Self::Char)
    }
}
/// The dots of a drawing in the two cells of an icon, one number per row with the left one in the highest bit.
pub type Dots = [u32; 32];
/// Rows in hexadecimal, from the top: 24 of 24 dots, or 12 of 12, which are drawn twice as large. They go where our icons
/// have theirs, with the space before the name and above and below.
fn drawing(hex: &str) -> Option<Dots> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let size = match hex.len() { 144 => 24, 36 => 12, _ => return None };
    let mut dots = [0; 32];
    for y in 0..24 {
        let row = y * size / 24 * (size / 4);
        let bits = u32::from_str_radix(&hex[row..row + size / 4], 16).ok()?;
        dots[4 + y] = if size == 24 { bits << 8 } else { (0..12).filter(|x| bits >> (11 - x) & 1 == 1).fold(0, |all, x| all | 3 << (30 - x * 2)) };
    }
    Some(dots)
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
                let Some(ch) = Icon::read(text) else { return false };
                if key.len() > 64 { return false; }
                if self.icons.len() < MAX_ICONS { self.icons.insert(key.to_lowercase(), ch); }
            }
            "symbol" => { let Some(ch) = Icon::read(rest) else { return false }; self.symbol = Some(ch); }
            "drawing" => {
                let Some((name, dots)) = rest.split_once(' ').and_then(|(n, d)| Some((valid_id(n).then_some(n)?, drawing(d)?))) else { return false };
                if self.drawings.len() < MAX_DRAWINGS || self.drawings.contains_key(name) { self.drawings.insert(name.into(), dots); }
            }
            "label" => {
                if rest.is_empty() { self.label = None; return true; }
                let Some(Ok(ends)) = rest.split(' ').map(symbol).collect::<Option<Vec<_>>>().map(<[char; 3]>::try_from) else { return false };
                self.label = Some(ends);
            }
            "corners" => {
                if rest.is_empty() { self.corners = None; return true; }
                let Some(Ok(all)) = rest.split(' ').map(symbol).collect::<Option<Vec<_>>>().map(<[char; 4]>::try_from) else { return false };
                self.corners = Some(all);
            }
            "detail" => {
                let (key, text) = rest.split_once(' ').unwrap_or((rest, ""));
                if !matches!(key, "cpu" | "gpu" | "ram") { return false; }
                if text.is_empty() { self.details.remove(key); } else { self.details.insert(key.into(), clean(text, 24)); }
            }
            "tile" => return self.read_tile(rest).is_some(),
            "figure" => return self.read_figure(rest).is_some(),
            "glyph" => return self.read_glyph(rest).is_some(),
            "ascii" => return self.read_ascii(rest).is_some(),
            "large" => {
                let places: Vec<_> = rest.split_whitespace().map(str::to_owned).collect();
                if places.iter().any(|p| !PLACES.contains(&p.as_str())) { return false; }
                self.large = places;
            }
            "glow" => { let Some(n) = rest.parse().ok().filter(|n| *n <= 100) else { return false }; self.glow = n; }
            "chart" => return self.read_chart(rest).is_some(),
            "trend" => {
                let Some((slot, values)) = rest.split_once(' ') else { return false };
                let Some(values) = values.split(',').map(percent).collect::<Option<Vec<_>>>().filter(|v| v.len() <= MAX_BARS) else { return false };
                let Some(Some(chart)) = slot.parse::<usize>().ok().and_then(|n| self.charts.get_mut(n)) else { return false };
                chart.trend = values;
            }
            "card" => {
                let (slot, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                let Some(slot) = slot.parse::<usize>().ok().filter(|n| *n < MAX_CARDS) else { return false };
                let card = if rest.is_empty() { None } else {
                    let parts: Vec<&str> = rest.split('|').collect();
                    let level = match parts.get(3) { Some(n) => match percent(n) { Some(n) => Some(n), None => return false }, None => None };
                    if !(3..=4).contains(&parts.len()) { return false; }
                    Some(Highlight { title: clean(parts[0], 24), first: clean(parts[1], 40), second: clean(parts[2], 40), level })
                };
                if self.cards.len() <= slot { self.cards.resize(slot + 1, None); }
                self.cards[slot] = card;
            }
            "group" => {
                let (slot, title) = rest.split_once(' ').unwrap_or((rest, ""));
                let Some(slot) = slot.parse::<usize>().ok().filter(|n| *n < MAX_GROUPS) else { return false };
                if self.groups.len() <= slot { self.groups.resize(slot + 1, None); }
                self.groups[slot] = Some(clean(title, 24)).filter(|t| !t.is_empty());
            }
            "fact" => {
                let (slot, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                let Some(slot) = slot.parse::<usize>().ok().filter(|n| *n < MAX_FACTS) else { return false };
                let fact = if rest.is_empty() { None } else { let Some((label, value)) = rest.split_once('|') else { return false }; Some((clean(label, 24), clean(value, 24))) };
                if self.facts.len() <= slot { self.facts.resize(slot + 1, None); }
                self.facts[slot] = fact;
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
    /// "name rows", with 128 hexadecimal digits: four for each row, from the top.
    fn read_tile(&mut self, text: &str) -> Option<()> {
        let (name, hex) = text.split_once(' ').filter(|(n, h)| valid_id(n) && h.len() == 128 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let mut tile = [0; 32];
        for (i, row) in tile.iter_mut().enumerate() { *row = u16::from_str_radix(&hex[i * 4..i * 4 + 4], 16).ok()?; }
        match self.tiles.iter_mut().find(|t| t.0 == name) {
            Some(old) => old.1 = tile,
            None => if self.tiles.len() < MAX_TILES { self.tiles.push((name.into(), tile)); }
        }
        Some(())
    }
    /// "size character name,name,-/name,-,name": cells already sent, or `-` for an empty one. All the rows have the same width.
    fn read_figure(&mut self, text: &str) -> Option<()> {
        let (size, text) = text.split_once(' ')?;
        let size = size.parse::<usize>().ok().filter(|n| *n < SIZES)?;
        let (name, rest) = text.split_once(' ')?;
        let mut name = name.chars();
        let (ch, None) = (name.next()?, name.next()) else { return None };
        let cell = |n: &str| if n == "-" { Some(None) } else { self.tiles.iter().position(|t| t.0 == n).map(Some) };
        let rows: Vec<Vec<_>> = rest.split('/').map(|r| r.split(',').map(cell).collect::<Option<_>>()).collect::<Option<_>>()?;
        if rows.len() > FIGURE || !(1..=FIGURE).contains(&rows[0].len()) || rows.iter().any(|r| r.len() != rows[0].len()) { return None; }
        let set = &mut self.figures[size];
        if set.len() < GLYPHS || set.contains_key(&ch) { set.insert(ch, rows); }
        Some(())
    }
    /// "size character row/row/row", with `#` for each dot and `.` for each gap.
    fn read_glyph(&mut self, text: &str) -> Option<()> {
        let mut parts = text.split(' ');
        let size = parts.next()?.parse::<usize>().ok().filter(|n| *n < SIZES)?;
        let mut name = parts.next()?.chars();
        let (ch, None) = (name.next()?, name.next()) else { return None };
        let drawing: Vec<&str> = parts.next()?.split('/').collect();
        let width = drawing[0].len();
        if parts.next().is_some() || !(1..=12).contains(&width) || drawing.len() > 12 || drawing.iter().any(|r| r.len() != width) { return None; }
        let rows = drawing.iter().map(|r| r.bytes().try_fold(0, |bits, b| match b { b'#' => Some(bits << 1 | 1), b'.' => Some(bits << 1), _ => None })).collect::<Option<_>>()?;
        let set = &mut self.glyphs[size];
        if set.len() < GLYPHS || set.contains_key(&ch) { set.insert(ch, Glyph { width, rows, ..Glyph::default() }); }
        Some(())
    }
    pub fn has_view(&self) -> bool { self.charts.iter().any(Option::is_some) || self.cards.iter().any(Option::is_some) || self.facts.iter().any(Option::is_some) }
    /// "slot title|value|top,...,bottom|label,label|40,50+,60-|normal,plus,minus". Only the slot: it goes away.
    fn read_chart(&mut self, text: &str) -> Option<()> {
        let (slot, rest) = text.split_once(' ').unwrap_or((text, ""));
        let slot = slot.parse::<usize>().ok().filter(|n| *n < MAX_CHARTS)?;
        let chart = if rest.is_empty() { None } else {
            let mut parts = rest.split('|');
            let (title, value) = (clean(parts.next()?, 24), clean(parts.next()?, 40));
            let list = |text: &str, most: usize, long: usize| text.split(',').filter(|t| !t.trim().is_empty()).take(most).map(|t| clean(t, long)).collect::<Vec<_>>();
            let axis = list(parts.next()?, 5, 6);
            let labels = list(parts.next()?, 9, 12);
            let bars: Vec<_> = parts.next()?.split(',').map(|b| {
                let (n, mark) = if let Some(n) = b.strip_suffix('+') { (n, Mark::Plus) } else if let Some(n) = b.strip_suffix('-') { (n, Mark::Minus) } else { (b, Mark::Plain) };
                Some((percent(n)?, mark))
            }).collect::<Option<_>>()?;
            let legend = list(parts.next().unwrap_or(""), 3, 16);
            if parts.next().is_some() || bars.len() > MAX_BARS { return None; }
            Some(Chart { title, value, axis, labels, bars, legend, trend: Vec::new() })
        };
        if self.charts.len() <= slot { self.charts.resize(slot + 1, None); }
        self.charts[slot] = chart;
        Some(())
    }
    /// "size character row,row,row", with the characters as they are. Short rows end in blanks.
    fn read_ascii(&mut self, text: &str) -> Option<()> {
        let (size, rest) = text.split_once(' ')?;
        let size = size.parse::<usize>().ok().filter(|n| *n < SIZES)?;
        let ch = rest.chars().next()?;
        let mut rows: Vec<Vec<char>> = rest[ch.len_utf8()..].strip_prefix(' ')?.split(',').map(|r| r.chars().collect()).collect();
        let width = rows.iter().map(Vec::len).max()?;
        if !(1..=12).contains(&width) || rows.len() > 8 || rows.iter().flatten().any(|c| !matches!(c, ' '..='~')) { return None; }
        for row in &mut rows { row.resize(width, ' '); }
        let set = &mut self.ascii[size];
        if set.len() < GLYPHS || set.contains_key(&ch) { set.insert(ch, Glyph { width, text: rows, ..Glyph::default() }); }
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
            "glyph 0 1 .#/##/.#", "chart 0 Day|80%|100%,50%|0:00,12:00|40,50+,60-|battery,plugged,saver", "trend 0 40,45,50", "card 1 Energy|48 Wh|of 52|92", "group 0 Battery", "fact 2 Cycles|213", "ascii 0 7 _,  |,  |", "large cpu modules", "icon cpu \u{f2db}", "icon exe:My App.exe \u{e745}", "action install Install font", "action install Remove font", "note Done", "undo", "reopen", "keep", "future thing"] {
            assert!(o.read(line), "{line}");
        }
        assert_eq!(o.name.as_ref().unwrap()[1], "Disco");
        assert_eq!((o.data[0].as_ref().unwrap().level, o.data[1].as_ref().unwrap().level), (None, Some(40.0)));
        assert_eq!(o.column.as_ref().unwrap().1[&7], CellText { text: "1.2 MiB".into(), number: Some(1258291.0) });
        assert_eq!((o.details["cpu"].as_str(), o.options[0].values[1].0.as_str(), o.themes[0].colors[1]), ("62 °C", "bits", (1, 2, 3)));
        assert_eq!((&o.glyphs[0][&'1'], o.large.len()), (&Glyph { width: 2, rows: vec![1, 3, 1], text: vec![] }, 2));
        assert_eq!((&o.ascii[0][&'7'].text, o.ascii[0][&'7'].height()), (&vec![vec!['_', ' ', ' '], vec![' ', ' ', '|'], vec![' ', ' ', '|']], 3));
        let day = o.charts[0].as_ref().unwrap();
        assert_eq!((day.bars[1], day.bars[2], day.axis[1].as_str(), day.labels.len(), day.legend[1].as_str()), ((50.0, Mark::Plus), (60.0, Mark::Minus), "50%", 2, "plugged"));
        assert_eq!((day.trend.len(), o.cards[1].as_ref().unwrap().level, o.groups[0].as_deref()), (3, Some(92.0), Some("Battery")));
        assert!(o.read("card 1") && o.facts[2] == Some(("Cycles".into(), "213".into())) && o.has_view() && o.read("fact 2") && o.has_view() && o.read("chart 0") && !o.has_view());
        assert!(o.read("large") && o.large.is_empty());
        assert!(o.read("detail cpu") && o.details.is_empty());
        assert!(o.read("label \u{e0b6} \u{e0b4} \u{e0b0}") && o.label == Some(['\u{e0b6}', '\u{e0b4}', '\u{e0b0}']) && !o.read("label a b c") && !o.read("label \u{e0b6}") && o.read("label") && o.label.is_none());
        assert!(o.read("symbol \u{e908}") && o.symbol == Some(Icon::Char('\u{e908}')) && !o.read("symbol ab") && !o.read("symbol \u{26a1}") && !o.read("symbol @A") && o.read("symbol @cat") && o.symbol == Some(Icon::Drawing("cat".into())));
        assert!(o.read(&format!("drawing cat {}", "800001".repeat(24))) && o.drawings["cat"][..5] == [0, 0, 0, 0, 0x8000_0100] && o.drawings["cat"][27] == 0x8000_0100 && o.drawings["cat"][28] == 0);
        assert!(o.read(&format!("drawing cat 801{}", "000".repeat(11))) && o.drawings["cat"][4..7] == [0xc000_0300, 0xc000_0300, 0]);
        let tile = "0001".repeat(31) + "8000";
        assert!(o.read(&format!("tile a {tile}")) && o.read("figure 1 7 a,-/-,a") && (o.tiles[0].1[0], o.tiles[0].1[31]) == (1, 0x8000));
        assert_eq!(o.figures[1][&'7'], [[Some(0), None], [None, Some(0)]]);
        assert!(o.read("glow 40") && o.glow == 40);
        for bad in ["glow", "glow 101", "glow -1", "tile a", "tile a 12", &format!("tile A {tile}"), &format!("tile a {tile}0"), "figure 0 7", "figure 7 a", "figure 3 7 a", "figure 0 7 b", "figure 0 77 a", "figure 0 7 a,a/a", "figure 0 7 a,a,a,a,a,a,a", "figure 0 7 a/a/a/a/a/a/a"] { assert!(!o.read(bad), "{bad}"); }
        for bad in ["drawing cat", "drawing cat 12", "drawing Cat 000000000000000000000000000000000000", "drawing cat 00000000000000000000000000000000000g"] { assert!(!o.read(bad), "{bad}"); }
        assert!(o.read("corners ╭ ╮ ╰ ╯") && o.corners == Some(['╭', '╮', '╰', '╯']) && !o.read("corners ╭") && !o.read("corners a b c d") && o.read("corners") && o.corners.is_none());
        assert_eq!((&o.icons["cpu"], &o.icons["exe:my app.exe"]), (&Icon::Char('\u{f2db}'), &Icon::Char('\u{e745}')));
        assert_eq!((o.actions.len(), o.actions[0].label.as_str(), o.keep), (1, "Remove font", true));
        assert!(o.undo && !Output::default().undo);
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
        for line in ["data 9 a|b", "data x a|b", "data 0 a", "data 0 a|b|c", "data 0 a|b|NaN", "data 0 a|b|1|2", "graph 2 a|b|1", "graph 0 a|b", "graph 0 a|b|x", "graph 0 a|b|1|n|red", "graph 0 a|b|1|n|ffffff|z", "cell x y", "cell 5", "cell 5 a|b", "detail disk 1", "option a A|one=1", "option a A|x=1|y", "option a A|x y=1|z=2", "theme a A|B|ffffff", "glyph 3 1 #", "glyph 0 12 #", "glyph 0 1 #/##", "glyph 0 1 x", "glyph 0 1 ", "glyph 0 1", "glyph 0 1 # #", "chart 4 a|b|c|d|1", "chart 0 a|b|c|d", "chart 0 a|b|c|d|1,x", "chart 0 a|b|c|d|1|e|f", "trend 0 1", "card 6 a|b|c", "card 0 a|b", "card 0 a|b|c|x", "group 4 a", "fact 32 a|b", "fact 0 a", "ascii 3 1 |", "ascii 0 1", "ascii 0 12 |", "ascii 0 1 ", "ascii 0 1 \u{e9}", "large disk", "icon cpu ab", "icon cpu \u{1b}", "icon cpu \u{4e2d}", "action Bad! x"] {
            assert!(!Output::default().read(line), "{line}");
        }
        assert_eq!(clean(" a\u{1b}[31m\u{202e}\u{4e2d}ñ ", 20), "a?[31m??ñ");
        assert!(valid_id("disk-2") && !valid_id("Disk") && !valid_id("a/b") && !valid_id("") && !valid_id("-a") && !valid_id(".."));
    }
}
