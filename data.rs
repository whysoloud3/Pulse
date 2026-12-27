use crate::metrics::*;
pub type Row = (String, String);
pub fn val(s: &str) -> String {
    if s.trim().is_empty() {
        NA.into()
    } else {
        s.into()
    }
}
pub fn pct(n: Num) -> String {
    n.map_or(NA.into(), |x| format!("{x:.0} %"))
}
pub fn gb(n: Num) -> String {
    n.map_or(NA.into(), |x| format!("{x:.1} ГБ"))
}
pub fn rate(n: Num) -> String {
    n.map_or(NA.into(), |x| {
        if x >= 1e9 {
            format!("{:.2} ГБ/с", x / 1e9)
        } else if x >= 1e6 {
            format!("{:.2} МБ/с", x / 1e6)
        } else if x >= 1e3 {
            format!("{:.1} КБ/с", x / 1e3)
        } else {
            format!("{x:.0} Б/с")
        }
    })
}
pub fn ram(s: &Sample) -> Num {
    (s.ram > 0.).then(|| 100. * (1. - s.avail / s.ram))
}
pub fn series(s: &Sample) -> [Num; 5] {
    [s.usage, s.load, ram(s), s.down, s.up]
}
#[derive(Default)]
pub struct Info {
    pub names: [String; 4],
    pub values: [String; 4],
    pub foot: [(String, String); 4],
    pub system: Vec<Row>,
    pub devices: Vec<Row>,
    pub disks: Vec<Row>,
}
pub const HEAD: [&str; 4] = ["Процессор", "Видеокарта", "Оперативная память", "Сеть"];
impl Info {
    pub fn new(s: &Sample, j: &serde_json::Value) -> Self {
        let v = |k: &str| val(j[k].as_str().unwrap_or(""));
        let t = s.uptime;
        let mut disp = s.monitors.clone();
        for (d, id) in disp.iter_mut().zip(&s.monitor_ids) {
            if let (Some(name), Some((_, mode))) = (j["edid"][id].as_str(), d.split_once("  ·  "))
            {
                *d = format!("{name}  ·  {mode}");
            }
        }
        if disp.len() == 1 && v("monitor") != NA && !v("monitor").contains(", ") {
            let n = v("monitor").replace("Generic Monitor (", "");
            let n = n.trim_end_matches(')');
            if let Some((_, m)) = disp[0].split_once("  ·  ") {
                disp[0] = format!("{n}  ·  {m}")
            }
        }
        let mut devices: Vec<Row> = disp
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                (
                    if i == 0 {
                        "Монитор".into()
                    } else {
                        format!("Монитор {}", i + 1)
                    },
                    d,
                )
            })
            .collect();
        if devices.is_empty() {
            devices.push(("Монитор".into(), v("monitor")))
        }
        devices.extend([
            (
                "Клавиатура".into(),
                v("keyboard").replace("HID Keyboard Device", "Клавиатура HID"),
            ),
            (
                "Мышь".into(),
                v("mouse").replace("HID-compliant mouse", "HID-совместимая мышь"),
            ),
            ("Микрофон".into(), v("mic")),
            ("Звук".into(), v("audio")),
        ]);
        let disks = s
            .disks
            .iter()
            .map(|d| {
                let model = val(j["drives"][&d.id].as_str().unwrap_or(""));
                (
                    format!("{}  {}", d.id, model),
                    if d.total > 0. {
                        format!("Свободно {:.1} из {:.1} ГБ", d.free, d.total)
                    } else {
                        NA.into()
                    },
                )
            })
            .collect();
        let system = vec![
            (
                "Система".into(),
                format!("{}  {}", v("os"), j["ver"].as_str().unwrap_or("")),
            ),
            ("Сборка".into(), v("build")),
            (
                "Время работы".into(),
                if t == 0 {
                    NA.into()
                } else {
                    format!(
                        "{} д {:02} ч {:02} мин {:02} с",
                        t / 86400,
                        t / 3600 % 24,
                        t / 60 % 60,
                        t % 60
                    )
                },
            ),
            (
                "Плата".into(),
                v("board").replace("Micro-Star International Co., Ltd.", "MSI"),
            ),
        ];
        Self {
            names: [
                val(&s.cpu),
                val(&s.gpu),
                if s.ram > 0. {
                    j["physical"].as_f64().filter(|v| *v > 0.).map_or_else(
                        || format!("{:.1} ГБ всего", s.ram),
                        |v| {
                            format!(
                                "{:.1} ГБ установлено  ·  {:.1} ГБ для Windows",
                                v / GB,
                                s.ram
                            )
                        },
                    )
                } else {
                    NA.into()
                },
                val(&s.adapter),
            ],
            values: [pct(s.usage), pct(s.load), pct(ram(s)), String::new()],
            foot: [
                (
                    format!(
                        "Ядра  {}    Потоки  {}",
                        s.cores.map_or("—".into(), |n| n.to_string()),
                        if s.threads == 0 {
                            "—".into()
                        } else {
                            s.threads.to_string()
                        }
                    ),
                    s.freq.map_or(NA.into(), |x| format!("{x:.2} ГГц")),
                ),
                (
                    format!("Свободно  {}", gb(s.free)),
                    format!(
                        "VRAM  {} / {}",
                        gb(s.used),
                        gb(if s.reserved.is_some() {
                            s.vram
                        } else {
                            j["cards"][&s.gpu].as_f64().map(|v| v / GB).or(s.vram)
                        })
                    ),
                ),
                (
                    format!("Занято  {}", gb((s.ram > 0.).then_some(s.ram - s.avail))),
                    format!("Доступно  {}", gb((s.ram > 0.).then_some(s.avail))),
                ),
                (format!("↓  {}", rate(s.down)), format!("↑  {}", rate(s.up))),
            ],
            system,
            devices,
            disks,
        }
    }

    pub fn card(&self, s: &Sample, i: usize) -> String {
        if i < 4 {
            let mut r = format!(
                "{} — {}\r\n{}  {}  {}",
                HEAD[i], self.names[i], self.values[i], self.foot[i].0, self.foot[i].1
            );
            if i <= 1 {
                r += &format!(
                    "\r\nТемпература  {}",
                    temp(if i == 0 { s.cpu_temp } else { s.gpu_temp }).unwrap_or_else(|| NA.into())
                )
            }
            if i == 1 && s.reserved.is_some() {
                r += &format!("\r\nРезерв драйвера  {:.0} МБ", s.reserved.unwrap() * 1024.)
            }
            return r;
        }
        if i == 4 {
            return self
                .disks
                .iter()
                .zip(&s.disks)
                .map(|((id, space), d)| format!("{id}  {space}  Активность {}", pct(d.busy)))
                .collect::<Vec<_>>()
                .join("\r\n");
        }
        (if i == 5 { &self.system } else { &self.devices })
            .iter()
            .map(|(k, v)| format!("{k} — {v}"))
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    pub fn report(&self, s: &Sample) -> String {
        (0..7)
            .map(|i| self.card(s, i))
            .collect::<Vec<_>>()
            .join("\r\n\r\n")
    }
}
pub fn temp(n: Num) -> Option<String> {
    n.map(|t| format!("{t:.0} °C"))
}
#[test]
fn switch_units() {
    assert_eq!(rate(Some(999.)), "999 Б/с");
    assert_eq!(rate(Some(1000.)), "1.0 КБ/с");
    assert_eq!(rate(Some(1e9)), "1.00 ГБ/с");
    assert_eq!(rate(None), NA)
}
#[test]
fn report_missing() {
    let s = Sample::default();
    let info = Info::new(&s, &serde_json::Value::Null);
    let report = info.report(&s);
    assert!(report.contains("Недоступно"));
    assert!(!report.contains("0 %"));
    assert!(!report.contains("0.0 ГБ"));
    assert_eq!(rate(Some(1_500_000.)), "1.50 МБ/с");
}
