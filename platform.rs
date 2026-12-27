use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    ptr::null_mut,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::*},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
pub static QUIT: AtomicBool = AtomicBool::new(false);
pub static PERIOD: AtomicU64 = AtomicU64::new(1000);
pub static REFRESH: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
const EVENT: u32 = WM_APP + 307;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Pulse")
            .join("settings.json"),
    )
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Prefs {
    pub theme: usize,
    pub mist: bool,
    pub ms: u64,
    pub tray: bool,
}
impl Prefs {
    pub fn parse(j: Value) -> Self {
        let ms = j["interval_ms"].as_u64().unwrap_or(1000);
        Self {
            theme: j["theme"].as_u64().filter(|n| *n <= 2).unwrap_or(0) as _,
            mist: j["mist"].as_bool().unwrap_or(false),
            ms: if matches!(ms, 500 | 1000 | 2000 | 5000) {
                ms
            } else {
                1000
            },
            tray: j["close_to_tray"].as_bool().unwrap_or(true),
        }
    }
    pub fn load() -> Self {
        Self::parse(
            path()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
        )
    }
    fn json(self) -> Value {
        json!({"theme":self.theme,"mist":self.mist,"interval_ms":self.ms,"close_to_tray":self.tray})
    }
    pub fn save(self) -> Option<()> {
        let p = path()?;
        std::fs::create_dir_all(p.parent()?).ok()?;
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, self.json().to_string()).ok()?;
        std::fs::rename(tmp, p).ok()
    }
}
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP: &str = "PulseSystemMonitor";
fn command() -> Option<Vec<u16>> {
    Some(wide(&format!(
        "\"{}\"",
        std::env::current_exe().ok()?.to_str()?
    )))
}
pub fn startup() -> bool {
    unsafe {
        let Some(cmd) = command() else { return false };
        let mut buf = [0u16; 16384];
        let mut len = 32768;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(APP).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        ) == 0
            && buf.get(..len as usize / 2) == Some(cmd.as_slice())
    }
}
pub fn set_startup(on: bool) -> bool {
    unsafe {
        let Some(cmd) = command() else { return false };
        let mut key = null_mut();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            0,
            null_mut(),
            0,
            KEY_SET_VALUE,
            null_mut(),
            &mut key,
            null_mut(),
        ) != 0
        {
            return false;
        }
        let res = if on {
            RegSetValueExW(
                key,
                wide(APP).as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, wide(APP).as_ptr())
        };
        RegCloseKey(key);
        res == 0 && startup() == on
    }
}
pub fn dword(root: HKEY, path: &str, key: &str) -> Option<u32> {
    unsafe {
        let mut value = 0u32;
        let mut len = 4;
        (RegGetValueW(
            root,
            wide(path).as_ptr(),
            wide(key).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut len,
        ) == 0)
            .then_some(value)
    }
}
pub fn light() -> bool {
    dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) == Some(1)
}
pub fn nominal() -> Option<f64> {
    dword(
        HKEY_LOCAL_MACHINE,
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "~MHz",
    )
    .filter(|v| *v > 0)
    .map(|v| v as f64 / 1000.)
}
unsafe fn notify(w: HWND, action: u32) -> bool {
    let mut n: NOTIFYICONDATAW = std::mem::zeroed();
    n.cbSize = std::mem::size_of_val(&n) as _;
    n.hWnd = w;
    n.uID = 22;
    n.uCallbackMessage = EVENT;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.hIcon = LoadIconW(GetModuleHandleW(null_mut()), 1usize as _);
    if n.hIcon.is_null() {
        n.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
    }
    let tip = wide("Пульс");
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(action, &n) != 0
}
static WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
const NAME: &str = "Pulse.Monitor.Tray.2.8d2c1";
unsafe fn open(_: HWND) {
    HIDDEN.store(false, Release);
    let w = WINDOW.load(Acquire) as HWND;
    if w.is_null() {
        return;
    }
    ShowWindow(w, SW_SHOW);
    if IsIconic(w) != 0 {
        ShowWindow(w, SW_RESTORE);
    }
    SetForegroundWindow(w);
    windows_sys::Win32::Graphics::Gdi::InvalidateRect(w, null_mut(), 0);
}
unsafe extern "system" fn proc(
    w: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    taskbar: usize,
) -> isize {
    if msg == taskbar as u32 && msg != 0 {
        let ok = notify(w, NIM_ADD);
        READY.store(ok, Release);
        if !ok && HIDDEN.load(Acquire) {
            open(w)
        }
    } else if msg == EVENT {
        match lp as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => open(w),
            WM_RBUTTONUP => {
                let menu = CreatePopupMenu();
                if menu.is_null() {
                    open(w);
                    return 0;
                }
                AppendMenuW(menu, MF_STRING, 1, wide("Открыть Пульс").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
                AppendMenuW(menu, MF_STRING, 2, wide("Выйти").as_ptr());
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetForegroundWindow(w);
                let cmd = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    pt.x,
                    pt.y,
                    0,
                    w,
                    null_mut(),
                );
                DestroyMenu(menu);
                PostMessageW(w, WM_NULL, 0, 0);
                if cmd == 1 {
                    open(w)
                } else if cmd == 2 {
                    QUIT.store(true, Release);
                    open(w);
                    let main = WINDOW.load(Acquire) as HWND;
                    if !main.is_null() {
                        PostMessageW(main, WM_CLOSE, 0, 0);
                    }
                }
            }
            _ => {}
        }
        return 0;
    } else if msg == WM_DEVICECHANGE && wp == 7 {
        REFRESH.store(true, Release)
    } else if msg == WM_DESTROY {
        notify(w, NIM_DELETE);
        READY.store(false, Release);
        RemoveWindowSubclass(w, Some(proc), 22);
    }
    DefSubclassProc(w, msg, wp, lp)
}

