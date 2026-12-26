use super::*;
use windows_sys::Win32::Graphics::GdiPlus::*;

pub struct Engine(usize);

impl Engine {
    pub fn start() -> Result<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        let mut token = 0;
        ensure!(
            unsafe { GdiplusStartup(&mut token, &input, null_mut()) } == 0,
            "无法初始化 GDI+。"
        );
        Result::Ok(Self(token))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.0);
        }
    }
}

// Fill nested pixel-aligned paths instead of stroking a centerline across two pixels.
pub unsafe fn rounded(dc: HDC, r: RECT, radius: i32, rgb: u32) {
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return;
    }
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8);
    let mut path = null_mut();
    if GdipCreatePath(FillModeWinding, &mut path) == 0 {
        let d = radius * 2;
        for (x, y, angle) in [
            (r.left, r.top, 180.),
            (r.right - d, r.top, 270.),
            (r.right - d, r.bottom - d, 0.),
            (r.left, r.bottom - d, 90.),
        ] {
            GdipAddPathArc(path, x as _, y as _, d as _, d as _, angle, 90.);
        }
        GdipClosePathFigure(path);
        let mut fill = null_mut();
        if GdipCreateSolidFill(0xff000000 | rgb, &mut fill) == 0 {
            GdipFillPath(g, fill.cast(), path);
            GdipDeleteBrush(fill.cast());
        }
        GdipDeletePath(path);
    }
    GdipDeleteGraphics(g);
}
