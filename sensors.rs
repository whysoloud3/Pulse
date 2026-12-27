use crate::metrics::{system_tool, Num, Sample, GB};
use libloading::Library;
use std::{
    ffi::c_void,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Stdio},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::*, Foundation::*, Storage::FileSystem::*, UI::Input::*,
};
type Dev = *mut c_void;
type Simple = unsafe extern "C" fn() -> i32;
#[repr(C)]
#[derive(Default)]
struct Memory {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}
pub struct Nvidia {
    lib: Library,
    dev: Dev,
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            if let Ok(f) = self.lib.get::<Simple>(b"nvmlShutdown\0") {
                f();
            }
        }
    }
}
impl Nvidia {
    pub fn new(name: &str) -> Option<Self> {
        unsafe {
            if !name.to_ascii_lowercase().contains("nvidia") {
                return None;
            }
            let lib = Library::new(
                std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
                    .join(r"System32\nvml.dll"),
            )
            .ok()?;
            if lib.get::<Simple>(b"nvmlInit_v2\0").ok()?() != 0 {
                return None;
            }
            let mut nv = Self {
                lib,
                dev: null_mut(),
            };
            let get = nv
                .lib
                .get::<unsafe extern "C" fn(u32, *mut Dev) -> i32>(
                    b"nvmlDeviceGetHandleByIndex_v2\0",
                )
                .ok()?;
            let identify = nv
                .lib
                .get::<unsafe extern "C" fn(Dev, *mut u8, u32) -> i32>(b"nvmlDeviceGetName\0")
                .ok()?;
            for i in 0..32 {
                let mut dev = null_mut();
                if get(i, &mut dev) != 0 {
                    break;
                }
                let mut buf = [0u8; 128];
                if identify(dev, buf.as_mut_ptr(), 128) == 0
                    && String::from_utf8_lossy(&buf)
                        .trim_matches('\0')
                        .eq_ignore_ascii_case(name)
                {
                    if !nv.dev.is_null() {
                        return None;
                    }
                    nv.dev = dev;
                }
            }
            (!nv.dev.is_null()).then_some(nv)
        }
    }
    pub fn read(&self, s: &mut Sample) {
        unsafe {
            if let Ok(f) = self
                .lib
                .get::<unsafe extern "C" fn(Dev, u32, *mut u32) -> i32>(
                    b"nvmlDeviceGetTemperature\0",
                )
            {
                let mut t = 0;
                if f(self.dev, 0, &mut t) == 0 && t < 150 {
                    s.gpu_temp = Some(t as f64)
                }
            }
            if let Ok(f) = self
                .lib
                .get::<unsafe extern "C" fn(Dev, *mut Memory) -> i32>(
                    b"nvmlDeviceGetMemoryInfo_v2\0",
                )
            {
                let mut m = Memory {
                    version: (2 << 24) | std::mem::size_of::<Memory>() as u32,
                    ..Default::default()
                };
                if f(self.dev, &mut m) == 0 && m.total > 0 && m.free <= m.total && m.used <= m.total
                {
                    s.vram = Some(m.total as f64 / GB);
                    s.used = Some(m.used as f64 / GB);
                    s.free = Some(m.free as f64 / GB);
                    s.reserved = Some(m.reserved as f64 / GB)
                }
            }
        }
    }
}
// Only query named CPU/GPU sensors. ACPI chassis zones are not CPU readings.
pub struct Monitor(Child, BufReader<ChildStdout>);
impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Monitor {
    pub fn new() -> Option<Self> {
        let mut child = system_tool(r"WindowsPowerShell\v1.0\powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                include_str!("temperature.ps1"),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut r = BufReader::new(child.stdout.take()?);
        let mut line = String::new();
        r.read_line(&mut line).ok()?;
        if line.trim() != "ready" {
            let _ = child.wait();
            return None;
        }
        Some(Self(child, r))
    }
    pub fn read(&mut self, s: &mut Sample) -> Option<()> {
        self.0.stdin.as_mut()?.write_all(b"read\n").ok()?;
        let mut line = String::new();
        self.1.read_line(&mut line).ok()?;
        let values: serde_json::Value = serde_json::from_str(&line).ok()?;
        let temp = |k: &str| -> Num { values[k].as_f64().filter(|n| (-40.0..150.0).contains(n)) };
        s.cpu_temp = temp("cpu");
        if s.gpu_temp.is_none()
            && !s.gpu.is_empty()
            && values["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(&s.gpu))
        {
            s.gpu_temp = temp("gpu")
        }
        Some(())
    }
}
pub fn hid(j: &mut serde_json::Value) {
    unsafe {
        if !j.is_object() {
            return;
        }
        let mut count = 0;
        let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
        if GetRawInputDeviceList(null_mut(), &mut count, size) != 0 || count > 1024 {
            return;
        }
        let mut devices = vec![std::mem::zeroed::<RAWINPUTDEVICELIST>(); count as usize];
        let got = GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, size);
        if got == u32::MAX {
            return;
        }
        let mut groups = [Vec::<String>::new(), vec![]];
        for d in devices.into_iter().take(got as usize) {
            if d.dwType != RIM_TYPEMOUSE && d.dwType != RIM_TYPEKEYBOARD {
                continue;
            }
            let mut path = [0u16; 1024];
            let mut n = 1024;
            if GetRawInputDeviceInfoW(d.hDevice, RIDI_DEVICENAME, path.as_mut_ptr().cast(), &mut n)
                == u32::MAX
                || n >= 1024
            {
                continue;
            }
            let handle = CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null_mut(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut buf = [0u16; 128];
            let ok = HidD_GetProductString(handle, buf.as_mut_ptr().cast(), 256);
            CloseHandle(handle);
            if ok == 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&buf)
                .trim_matches('\0')
                .trim()
                .to_owned();
            if name.is_empty()
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "usb device" | "usb input device" | "hid device"
                )
            {
                continue;
            }
            let group = &mut groups[d.dwType as usize];
            if !group.contains(&name) {
                group.push(name)
            }
        }
        for (k, names) in ["mouse", "keyboard"].into_iter().zip(groups) {
            if !names.is_empty() {
                let base = j[k].as_str().unwrap_or_default();
                let extra = names
                    .into_iter()
                    .filter(|n| !base.contains(n))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !extra.is_empty() {
                    j[k] = serde_json::Value::String(if base.is_empty() {
                        extra
                    } else {
                        format!("{base} · {extra}")
                    })
                }
            }
        }
    }
}
