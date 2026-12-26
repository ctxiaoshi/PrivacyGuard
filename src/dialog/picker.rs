use super::*;

pub(super) unsafe fn init(h: HWND, items: &[Choice]) {
    let list = GetDlgItem(h, 230);
    let mut r = RECT::default();
    GetClientRect(list, &mut r);
    let height = r.bottom / 3;
    SendMessageW(list, LB_SETITEMHEIGHT, 0, height as _);
    for (i, c) in items.iter().enumerate() {
        let label = wide(&format!("{}  {}  {}", i + 1, c.app, c.time));
        SendMessageW(list, LB_ADDSTRING, 0, label.as_ptr() as _);
    }
    SendMessageW(list, LB_SETCURSEL, 0, 0);

    // Fit one to three rows. A longer list scrolls without moving the PIN field.
    let rows = items.len().clamp(1, 3) as i32;
    let delta = r.bottom - rows * height;
    if delta > 0 {
        SetWindowPos(
            list,
            null_mut(),
            0,
            0,
            r.right,
            rows * height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        for id in [231, 221, IDOK, 204] {
            let child = GetDlgItem(h, id);
            GetWindowRect(child, &mut r);
            MapWindowPoints(null_mut(), h, (&mut r as *mut RECT).cast(), 2);
            SetWindowPos(
                child,
                null_mut(),
                r.left,
                r.top - delta,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        GetWindowRect(h, &mut r);
        SetWindowPos(
            h,
            null_mut(),
            r.left,
            r.top + delta / 2,
            r.right - r.left,
            r.bottom - r.top - delta,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    text(h, 201, &format!("已锁定的窗口  ({})", items.len()));
}

pub(super) unsafe fn draw(item: &DRAWITEMSTRUCT, choices: &[Choice]) {
    let i = item.itemID as usize;
    let Some(row) = choices.get(i) else { return };
    let dc = item.hDC;
    let saved = SaveDC(dc);
    let selected = item.itemState & ODS_SELECTED != 0;
    let mut r = item.rcItem;
    let u = (r.bottom - r.top) as f32 / 60.;
    let px = |n: i32| (n as f32 * u).round() as i32;
    FillRect(dc, &r, GetStockObject(WHITE_BRUSH));
    InflateRect(&mut r, 0, -px(3));
    if selected {
        paint::rounded(dc, r, px(9), 0x078078);
        InflateRect(&mut r, -px(2), -px(2));
        paint::rounded(dc, r, px(7), 0xeaf8f6);
        InflateRect(&mut r, px(2), px(2));
    } else {
        paint::rounded(dc, r, px(9), 0xf3f6fa);
    }
    let center = (r.bottom + r.top) / 2;
    let mut badge = RECT {
        left: r.left + px(13),
        right: r.left + px(45),
        top: center - px(16),
        bottom: center + px(16),
    };
    paint::rounded(dc, badge, px(7), if selected { 0x077780 } else { 0xdfe7f1 });
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, if selected { 0xffffff } else { 0x69503c });
    let flags = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    DrawTextW(
        dc,
        wide(&format!("{:02}", i + 1)).as_ptr(),
        -1,
        &mut badge,
        flags | DT_CENTER,
    );
    let mut label = r;
    label.left += px(58);
    label.right -= px(134);
    SetTextColor(dc, 0x3c2b16);
    DrawTextW(
        dc,
        wide(&row.app).as_ptr(),
        -1,
        &mut label,
        flags | DT_END_ELLIPSIS,
    );
    let mut time = r;
    time.right -= px(46);
    SetTextColor(dc, 0x766556);
    DrawTextW(
        dc,
        wide(&row.time).as_ptr(),
        -1,
        &mut time,
        flags | DT_RIGHT,
    );
    let x = r.right - px(23);
    for (size, color) in [
        (9, if selected { 0x078078 } else { 0xa1b3c9 }),
        (7, 0xffffff),
        (4, 0x078078),
    ] {
        if size == 4 && !selected {
            break;
        }
        let a = px(size);
        paint::rounded(
            dc,
            RECT {
                left: x - a,
                right: x + a,
                top: center - a,
                bottom: center + a,
            },
            a,
            color,
        );
    }
    RestoreDC(dc, saved);
}
