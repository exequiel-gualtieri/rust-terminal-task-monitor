//! The made-up battery monitor of the website. It speaks the same lines as the real module.
use crate::simulation::wave;
use crate::module_api::{Card, Output, Status, View};

/// A day of charge, plugged in or not, and ten minutes of power.
const DAY: &str = "54,85+,55,38,53+,98+,100+,100+,100+,100+,100+,100+,78,51,38,40+,88+,89+,98+,74,57,40,61+,92+";
const POWER: &str = "30,43,42,34,35,48,58,52,41,41,52,56,44,31,30,38,38,23,21,23,22,20,17,14,17,19,19,19,17,20,34,33,25,27,77+,88+,84+,74+,76+,89+,94+,84+,72+,73+,82+,82+,68+,55+";
const HEALTH: &str = "100,100,99,98,98,96,95,93,92,90,88,87,86,84";
/// Average with the values around each one, as the real module does.
fn trend(values: &str, around: usize) -> String {
    let all: Vec<f64> = values.split(',').filter_map(|v| v.trim_end_matches('+').parse().ok()).collect();
    (0..all.len()).map(|i| { let near = &all[i.saturating_sub(around)..(i + around + 1).min(all.len())]; format!("{:.0}", near.iter().sum::<f64>() / near.len() as f64) }).collect::<Vec<_>>().join(",")
}
/// `on`: running, or only in the list to download. `sequence` changes with each reading.
pub fn battery(t: f64, sequence: u64, es: bool, on: bool) -> View {
    let mut output = Output::default();
    if on { for line in lines(t, es) { let right = output.read(&line); debug_assert!(right, "{line}"); } }
    output.readings = sequence;
    let about = ["Charge, power, health and the last day", "Carga, consumo, salud y el último día"].map(String::from);
    View { card: Card { id: "battery".into(), version: "1.0.0".into(), name: ["Battery monitor", "Monitor de batería"].map(String::from), about }, status: if on { Status::On } else { Status::Available }, local: false, update: None, chosen: vec![], output }
}
fn lines(t: f64, es: bool) -> Vec<String> {
    let tr = |en: &'static str, spanish: &'static str| if es { spanish } else { en };
    let watts = 32.0 + 6.0 * wave(t, 1.0);
    vec!["symbol \u{e908}".into(), format!("data 0 {}|92%  {}|92", tr("Charge", "Carga"), tr("8 min", "8 min")), format!("data 1 {}|{watts:.1} W|{:.0}", tr("Charging", "Cargando"), watts * 2.0),
        format!("card 0 {}|{}  (8 min)|{watts:.1} W  12.35 V  Li-ion", tr("State", "Estado"), tr("Charging", "Cargando")), format!("card 1 {}|48.2 / 52.4 Wh  (92%)||92", tr("Energy", "Energía")),
        format!("card 2 {}|92%  (52.4 / 57.0 Wh)|{}: 213", tr("Health", "Salud"), tr("Cycles", "Ciclos")), format!("card 3 {}|6.8 W {}|{} 7 h 42 min", tr("Real use", "Uso real"), tr("on average", "de media"), tr("Full lasts", "Llena dura")),
        format!("card 4 {}|{}|{}", tr("Energy mode", "Modo de energía"), tr("Best performance", "Máximo rendimiento"), tr("Saver: Off", "Ahorro: Desactivado")),
        format!("chart 0 {}|92%|100%,75%,50%,25%,0%|21:00,3:00,9:00,15:00,21:00|{DAY}|{}", tr("Charge, last 24 h", "Carga, últimas 24 h"), tr("on battery,plugged in", "con batería,enchufado")), format!("trend 0 {}", trend(DAY, 2)),
        format!("chart 1 {}|{watts:.1} W|50 W,25 W,0 W|-10 min,-5 min,{}|{POWER}|{}", tr("Power", "Potencia"), tr("now", "ahora"), tr("using,charging", "consumo,cargando")), format!("trend 1 {}", trend(POWER, 4)),
        format!("chart 2 {}|92%|100%,75%,50%|11/25,5/26,12/26|{HEALTH}", tr("Health by month", "Salud por meses")),
        format!("group 0 {}", tr("Energy", "Energía")), format!("group 1 {}", tr("Battery", "Batería")), format!("group 2 {}", tr("Power", "Potencia")),
        format!("fact 0 {}|48.2 Wh", tr("Charge now", "Carga actual")), format!("fact 1 {}|52.4 Wh", tr("Full charge", "Carga completa")), format!("fact 2 {}|8 min", tr("Full in", "Llena en")),
        format!("fact 8 {}|57.0 Wh", tr("Capacity when new", "Capacidad de fábrica")), format!("fact 9 {}|8.0%", tr("Wear", "Desgaste")), format!("fact 10 {}|213", tr("Charge cycles", "Ciclos de carga")),
        format!("fact 16 {}|{watts:.1} W", tr("Charging at", "Carga a")), format!("fact 17 {}|12.35 V", tr("Voltage", "Voltaje")), format!("fact 18 {}|{:.2} A", tr("Current", "Corriente"), watts / 12.35)]
}