pub struct Tray(HWND);
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                DestroyWindow(self.0);
            }
        }
    }
}
impl Tray {
    pub fn start() -> Option<Self> {
        unsafe {
            let class = wide("STATIC");
            let name = wide(NAME);
            let prev = FindWindowW(class.as_ptr(), name.as_ptr());
            if !prev.is_null() && PostMessageW(prev, EVENT, 22, WM_LBUTTONUP as isize) != 0 {
                return None;
            }
            let w = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                name.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null_mut()),
                null_mut(),
            );
            if !w.is_null() {
                let event = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
                if SetWindowSubclass(w, Some(proc), 22, event as usize) != 0 {
                    READY.store(notify(w, NIM_ADD), Release);
                }
            }
            Some(Self(w))
        }
    }
    pub fn attach(cc: &eframe::CreationContext) {
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(raw) = h.as_raw() {
                WINDOW.store(raw.hwnd.get(), Release);
            }
        }
    }
    pub fn wait(&self) -> bool {
        unsafe {
            WINDOW.store(0, Release);
            if !HIDDEN.load(Acquire) || self.0.is_null() || QUIT.load(Acquire) {
                return false;
            }
            let mut msg: MSG = std::mem::zeroed();
            while HIDDEN.load(Acquire) && !QUIT.load(Acquire) {
                let result = GetMessageW(&mut msg, null_mut(), 0, 0);
                if result < 0 {
                    return false;
                }
                if result == 0 {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            !QUIT.load(Acquire)
        }
    }
    pub fn available() -> bool {
        READY.load(Acquire)
    }
}
#[test]
fn prefs_roundtrip() {
    let p = Prefs::parse(json!({"theme":2,"mist":true,"interval_ms":500,"close_to_tray":false}));
    assert_eq!(Prefs::parse(p.json()), p);
    assert_eq!(Prefs::parse(json!({"interval_ms":0})).ms, 1000);
}

pub fn native_error() {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide("Не удалось перейти в трей. Запустите Пульс снова.").as_ptr(),
            wide("Пульс").as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}
