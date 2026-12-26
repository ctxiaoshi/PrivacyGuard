#![windows_subsystem = "windows"]

mod dialog;
mod guard;
mod hotkey;
mod install;
mod pin;
mod tray;

use anyhow::{ensure, Result};
use dialog::Page;
use std::{env, process::Command, ptr::null_mut};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::Threading::CreateMutexW,
        UI::{Controls::*, WindowsAndMessaging::*},
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn message(owner: HWND, text: &str) {
    MessageBoxW(
        owner,
        wide(text).as_ptr(),
        w!("PrivacyGuard"),
        MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
    );
}

struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

unsafe fn run() -> Result<()> {
    let _graphics = dialog::paint::Engine::start()?;
    let arg = env::args_os().nth(1).unwrap_or_default();
    let remove = arg == "--uninstall";
    let instance = Instance(CreateMutexW(
        null_mut(),
        0,
        w!("Local\\PrivacyGuard.0dfae421-41c7-40a1-b32a-2432fa05e839"),
    ));
    let exists = GetLastError() == ERROR_ALREADY_EXISTS;
    ensure!(!instance.0.is_null(), "无法创建应用实例。");
    if exists {
        if remove {
            message(
                null_mut(),
                "请先解锁所有窗口，并从托盘退出 PrivacyGuard，再执行卸载。",
            );
        } else if arg != "--background" {
            tray::activate();
        }
        return Ok(());
    }

    let configured = match install::existing() {
        Ok(key) => pin::configured(&key)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    let guard = guard::Guard::recover();
    ensure!(
        configured || guard.count() == 0,
        "找不到原有 PIN 数据，仍有隐藏窗口。请恢复原有设置。"
    );
    if remove {
        ensure!(
            guard.count() == 0,
            "仍有锁定的窗口。请先运行 PrivacyGuard 解锁。"
        );
        ensure!(configured, "缺少 PIN 数据。");
        if dialog::show(null_mut(), Page::Remove, "")? {
            install::uninstall()?;
        }
        return Ok(());
    }
    let target = install::exe()?;
    if !configured {
        if !dialog::show(null_mut(), Page::Setup, "")? {
            return Ok(());
        }
    } else if env::current_exe()? != target {
        install::install()?;
    }
    if env::current_exe()? != target {
        drop(instance);
        Command::new(target)
            .arg(if configured {
                "--settings"
            } else {
                "--installed"
            })
            .spawn()?;
        return Ok(());
    }
    tray::run(
        guard,
        arg == "--installed" || !configured,
        configured && arg != "--background" && arg != "--installed",
    )
}

fn main() {
    unsafe {
        let result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if result.is_err() {
            message(null_mut(), "无法初始化 Windows COM。");
            return;
        }
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_HOTKEY_CLASS | ICC_STANDARD_CLASSES,
        });
        if let Err(e) = run() {
            message(null_mut(), &format!("{e:#}"));
        }
        CoUninitialize();
    }
}
