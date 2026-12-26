use crate::{
    guard::Choice,
    hotkey::{self, Keys},
    install, pin, wide,
};
use anyhow::{ensure, Result};
use std::ptr::{null, null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::*,
        },
    },
};
use zeroize::Zeroizing;
mod fields;
pub mod paint;
mod picker;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Setup = 102,
    Unlock = 103,
    Settings = 104,
    Change = 105,
    Remove = 106,
    Pick = 107,
    Exit = 108,
    AuthorizeSettings = 109,
}

struct Dialog<'a> {
    page: Page,
    hint: &'a str,
    font: HFONT,
    choices: &'a [Choice],
}

pub unsafe fn show(owner: HWND, page: Page, hint: &str) -> Result<bool> {
    Ok(run_dialog(owner, page, hint, &[])? == 1)
}

pub unsafe fn select(owner: HWND, choices: &[Choice]) -> Result<Option<usize>> {
    let result = run_dialog(owner, Page::Pick, "", choices)?;
    Ok(result
        .checked_sub(1)
        .and_then(|i| choices.get(i))
        .map(|c| c.id))
}

unsafe fn run_dialog(owner: HWND, page: Page, hint: &str, choices: &[Choice]) -> Result<usize> {
    let mut dialog = Dialog {
        page,
        hint,
        font: null_mut(),
        choices,
    };
    let id = if matches!(page, Page::Remove | Page::Exit | Page::AuthorizeSettings) {
        103
    } else {
        page as u16
    };
    let result = DialogBoxParamW(
        GetModuleHandleW(null()),
        id as _,
        owner,
        Some(proc),
        &mut dialog as *mut _ as isize,
    );
    if !dialog.font.is_null() {
        DeleteObject(dialog.font);
    }
    ensure!(result >= 0, "无法打开 PrivacyGuard 对话框。");
    Ok(result as usize)
}

unsafe fn text(h: HWND, id: i32, value: &str) {
    SetDlgItemTextW(h, id, wide(value).as_ptr());
}

unsafe fn read(h: HWND, id: i32) -> Result<Zeroizing<Vec<u8>>> {
    let mut raw = Zeroizing::new([0u16; 16]);
    let len = GetDlgItemTextW(h, id, raw.as_mut_ptr(), raw.len() as i32) as usize;
    ensure!(
        (6..=12).contains(&len) && raw[..len].iter().all(|n| (48..=57).contains(n)),
        "PIN 需为 6 至 12 位数字。"
    );
    Ok(Zeroizing::new(
        raw[..len].iter().map(|v| *v as u8).collect(),
    ))
}

unsafe fn new_pin(h: HWND) -> Result<Zeroizing<Vec<u8>>> {
    let value = read(h, 221)?;
    ensure!(value == read(h, 222)?, "两次输入的 PIN 不一致。");
    Ok(value)
}

unsafe fn submit(h: HWND, page: Page, key: winreg::RegKey) -> Result<isize> {
    match page {
        Page::AuthorizeSettings | Page::Exit | Page::Pick | Page::Unlock | Page::Remove => {
            pin::verify(&key, &read(h, 221)?)?
        }
        Page::Change => {
            let value = new_pin(h)?;
            pin::verify(&key, &read(h, 220)?)?;
            pin::set(&key, &value)?;
        }
        Page::Settings | Page::Setup => {
            let get = |id| SendDlgItemMessageW(h, id, HKM_GETHOTKEY, 0, 0) as u16;
            let keys = Keys(get(211), get(212));
            keys.register(h)?;
            hotkey::release(h);
            let startup = IsDlgButtonChecked(h, 213) == BST_CHECKED;
            if page == Page::Setup {
                let value = new_pin(h)?;
                ensure!(!pin::configured(&key)?, "已有 PIN，请重新启动程序。");
                install::install()?;
                keys.save(&key)?;
                pin::set(&key, &value)?;
                if let Err(err) = install::set_startup(startup) {
                    crate::message(h, &format!("已安装，但无法设置开机启动。{err}"));
                }
            } else {
                install::set_startup(startup)?;
                keys.save(&key)?;
            }
        }
    }
    if page == Page::Pick {
        let index = SendDlgItemMessageW(h, 230, LB_GETCURSEL, 0, 0);
        ensure!(index >= 0, "请选择窗口。");
        Ok(index + 1)
    } else {
        Ok(1)
    }
}

