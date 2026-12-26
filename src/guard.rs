use anyhow::{ensure, Result};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Storage::FileSystem::FileTimeToLocalFileTime,
        System::{Threading::*, Time::FileTimeToSystemTime},
        UI::WindowsAndMessaging::*,
    },
};

// The property lives on the original HWND and disappears when that window is destroyed.
// It lets a new instance find hidden windows without writing titles or HWNDs to disk.
const MARK: *const u16 = w!("PrivacyGuard.Locked.0dfae421-41c7-40a1-b32a-2432fa05e839");
const GROUP: *const u16 = w!("PrivacyGuard.Group.0dfae421-41c7-40a1-b32a-2432fa05e839");

pub struct Choice {
    pub id: usize,
    pub app: String,
    pub time: String,
}

unsafe fn app_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut size = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size);
    CloseHandle(process);
    if ok == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&path[..size as usize]);
    let name = std::path::Path::new(&path).file_stem()?.to_str()?;
    Some(
        match name.to_ascii_lowercase().as_str() {
            "msedge" => "Microsoft Edge",
            "chrome" => "Google Chrome",
            "notepad" => "记事本",
            "explorer" => "文件资源管理器",
            "winword" => "Microsoft Word",
            "excel" => "Microsoft Excel",
            "code" => "Visual Studio Code",
            "wechat" | "weixin" => "微信",
            _ => name,
        }
        .into(),
    )
}

