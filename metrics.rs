use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use sysinfo::System;
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Graphics::{Dxgi::*, Gdi::*},
        NetworkManagement::IpHelper::*,
        System::Performance::*,
    },
};
pub type Num = Option<f64>;
pub const GB: f64 = 1073741824.;
pub const NA: &str = "Недоступно";
pub fn system_tool(name: &str) -> Command {
    let mut c = Command::new(
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
            .join("System32")
            .join(name),
    );
    c.creation_flags(0x08000000);
    c
}
static HAS_MONITOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn inventory() -> serde_json::Value {
    let mut j: serde_json::Value = system_tool(r"WindowsPowerShell\v1.0\powershell.exe")
        .args([
            "-NoLogo",
            "-NonInteractive",
            "-NoProfile",
            "-Command",
            include_str!("inventory.ps1"),
        ])
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or_default();
    HAS_MONITOR.store(
        j["sensors"].as_bool() == Some(true),
        std::sync::atomic::Ordering::Release,
    );
    crate::sensors::hid(&mut j);
    j
}
#[derive(Default, Debug, Clone)]
pub struct Drive {
    pub id: String,
    pub free: f64,
    pub total: f64,
    pub busy: Num,
}
#[derive(Default, Debug, Clone)]
pub struct Sample {
    pub cpu: String,
    pub cores: Option<usize>,
    pub threads: usize,
    pub freq: Num,
    pub cpu_temp: Num,
    pub gpu_temp: Num,
    pub free: Num,
    pub reserved: Num,
    pub usage: Num,
    pub gpu: String,
    pub vram: Num,
    pub used: Num,
    pub load: Num,
    pub ram: f64,
    pub avail: f64,
    pub adapter: String,
    pub down: Num,
    pub up: Num,
    pub disks: Vec<Drive>,
    pub monitors: Vec<String>,
    pub monitor_ids: Vec<String>,
    pub uptime: u64,
}
fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|v| *v == 0).next().unwrap_or_default())
        .trim()
        .to_owned()
}
fn gpu() -> Option<(String, f64, String)> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..32)
            .map_while(|i| f.EnumAdapters1(i).ok())
            .filter_map(|a| a.GetDesc1().ok())
            .filter(|d| d.Flags & 2 == 0)
            .max_by_key(|d| d.DedicatedVideoMemory)
            .map(|d| {
                (
                    wide(&d.Description),
                    d.DedicatedVideoMemory as f64 / GB,
                    format!(
                        "luid_0x{:08x}_0x{:08x}",
                        d.AdapterLuid.HighPart, d.AdapterLuid.LowPart
                    ),
                )
            })
    }
}
fn displays(ids: &mut Vec<String>) -> Vec<String> {
    unsafe {
        let mut out = vec![];
        for i in 0..32 {
            let mut dev = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as _,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(PCWSTR::null(), i, &mut dev, 0).as_bool() {
                break;
            }
            if dev.StateFlags & 1 == 0 {
                continue;
            }
            let mut mode = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as _,
                ..Default::default()
            };
            let n = PCWSTR(dev.DeviceName.as_ptr());
            let mut mon = DISPLAY_DEVICEW {
                cb: dev.cb,
                ..Default::default()
            };
            EnumDisplayDevicesW(n, 0, &mut mon, 0).ok().ok();
            ids.push(
                wide(&mon.DeviceID)
                    .split('\\')
                    .nth(1)
                    .unwrap_or("")
                    .to_uppercase(),
            );
            let mut name = wide(&mon.DeviceString);
            if name.is_empty() || name.starts_with("Generic") || name.contains("универсальный")
            {
                name = format!("Монитор {}", out.len() + 1)
            }
            if EnumDisplaySettingsW(n, ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
                name += &format!("  ·  {} × {}", mode.dmPelsWidth, mode.dmPelsHeight);
                if mode.dmDisplayFrequency > 1 {
                    name += &format!("  ·  {} Гц", mode.dmDisplayFrequency)
                } else {
                    name += "  ·  Гц недоступны"
                }
            }
            out.push(name)
        }
        out
    }
}
struct Counters {
    q: isize,
    h: [isize; 4],
}
impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            if self.q != 0 {
                PdhCloseQuery(self.q);
            }
        }
    }
}
impl Counters {
    fn open() -> Self {
        unsafe {
            let mut c = Self { q: 0, h: [0; 4] };
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut c.q) == 0 {
                for (h, path) in c.h.iter_mut().zip([
                    r"\GPU Engine(*)\Utilization Percentage",
                    r"\GPU Adapter Memory(*)\Dedicated Usage",
                    r"\LogicalDisk(*)\% Idle Time",
                    r"\Processor Information(_Total)\% Processor Performance",
                ]) {
                    PdhAddEnglishCounterW(c.q, &HSTRING::from(path), 0, h);
                }
            }
            c
        }
    }
    fn freq(&self, base: Num) -> Num {
        unsafe {
            let mut val = PDH_FMT_COUNTERVALUE::default();
            if self.h[3] == 0
                || PdhGetFormattedCounterValue(
                    self.h[3],
                    PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000),
                    None,
                    &mut val,
                ) != 0
                || val.CStatus > 1
            {
                return None;
            }
            let ratio = val.Anonymous.doubleValue;
            (ratio.is_finite() && ratio > 0. && ratio < 500.).then_some(base? * ratio / 100.)
        }
    }
    fn values(&self, i: usize) -> Vec<(String, f64)> {
        unsafe {
            let mut size = 0;
            let mut count = 0;
            let handle = self.h[i];
            if handle == 0 {
                return vec![];
            }
            PdhGetFormattedCounterArrayW(handle, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 || size > 32_000_000 {
                return vec![];
            }
            // Keep the backing buffer aligned and alive while reading the embedded name pointers.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let p = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(handle, PDH_FMT_DOUBLE, &mut size, &mut count, Some(p))
                != 0
            {
                return vec![];
            }
            std::slice::from_raw_parts(p, count as usize)
                .iter()
                .filter(|x| x.FmtValue.CStatus <= 1 && !x.szName.is_null())
                .filter_map(|x| {
                    let v = x.FmtValue.Anonymous.doubleValue;
                    v.is_finite().then(|| {
                        (
                            x.szName
                                .to_string()
                                .unwrap_or_default()
                                .to_ascii_lowercase(),
                            v,
                        )
                    })
                })
                .collect()
        }
    }
}
fn engine(values: Vec<(String, f64)>, id: &str) -> Num {
    let mut totals = HashMap::new();
    for (name, v) in values {
        if let Some((_, tail)) = name.split_once(id) {
            if let Some((key, _)) = tail.split_once("_engtype_") {
                *totals.entry(key.to_owned()).or_insert(0.) += v
            }
        }
    }
    totals
        .into_values()
        .reduce(f64::max)
        .map(|v| v.clamp(0., 100.))
}
#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}
fn drives(idle: Vec<(String, f64)>) -> Vec<Drive> {
    unsafe {
        let mask = GetLogicalDrives();
        let mut out = vec![];
        for i in 0..26 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let id = format!("{}:", (65 + i as u8) as char);
            let root = HSTRING::from(format!("{id}\\"));
            if !matches!(GetDriveTypeW(root.as_ptr()), 2 | 3) {
                continue;
            }
            let (mut total, mut free) = (0, 0);
            GetDiskFreeSpaceExW(root.as_ptr(), std::ptr::null_mut(), &mut total, &mut free);
            let busy = idle
                .iter()
                .find(|(s, _)| s.eq_ignore_ascii_case(&id))
                .map(|(_, v)| (100. - v).clamp(0., 100.));
            out.push(Drive {
                id,
                free: free as f64 / GB,
                total: total as f64 / GB,
                busy,
            })
        }
        out
    }
}
type Net = (u32, u64, u64, Instant);
fn network(last: &mut Option<Net>, s: &mut Sample) {
    unsafe {
        let mut row = MIB_IF_ROW2::default();
        // Local route lookup. No packet is sent.
        if GetBestInterface(0x01010101, &mut row.InterfaceIndex) != 0
            || GetIfEntry2(&mut row).0 != 0
            || row.OperStatus.0 != 1
        {
            *last = None;
            return;
        }
        s.adapter = wide(&row.Description);
        let now = Instant::now();
        if let Some((idx, rx, tx, t)) =
            last.replace((row.InterfaceIndex, row.InOctets, row.OutOctets, now))
        {
            let dt = now.duration_since(t).as_secs_f64();
            if idx == row.InterfaceIndex && dt > 0. && dt < 16. {
                s.down = row.InOctets.checked_sub(rx).map(|n| n as f64 / dt);
                s.up = row.OutOctets.checked_sub(tx).map(|n| n as f64 / dt);
            }
        }
    }
}
pub type Latest = Arc<Mutex<Option<Sample>>>;
pub fn collect(tx: Latest) {
    let mut sys = System::new();
    let mut pdh = None;
    let mut last = None;
    let cores = sys.physical_core_count();
    let mut card = None;
    use crate::{platform::*, sensors::*};
    use std::sync::atomic::Ordering::*;
    let base = nominal();
    let mut asleep = true;
    let mut nv = None;
    let mut monitor: Option<Monitor> = None;
    let mut retry = Instant::now();
    let mut first = true;
    loop {
        let start = Instant::now();
        let hidden = HIDDEN.load(Acquire);
        if hidden != asleep {
            asleep = hidden;
            if hidden {
                nv = None;
                monitor = None;
            } else {
                card = gpu();
                pdh = Some(Counters::open());
                nv = card.as_ref().and_then(|c| Nvidia::new(&c.0));
                retry = Instant::now();
            }
        }
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let mut s = Sample {
            cores,
            threads: sys.cpus().len(),
            uptime: System::uptime(),
            ram: sys.total_memory() as f64 / GB,
            avail: sys.available_memory() as f64 / GB,
            ..Default::default()
        };
        if let Some(c) = sys.cpus().first() {
            s.cpu = c.brand().trim().to_string();
            if !first {
                s.usage = Some(sys.global_cpu_usage() as f64)
            }
        }
        if hidden {
            network(&mut last, &mut s);
            *tx.lock().unwrap() = Some(s);
            first = false;
            thread::park_timeout(Duration::from_secs(10));
            continue;
        }
        let Some(pdh) = pdh.as_ref() else { continue };
        let ok = pdh.q != 0 && unsafe { PdhCollectQueryData(pdh.q) } == 0;
        if let Some((name, total, id)) = &card {
            s.gpu = name.clone();
            s.vram = (*total > 0.).then_some(*total);
            if ok {
                s.used = pdh
                    .values(1)
                    .into_iter()
                    .find(|(k, _)| k.starts_with(id))
                    .map(|(_, v)| v / GB);
                if !first {
                    s.load = engine(pdh.values(0), id)
                }
            }
        }
        if !first && ok {
            s.freq = pdh.freq(base);
        }
        if let Some(api) = &nv {
            api.read(&mut s)
        }
        if s.free.is_none() {
            s.free = s
                .vram
                .zip(s.used)
                .and_then(|(t, u)| (t >= u).then_some(t - u))
        }
        if !hidden && HAS_MONITOR.load(Acquire) && monitor.is_none() && Instant::now() >= retry {
            monitor = Monitor::new();
            retry = Instant::now() + Duration::from_secs(60)
        }
        if let Some(m) = &mut monitor {
            if m.read(&mut s).is_none() {
                monitor = None
            }
        }
        s.disks = drives(if ok && !first { pdh.values(2) } else { vec![] });
        s.monitors = displays(&mut s.monitor_ids);
        network(&mut last, &mut s);
        *tx.lock().unwrap() = Some(s);
        first = false;
        let delay = PERIOD.load(Acquire);
        thread::park_timeout(
            Duration::from_millis(delay)
                .saturating_sub(start.elapsed())
                .max(Duration::from_millis(100)),
        );
    }
}
#[test]
fn busiest() {
    assert_eq!(
        engine(
            vec![
                ("pid1_luid_a_eng_0_engtype_3d".into(), 24.),
                ("pid2_luid_a_eng_0_engtype_3d".into(), 30.),
                ("pid1_luid_a_eng_1_engtype_copy".into(), 16.)
            ],
            "luid_a"
        ),
        Some(54.)
    );
    assert_eq!(engine(vec![], "luid_a"), None)
}