unsafe fn init(h: HWND, d: &mut Dialog<'_>) {
    let icon = LoadIconW(GetModuleHandleW(null()), 100 as _);
    SendMessageW(h, WM_SETICON, ICON_SMALL as _, icon as _);
    let height = -(GetDpiForWindow(h) as i32 * 16 / 72);
    d.font = CreateFontW(
        height,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Microsoft YaHei UI"),
    );
    SendDlgItemMessageW(h, 201, WM_SETFONT, d.font as _, 1);
    for id in 220..=222 {
        // Allow one extra digit so a longer paste is rejected instead of silently truncated to 12.
        SendDlgItemMessageW(h, id, EM_SETLIMITTEXT, 13, 0);
    }
    if d.page == Page::Remove {
        text(h, 232, "验证 PIN");
        text(h, 201, "卸载 PrivacyGuard");
        text(h, 202, "输入 PIN，确认卸载并删除本机设置。");
        text(h, IDOK, "确认卸载");
        text(h, 204, "按 Esc 取消卸载。");
    }
    if d.page == Page::AuthorizeSettings {
        text(h, 201, "打开设置");
        text(h, 202, "验证 PIN 后可修改快捷键和启动选项。");
        text(h, 232, "验证 PIN");
        text(h, IDOK, "验证并打开设置");
        text(h, 204, "按 Esc 返回。");
    }
    if d.page == Page::Exit {
        text(h, 201, "退出 PrivacyGuard");
        text(h, 202, "退出后将停止响应全局快捷键。");
        text(h, 232, "验证 PIN");
        text(h, IDOK, "验证并退出");
        text(h, 204, "按 Esc 取消，程序将继续运行。");
    }
    if matches!(d.page, Page::Setup | Page::Settings) {
        let keys = install::existing()
            .map(|k| Keys::load(&k))
            .unwrap_or_default();
        for (id, code) in [(211, keys.0), (212, keys.1)] {
            SendDlgItemMessageW(h, id, HKM_SETHOTKEY, code as usize, 0);
        }
        if install::startup() {
            CheckDlgButton(h, 213, BST_CHECKED);
        }
    }
    fields::attach(h);
    if d.page == Page::Pick {
        picker::init(h, d.choices);
    }
    if !d.hint.is_empty() {
        SetPropW(h, w!("PG.Error"), h);
        text(h, 204, d.hint);
    }
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let dc = item.hDC;
    let rect = item.rcItem;
    FillRect(dc, &rect, GetStockObject(WHITE_BRUSH).cast());
    if item.CtlID == 200 {
        let size = rect.bottom.min(rect.right);
        let icon = LoadImageW(
            GetModuleHandleW(null()),
            100 as _,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        );
        DrawIconEx(dc, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
        DestroyIcon(icon);
        return;
    }
    let secondary = item.CtlID == 214;
    let active = item.itemState & ODS_SELECTED != 0;
    paint::rounded(
        dc,
        rect,
        rect.bottom / 5,
        if active {
            0x04564d
        } else if secondary {
            0xe4f6f3
        } else {
            0x077780
        },
    );
    SetTextColor(
        dc,
        if secondary && !active {
            0x6a6107
        } else {
            0xffffff
        },
    );
    SetBkMode(dc, TRANSPARENT as _);
    let mut label = [0; 96];
    GetWindowTextW(item.hwndItem, label.as_mut_ptr(), 96);
    let mut area = rect;
    DrawTextW(
        dc,
        label.as_ptr(),
        -1,
        &mut area,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    if item.itemState & ODS_FOCUS != 0 {
        InflateRect(&mut area, -4, -4);
        DrawFocusRect(dc, &area);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        init(h, &mut *(lp as *mut Dialog<'_>));
        if (*(lp as *const Dialog<'_>)).page == Page::Pick {
            SetFocus(GetDlgItem(h, 221));
            return 0;
        }
        return 1;
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog<'_>;
    if ptr.is_null() {
        return 0;
    }
    let page = (*ptr).page;
    match msg {
        WM_LBUTTONDOWN => {
            let p = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            if let Some(field) = fields::field_at(h, p) {
                SetFocus(field);
            }
        }
        WM_SETCURSOR if wp as HWND == h && lp as u16 as u32 == HTCLIENT => {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            ScreenToClient(h, &mut p);
            if fields::field_at(h, p).is_some() {
                SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
                return 1;
            }
            return 0;
        }
        WM_ERASEBKGND => {
            fields::background(h, wp as _);
            SetWindowLongPtrW(h, DWLP_MSGRESULT as _, 1);
        }
        WM_CTLCOLOREDIT => return fields::edit_brush(wp as _),
        WM_CTLCOLORDLG => return GetStockObject(WHITE_BRUSH) as _,
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            SetBkColor(wp as _, 0xffffff);
            let color = match GetDlgCtrlID(lp as HWND) {
                202 | 203 | 205 => 0x766556,
                204 if GetPropW(h, w!("PG.Error")).is_null() => 0x766556,
                204 => 0x2931bd,
                _ => 0x3c2b16,
            };
            SetTextColor(wp as _, color);
            return GetStockObject(WHITE_BRUSH) as _;
        }
        WM_CTLCOLORLISTBOX => return GetStockObject(WHITE_BRUSH) as _,
        WM_DRAWITEM if wp == 230 => picker::draw(&*(lp as *const DRAWITEMSTRUCT), (*ptr).choices),
        WM_DRAWITEM => draw_button(&*(lp as *const DRAWITEMSTRUCT)),
        WM_CLOSE => {
            EndDialog(h, 0);
        }
        WM_COMMAND => match wp as u16 as i32 {
            IDCANCEL => {
                EndDialog(h, 0);
            }
            230 if (wp >> 16) as u32 == LBN_SELCHANGE => {
                text(h, 221, "");
                if SendDlgItemMessageW(h, 230, LB_GETCURSEL, 0, 0) >= 0 {
                    SetFocus(GetDlgItem(h, 221));
                }
            }
            214 if page == Page::Settings => match show(h, Page::Change, "") {
                Ok(true) => text(h, 204, "已更新 PIN。"),
                Err(e) => text(h, 204, &e.to_string()),
                _ => {}
            },
            IDOK => match install::config().and_then(|key| submit(h, page, key)) {
                Ok(result) => {
                    EndDialog(h, result);
                }
                Err(e) => {
                    SetPropW(h, w!("PG.Error"), h);
                    text(h, 204, &e.to_string());
                    if page != Page::Settings {
                        for id in 220..=222 {
                            text(h, id, "");
                        }
                        SetFocus(GetDlgItem(h, if page == Page::Change { 220 } else { 221 }));
                    }
                }
            },
            _ => return 0,
        },
        _ => return 0,
    }
    1
}
#[cfg(test)]
mod tests;
