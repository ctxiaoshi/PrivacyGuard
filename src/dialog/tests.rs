use super::*;

#[test]
fn exit_and_single_selection_require_valid_pin() -> Result<()> {
    let tx = winreg::transaction::Transaction::new()?;
    let path = format!(r"Software\PrivacyGuard.DialogTest.{}", std::process::id());
    let key = || {
        winreg::HKCU
            .create_subkey_transacted(&path, &tx)
            .map(|k| k.0)
    };
    pin::set(&key()?, b"001234")?;
    let _graphics = paint::Engine::start()?;
    unsafe {
        let choices: Vec<_> = (1..=4)
            .map(|id| Choice {
                id,
                app: "应用".into(),
                time: "12:00:00".into(),
            })
            .collect();
        for page in [
            Page::Exit,
            Page::Pick,
            Page::AuthorizeSettings,
            Page::Unlock,
        ] {
            let mut d = Dialog {
                page,
                hint: "",
                font: null_mut(),
                choices: &choices,
            };
            let h = CreateDialogParamW(
                GetModuleHandleW(null()),
                if page == Page::Pick {
                    107 as _
                } else {
                    103 as _
                },
                null_mut(),
                Some(proc),
                &mut d as *mut _ as _,
            );
            assert!(!h.is_null());
            if page == Page::Pick {
                assert_eq!(SendDlgItemMessageW(h, 230, LB_GETCOUNT, 0, 0), 4);
                assert_eq!(SendDlgItemMessageW(h, 230, LB_SETCURSEL, 2, 0), 2);
            }
            text(h, 221, "111111");
            assert!(submit(h, page, key()?).is_err());
            text(h, 221, "001234");
            assert_eq!(
                submit(h, page, key()?)?,
                if page == Page::Pick { 3 } else { 1 }
            );
            DestroyWindow(h);
            DeleteObject(d.font);
        }
    }
    tx.rollback()?;
    Ok(())
}

#[test]
fn native_forms() {
    let _graphics = paint::Engine::start().unwrap();
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_HOTKEY_CLASS | ICC_STANDARD_CLASSES,
        });
        let instance = GetModuleHandleW(null());
        assert!(!LoadIconW(instance, 100 as _).is_null());
        let choices = ["Microsoft Edge", "记事本", "Microsoft Edge"]
            .into_iter()
            .enumerate()
            .map(|(i, app)| Choice {
                id: i + 1,
                app: app.to_string(),
                time: format!("14:2{}:05", 6 - i),
            })
            .collect::<Vec<_>>();
        for page in [
            Page::Setup,
            Page::Settings,
            Page::Unlock,
            Page::Change,
            Page::Pick,
            Page::Exit,
        ] {
            let mut dialog = Dialog {
                page,
                hint: "",
                font: null_mut(),
                choices: &choices,
            };
            let h = CreateDialogParamW(
                instance,
                if page == Page::Exit {
                    103 as _
                } else {
                    page as u16 as _
                },
                null_mut(),
                Some(proc),
                &mut dialog as *mut _ as _,
            );
            assert!(
                !h.is_null(),
                "dialog {}: {}",
                page as u16,
                std::io::Error::last_os_error()
            );
            assert_ne!(
                GetWindowLongW(GetDlgItem(h, IDOK), GWL_STYLE) & BS_OWNERDRAW,
                0
            );
            if matches!(page, Page::Setup | Page::Settings) {
                assert_ne!(SendDlgItemMessageW(h, 211, HKM_GETHOTKEY, 0, 0), 0);
                assert_ne!(SendDlgItemMessageW(h, 212, HKM_GETHOTKEY, 0, 0), 0);
            }
            if std::env::var_os("PG_RENDER").is_some() {
                SetWindowPos(
                    h,
                    null_mut(),
                    -30000,
                    -30000,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                UpdateWindow(h);
                render(h, page as u16);
            }
            if page != Page::Settings {
                assert_ne!(
                    GetWindowLongW(GetDlgItem(h, 221), GWL_STYLE) & ES_PASSWORD,
                    0
                );
                text(h, 221, "001122");
                assert_eq!(*read(h, 221).unwrap(), b"001122");
                if std::env::var_os("PG_RENDER").is_some() {
                    render(h, page as u16 + 100);
                }
                if matches!(page, Page::Setup | Page::Change) {
                    text(h, 222, "001123");
                    assert!(new_pin(h).is_err());
                }
            }
            DestroyWindow(h);
            DeleteObject(dialog.font);
        }
    }
}

// Render hidden, empty forms on request for visual inspection, without screenshots of the desktop.
unsafe fn render(h: HWND, id: u16) {
    let mut rect = RECT::default();
    GetWindowRect(h, &mut rect);
    rect.right -= rect.left;
    rect.bottom -= rect.top;
    let width = rect.right;
    let height = rect.bottom;
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let dc = CreateCompatibleDC(null_mut());
    let mut bits = null_mut();
    let bm = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let old = SelectObject(dc, bm);
    SendMessageW(
        h,
        WM_PRINT,
        dc as _,
        (PRF_NONCLIENT | PRF_CLIENT | PRF_CHILDREN | PRF_ERASEBKGND) as _,
    );
    GdiFlush();
    let size = (width * height * 4) as usize;
    let mut data = b"BM".to_vec();
    data.extend(((size + 54) as u32).to_le_bytes());
    data.extend([0, 0, 0, 0, 54, 0, 0, 0]);
    data.extend(std::slice::from_raw_parts(
        (&info.bmiHeader as *const BITMAPINFOHEADER).cast::<u8>(),
        40,
    ));
    data.extend(std::slice::from_raw_parts(bits.cast::<u8>(), size));
    std::fs::write(format!("target/form{id}.bmp"), data).unwrap();
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
}
