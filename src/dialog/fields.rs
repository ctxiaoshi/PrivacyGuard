use super::*;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::GetFocus,
    Shell::{DefSubclassProc, SetWindowSubclass},
};

const FILL: u32 = 0xfcf8f5;
const INK: u32 = 0x3c2b16;

unsafe fn frame(field: HWND) -> RECT {
    let mut r = RECT::default();
    GetWindowRect(field, &mut r);
    MapWindowPoints(
        null_mut(),
        GetParent(field),
        (&mut r as *mut RECT).cast(),
        2,
    );
    let mut pad = RECT {
        left: 0,
        top: 0,
        right: 7,
        bottom: 5,
    };
    MapDialogRect(GetParent(field), &mut pad);
    InflateRect(&mut r, pad.right, pad.bottom);
    r
}

pub unsafe fn background(h: HWND, dc: HDC) {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    FillRect(dc, &r, GetStockObject(WHITE_BRUSH));
    let dpi = GetDpiForWindow(h) as i32;
    let edge = (2 * dpi + 48) / 96;
    let radius = (9 * dpi + 48) / 96;
    for id in [211, 212, 220, 221, 222] {
        let field = GetDlgItem(h, id);
        if field.is_null() {
            continue;
        }
        let focused = GetFocus() == field;
        let mut r = frame(field);
        paint::rounded(dc, r, radius, if focused { 0x078078 } else { 0xa1b3c9 });
        InflateRect(&mut r, -edge, -edge);
        paint::rounded(dc, r, radius - edge, 0xf5f8fc);
    }
}

pub unsafe fn edit_brush(dc: HDC) -> isize {
    SetBkColor(dc, FILL);
    SetTextColor(dc, INK);
    SetDCBrushColor(dc, FILL);
    GetStockObject(DC_BRUSH) as _
}

pub unsafe fn attach(h: HWND) {
    for id in [211, 212, 220, 221, 222] {
        let field = GetDlgItem(h, id);
        if !field.is_null() {
            SetWindowSubclass(field, Some(input_proc), id as _, 0);
            if id < 220 {
                SetWindowLongW(
                    field,
                    GWL_EXSTYLE,
                    GetWindowLongW(field, GWL_EXSTYLE) & !(WS_EX_CLIENTEDGE as i32),
                );
                SetWindowPos(
                    field,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub unsafe fn field_at(h: HWND, p: POINT) -> Option<HWND> {
    [211, 212, 220, 221, 222]
        .into_iter()
        .map(|id| GetDlgItem(h, id))
        .find(|&field| !field.is_null() && PtInRect(&frame(field), p) != 0)
}

fn shortcut(code: usize) -> String {
    let mut parts = Vec::new();
    if code & 0x200 != 0 {
        parts.push("Ctrl".to_string());
    }
    if code & 0x400 != 0 {
        parts.push("Alt".to_string());
    }
    if code & 0x100 != 0 {
        parts.push("Shift".to_string());
    }
    let vk = code as u8;
    match vk {
        b'A'..=b'Z' | b'0'..=b'9' => parts.push((vk as char).to_string()),
        0x70..=0x7a => parts.push(format!("F{}", vk - 0x6f)),
        _ => parts.push("按下组合键".to_string()),
    }
    parts.join(" + ")
}

unsafe fn draw_value(field: HWND, dc: HDC, id: usize) {
    let saved = SaveDC(dc);
    let mut r = RECT::default();
    GetClientRect(field, &mut r);
    let brush = edit_brush(dc);
    FillRect(dc, &r, brush as _);
    SelectObject(dc, SendMessageW(GetParent(field), WM_GETFONT, 0, 0) as _);
    let label = if id < 220 {
        shortcut(SendMessageW(field, HKM_GETHOTKEY, 0, 0) as usize)
    } else {
        SetTextColor(dc, 0x887767);
        match id {
            220 => "输入当前 PIN",
            222 => "再次输入 PIN",
            _ if GetDlgItem(GetParent(field), 222).is_null() => "请输入 PIN",
            _ => "6 至 12 位数字",
        }
        .into()
    };
    DrawTextW(
        dc,
        wide(&label).as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_NOPREFIX,
    );
    RestoreDC(dc, saved);
}

// Keep Windows' native secure edit and hotkey handling. Only paint prompts and shortcut labels.
unsafe extern "system" fn input_proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    let hotkey = id < 220;
    if hotkey && matches!(msg, WM_NCPAINT | WM_NCCALCSIZE) {
        return 0;
    }
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT) && (hotkey || GetWindowTextLengthW(h) == 0) {
        if msg == WM_PRINTCLIENT || wp != 0 {
            draw_value(h, wp as _, id);
        } else {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            draw_value(h, dc, id);
            EndPaint(h, &ps);
        }
        return 0;
    }
    let result = DefSubclassProc(h, msg, wp, lp);
    match msg {
        WM_SETFOCUS | WM_KILLFOCUS => {
            if hotkey && msg == WM_SETFOCUS {
                HideCaret(h);
            }
            InvalidateRect(GetParent(h), &frame(h), 1);
            InvalidateRect(h, null(), 0);
        }
        WM_CHAR | WM_KEYUP | WM_KEYDOWN | WM_SYSKEYDOWN | WM_SYSKEYUP | WM_SETTEXT | WM_PASTE
        | WM_CLEAR | WM_CUT | HKM_SETHOTKEY => {
            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
    result
}