fn lock_time(id: usize) -> String {
    // Older versions only recorded an HWND, with no timestamp.
    if id <= u32::MAX as usize {
        return "此前锁定".into();
    }
    let t = (id as u64)
        .saturating_mul(10_000)
        .saturating_add(116444736000000000);
    let utc = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    let mut local = FILETIME::default();
    let mut st = SYSTEMTIME::default();
    unsafe {
        if FileTimeToLocalFileTime(&utc, &mut local) == 0
            || FileTimeToSystemTime(&local, &mut st) == 0
        {
            return "此前锁定".into();
        }
    }
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

#[derive(Default)]
pub struct Guard {
    windows: Vec<Entry>,
}

struct Entry {
    hwnd: HWND,
    group: usize,
    restoring: bool,
    pending: Option<Instant>,
    retried: bool,
    warned: bool,
}

impl Entry {
    fn new(hwnd: HWND, group: usize) -> Self {
        Self {
            hwnd,
            group,
            restoring: false,
            pending: None,
            retried: false,
            warned: false,
        }
    }
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
    (*(data as *mut Vec<HWND>)).push(hwnd);
    1
}

unsafe fn desktop_windows() -> Vec<HWND> {
    let mut list = Vec::<HWND>::new();
    EnumWindows(Some(collect), &mut list as *mut _ as isize);
    list
}

unsafe fn allowed(hwnd: HWND) -> bool {
    let mut pid = 0;
    if hwnd.is_null()
        || hwnd == GetDesktopWindow()
        || hwnd == GetShellWindow()
        || GetWindowThreadProcessId(hwnd, &mut pid) == 0
        || pid == GetCurrentProcessId()
        || IsWindowVisible(hwnd) == 0
        || IsIconic(hwnd) != 0
    {
        return false;
    }
    let mut class = [0; 128];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    n > 0
        && !matches!(
            String::from_utf16_lossy(&class[..n as usize]).as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "MultitaskingViewFrame"
                | "#32768"
                | "TaskManagerWindow"
        )
}

impl Guard {
    pub fn count(&self) -> usize {
        self.windows
            .iter()
            .map(|e| e.group)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    pub unsafe fn choices(&self) -> Vec<Choice> {
        let mut groups = BTreeMap::new();
        for e in &self.windows {
            if GetPropW(e.hwnd, MARK) == e.hwnd {
                groups.entry(e.group).or_insert(e.hwnd);
            }
        }
        groups
            .into_iter()
            .rev()
            .map(|(id, h)| Choice {
                id,
                app: app_name(h).unwrap_or_else(|| "应用窗口".into()),
                time: lock_time(id),
            })
            .collect()
    }

    pub unsafe fn recover() -> Self {
        let windows = desktop_windows()
            .into_iter()
            .filter(|&h| GetPropW(h, MARK) == h)
            .map(|h| {
                let group = GetPropW(h, GROUP);
                Entry::new(
                    h,
                    if group.is_null() {
                        h as usize
                    } else {
                        group as usize
                    },
                )
            })
            .collect();
        Self { windows }
    }

    pub unsafe fn lock_foreground(&mut self) -> Result<()> {
        let active = GetForegroundWindow();
        ensure!(allowed(active), "请先选中一个普通应用窗口。");
        let mut root = active;
        loop {
            let owner = GetWindow(root, GW_OWNER);
            if !allowed(owner) {
                break;
            }
            root = owner;
        }
        let mut group = vec![root];
        if active != root {
            group.push(active);
        }
        for h in desktop_windows() {
            if h != root && h != active && GetAncestor(h, GA_ROOTOWNER) == root && allowed(h) {
                group.push(h);
            }
        }
        self.hide(&group)
    }

    unsafe fn hide(&mut self, group: &[HWND]) -> Result<()> {
        // One keypress is one selectable item, including any owned modal dialogs.
        let mut id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as usize;
        while self.windows.iter().any(|e| e.group == id) {
            id += 1;
        }
        let start = self.windows.len();
        for &h in group {
            if self.windows.iter().any(|e| e.hwnd == h) {
                continue;
            }
            if SetPropW(h, GROUP, id as HANDLE) == 0 || SetPropW(h, MARK, h) == 0 {
                RemovePropW(h, GROUP);
                for entry in self.windows.drain(start..) {
                    RemovePropW(entry.hwnd, MARK);
                    RemovePropW(entry.hwnd, GROUP);
                }
                anyhow::bail!("无法锁定该窗口。请检查应用权限是否高于 PrivacyGuard。");
            }
            self.windows.push(Entry::new(h, id));
        }
        for entry in &mut self.windows[start..] {
            ShowWindowAsync(entry.hwnd, SW_HIDE);
            entry.pending = Some(Instant::now());
        }
        Ok(())
    }

    pub unsafe fn restore(&mut self, selected: Option<usize>) -> Result<()> {
        let mut found = false;
        for e in &mut self.windows {
            if selected.is_some_and(|id| e.group != id) || GetPropW(e.hwnd, MARK) != e.hwnd {
                continue;
            }
            found = true;
            e.restoring = true;
            e.warned = false;
            e.pending = Some(Instant::now());
            ShowWindowAsync(e.hwnd, SW_SHOW);
        }
        ensure!(found, "所选窗口已关闭，其他窗口仍保持锁定。");
        Ok(())
    }

    // ShowWindowAsync only queues work. Keep tracking until visibility actually changes.
    pub unsafe fn poll(&mut self) -> Option<&'static str> {
        let mut warning = None;
        self.windows.retain_mut(|e| {
            if GetPropW(e.hwnd, MARK) != e.hwnd {
                return false;
            }
            let visible = IsWindowVisible(e.hwnd) != 0;
            if visible == e.restoring {
                if e.restoring {
                    RemovePropW(e.hwnd, MARK);
                    RemovePropW(e.hwnd, GROUP);
                    return false;
                }
                e.warned = false;
                e.pending = None;
                e.retried = false;
            } else if let Some(since) = e.pending {
                // An application can re-show itself before our first timer tick.
                if !e.restoring && !e.retried && since.elapsed() > Duration::from_millis(120) {
                    ShowWindowAsync(e.hwnd, SW_HIDE);
                    e.retried = true;
                }
                if !e.warned && since.elapsed() > Duration::from_millis(900) {
                    e.warned = true;
                    warning = Some(if e.restoring {
                        "窗口未能恢复，请等应用响应后再解锁。"
                    } else {
                        "窗口仍然可见！该应用可能没有响应或不支持隐藏。"
                    });
                }
            } else {
                ShowWindowAsync(e.hwnd, SW_HIDE);
                e.pending = Some(Instant::now());
            }
            true
        });
        warning
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    unsafe fn pump() {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
    }
    #[test]
    fn lock_recover_reshow_restore_and_close() -> Result<()> {
        unsafe {
            // Off-screen tool windows created by this test only. Never target the user's foreground.
            let make = || {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP | WS_VISIBLE,
                    -30000,
                    -30000,
                    4,
                    4,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                )
            };
            let a = make();
            let b = make();
            let c = make();
            assert!(!a.is_null() && !b.is_null());
            assert!(!allowed(a));
            let mut guard = Guard::default();
            guard.hide(&[a, b])?;
            guard.hide(&[c])?;
            pump();
            assert_eq!(IsWindowVisible(a), 0);
            assert_eq!(IsWindowVisible(b), 0);
            // Limit the recovery scan to our two independent test groups.
            let mut recovered = Guard::recover();
            recovered.windows.retain(|e| [a, b, c].contains(&e.hwnd));
            assert_eq!(recovered.count(), 2);
            let items = recovered.choices();
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].app, items[1].app);
            assert_ne!(items[0].id, items[1].id);
            let selected = items[0].id;
            recovered.restore(Some(selected))?;
            pump();
            recovered.poll();
            assert_ne!(IsWindowVisible(c), 0);
            assert_eq!(IsWindowVisible(a), 0);
            assert_eq!(IsWindowVisible(b), 0);
            assert!(recovered.restore(Some(selected)).is_err());
            assert_eq!(recovered.count(), 1);
            DestroyWindow(c);
            recovered.poll();
            ShowWindow(a, SW_SHOWNOACTIVATE);
            recovered.poll();
            pump();
            assert_eq!(IsWindowVisible(a), 0);
            DestroyWindow(b);
            recovered.poll();
            assert_eq!(recovered.count(), 1);
            recovered.restore(None)?;
            pump();
            recovered.poll();
            assert_ne!(IsWindowVisible(a), 0);
            assert!(GetPropW(a, MARK).is_null());
            assert_eq!(recovered.count(), 0);
            DestroyWindow(a);
        }
        Ok(())
    }
}
