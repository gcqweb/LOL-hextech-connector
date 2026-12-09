use crate::models::{Hero, Settings};
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex};

// --- Constants ---
pub const APP_TITLE: &str = "海克斯 • 连接器";
pub const DATA_DIR: &str = "data";
pub const IMG_DIR: &str = "data/img";
pub const SETTINGS_FILE: &str = "settings.json";
pub const CHAMP_FILE: &str = "data/champion.json";
pub const VERSION_FILE: &str = "data/version.txt";

// --- Helper Functions ---
pub fn load_settings() -> Settings {
    if let Ok(content) = fs::read_to_string(SETTINGS_FILE) {
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        Settings::default()
    }
}

pub fn save_settings_to_disk(s: &Settings) {
    let _ = fs::create_dir_all(DATA_DIR);
    if let Ok(json) = serde_json::to_string_pretty(s) {
        let _ = fs::write(SETTINGS_FILE, json);
    }
}

pub fn lookup_hero_name_by_id(heroes: &Arc<Mutex<HashMap<i32, Hero>>>, id: i32) -> String {
    if id == 0 {
        return String::new();
    }
    let map = heroes.lock().unwrap();
    map.get(&id).map(|h| h.title.clone()).unwrap_or_default()
}

/// 游戏中把本进程优先级降到"低于正常"，让出 CPU 给游戏本体；离开游戏恢复为正常。
pub fn set_low_priority(low: bool) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;

        const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn SetPriorityClass(process: *mut c_void, priority: u32) -> i32;
        }

        let class = if low {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        unsafe {
            SetPriorityClass(GetCurrentProcess(), class);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = low;
    }
}

/// 去掉 Windows 11 的系统边框与圆角，还原无边框直角窗口。
/// winit 0.30 建窗后 DWM 仍会给窗口画 1px 亮边并把四角磨圆，
/// `with_decorations(false)` 拦不住，只能显式改 DWM 属性。
pub fn apply_borderless_frame(title: &str) {
    #[cfg(windows)]
    {
        use std::ffi::{c_void, OsStr};
        use std::os::windows::ffi::OsStrExt;

        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWCP_DONOTROUND: u32 = 1;
        const DWM_COLOR_NONE: u32 = 0xFFFF_FFFE;

        #[link(name = "user32")]
        extern "system" {
            fn FindWindowW(class_name: *const u16, window_name: *const u16) -> *mut c_void;
        }
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: *mut c_void,
                attribute: u32,
                value: *const c_void,
                size: u32,
            ) -> i32;
        }

        let wide: Vec<u16> = OsStr::new(title)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            if hwnd.is_null() {
                return;
            }
            let corner = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let border = DWM_COLOR_NONE;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&border as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = title;
    }
}
