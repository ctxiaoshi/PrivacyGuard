use crate::{
    dialog::{self, Page},
    guard::Guard,
    hotkey::{self, Keys},
    install, message, wide,
};
use anyhow::{ensure, Result};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
};

const CLASS: *const u16 = w!("PrivacyGuard.Tray.0dfae421");
const TRAY: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const POLL: u32 = WM_APP + 3;
const SETTINGS: i32 = 12;
const EXIT: i32 = 13;
const UNLOCK_ALL: i32 = 14;

thread_local! {
    static GUARD: RefCell<Guard> = RefCell::default();
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
    static HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(null_mut()) };
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub unsafe fn activate() {
    let h = FindWindowW(CLASS, null());
    if !h.is_null() {
        PostMessageW(h, OPEN, 0, 0);
    } else {
        message(null_mut(), "PrivacyGuard 正在启动或安装中。");
    }
}

fn count() -> usize {
    GUARD.with_borrow(Guard::count)
}

fn copy_to(buffer: &mut [u16], text: &str) {
    let limit = buffer.len() - 1;
    for (dst, src) in buffer.iter_mut().take(limit).zip(text.encode_utf16()) {
        *dst = src;
    }
}

unsafe fn icon(h: HWND, action: u32, info: &str) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uCallbackMessage: TRAY,
        hIcon: LoadIconW(GetModuleHandleW(null()), 100 as _),
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        ..Default::default()
    };
    copy_to(
        &mut data.szTip,
        &format!("PrivacyGuard · {} 个窗口已锁定", count()),
    );
    if !info.is_empty() {
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        copy_to(&mut data.szInfoTitle, "PrivacyGuard");
        copy_to(&mut data.szInfo, info);
    }
    Shell_NotifyIconW(action, &data) != 0
}

unsafe extern "system" fn on_show(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if obj == 0 && !h.is_null() {
        PostMessageW(HOST.get(), POLL, 0, 0);
    }
}

unsafe fn watch(h: HWND) {
    if count() > 0 {
        SetTimer(h, 1, 180, None);
        if HOOK.get().is_null() {
            HOOK.set(SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                null_mut(),
                Some(on_show),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ));
        }
    } else {
        KillTimer(h, 1);
        let hook = HOOK.replace(null_mut());
        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
    }
}

unsafe fn poll(h: HWND) {
    let before = count();
    let warning = GUARD.with_borrow_mut(|g| g.poll());
    if before != count() {
        watch(h);
        icon(h, NIM_MODIFY, "");
    }
    if let Some(warning) = warning {
        message(h, warning);
    }
}

unsafe fn register(h: HWND) -> Result<()> {
    Keys::load(&install::config()?).register(h)
}

unsafe fn menu(h: HWND) -> i32 {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return 0;
    }
    let title = wide(&format!("查看锁定窗口  ({})", count()));
    AppendMenuW(
        menu,
        if count() == 0 { MF_GRAYED } else { MF_STRING },
        hotkey::UNLOCK as _,
        title.as_ptr(),
    );
    AppendMenuW(
        menu,
        if count() == 0 { MF_GRAYED } else { MF_STRING },
        UNLOCK_ALL as _,
        w!("解锁全部窗口"),
    );
    AppendMenuW(menu, MF_STRING, SETTINGS as _, w!("设置"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, EXIT as _, w!("退出"));
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(h);
    let action = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(h, WM_NULL, 0, 0);
    action
}

unsafe fn handle(h: HWND, action: i32, hint: &str) -> Result<()> {
    match action {
        hotkey::LOCK => {
            GUARD.with_borrow_mut(|g| g.lock_foreground())?;
            watch(h);
            icon(h, NIM_MODIFY, "");
        }
        hotkey::UNLOCK => {
            let choices = GUARD.with_borrow(|g| g.choices());
            if choices.is_empty() {
                icon(h, NIM_MODIFY, "当前没有锁定的窗口。");
            } else if let Some(id) = dialog::select(h, &choices)? {
                GUARD.with_borrow_mut(|g| g.restore(Some(id)))?;
                poll(h);
            }
        }
        UNLOCK_ALL if count() > 0 => {
            if dialog::show(h, Page::Unlock, "")? {
                GUARD.with_borrow_mut(|g| g.restore(None))?;
                poll(h);
            }
        }
        SETTINGS => {
            if !dialog::show(h, Page::AuthorizeSettings, hint)? {
                return Ok(());
            }
            hotkey::release(h);
            let result = dialog::show(h, Page::Settings, hint);
            if let Err(e) = register(h) {
                message(
                    h,
                    &format!("{e}\n全局快捷键暂不可用。请右键托盘图标进入设置。"),
                );
            }
            result?;
        }
        EXIT => {
            if count() != 0 {
                message(h, "请先解锁所有窗口，再退出 PrivacyGuard。");
            } else if dialog::show(h, Page::Exit, "")? {
                PostQuitMessage(0);
            }
        }
        _ => {}
    }
    Ok(())
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => return 0,
        WM_TIMER | POLL => {
            poll(h);
            return 0;
        }
        m if m != 0 && m == TASKBAR.get() => {
            icon(h, NIM_ADD, "");
            return 0;
        }
        OPEN | WM_HOTKEY | TRAY => {
            if msg == TRAY && !matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                return 0;
            }
            if BUSY.replace(true) {
                SetForegroundWindow(GetLastActivePopup(h));
                return 0;
            }
            let action = match msg {
                WM_HOTKEY if matches!(wp as i32, hotkey::LOCK | hotkey::UNLOCK) => wp as i32,
                OPEN if wp == SETTINGS as usize => SETTINGS,
                OPEN => {
                    if count() == 0 {
                        SETTINGS
                    } else {
                        hotkey::UNLOCK
                    }
                }
                TRAY if lp as u32 == WM_LBUTTONUP => hotkey::UNLOCK,
                TRAY if lp as u32 == WM_RBUTTONUP => menu(h),
                _ => 0,
            };
            if let Err(e) = handle(h, action, "") {
                message(h, &format!("{e:#}"));
            }
            BUSY.set(false);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

pub unsafe fn run(guard: Guard, installed: bool, open: bool) -> Result<()> {
    let instance = GetModuleHandleW(null());
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        lpszClassName: CLASS,
        hInstance: instance,
        ..Default::default()
    };
    ensure!(RegisterClassW(&class) != 0, "无法注册窗口类。");
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        CLASS,
        w!("PrivacyGuard"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    ensure!(!h.is_null(), "无法创建托盘窗口。");
    HOST.set(h);
    TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
    GUARD.set(guard);
    ensure!(
        icon(h, NIM_ADD, ""),
        "无法添加托盘图标，请在 Windows 资源管理器启动后重试。"
    );
    watch(h);
    poll(h);
    if let Err(err) = register(h) {
        BUSY.set(true);
        handle(h, SETTINGS, &err.to_string())?;
        BUSY.set(false);
    } else if count() > 0 || open {
        PostMessageW(h, OPEN, 0, 0);
    } else if installed {
        icon(
            h,
            NIM_MODIFY,
            "已在后台运行。单击托盘锁图标查看锁定窗口，右键打开设置。",
        );
    }

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    hotkey::release(h);
    icon(h, NIM_DELETE, "");
    DestroyWindow(h);
    Ok(())
}
