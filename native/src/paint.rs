use anyhow::{Result, ensure};
use std::result::Result::Ok;
use std::{cell::RefCell, collections::HashMap, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{Gdi::*, GdiPlus::*},
};

pub type Color = u32;
pub const INK: Color = 0x19233b;
pub const MUTED: Color = 0x53647e;
pub const LINE: Color = 0xe1e6ef;
pub const BLUE: Color = 0x3556d8;
pub const SOFT: Color = 0xe6edff;
pub const BG: Color = 0xf5f7fb;
pub const WHITE: Color = 0xffffff;
pub const GREEN: Color = 0x08785b;
pub const RED: Color = 0xb43346;
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Rect(pub i32, pub i32, pub i32, pub i32);
impl Rect {
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
    pub fn inset(self, n: i32) -> Self {
        Self(self.0 + n, self.1 + n, self.2 - n * 2, self.3 - n * 2)
    }
}
#[derive(Clone, Copy)]
pub enum Icon {
    Cat,
    Local,
    Cloud,
    Gear,
    Star,
    Check,
    Copy,
    Play,
    Stop,
    Down,
    Folder,
    Plus,
    Globe,
    Disk,
    Chip,
    Ram,
    Book,
    Bolt,
    Bubble,
    Stack,
    Link,
    Up,
    Next,
    Close,
    Info,
}
pub struct Paint {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut std::ffi::c_void,
    graphics: *mut GpGraphics,
    token: usize,
    fonts: RefCell<HashMap<(i32, i32, bool), HFONT>>,
    scale: f32,
    width: i32,
    height: i32,
}
impl Paint {
    pub fn new(width: i32, height: i32, scale: f32) -> Result<Self> {
        ensure!(
            width > 0 && height > 0 && width <= 16384 && height <= 16384,
            "창 크기 오류"
        );
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut token = 0;
        let init = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        // SAFETY: initialized bitmap header, dimensions bounded above. Each successfully allocated resource is owned by Paint.
        unsafe {
            ensure!(
                GdiplusStartup(&mut token, &init, null_mut()) == 0,
                "GDI+ 초기화 실패"
            );
            let mut p = Self {
                dc: CreateCompatibleDC(null_mut()),
                bitmap: null_mut(),
                old: null_mut(),
                bits: null_mut(),
                graphics: null_mut(),
                token,
                fonts: RefCell::new(HashMap::new()),
                scale,
                width,
                height,
            };
            ensure!(!p.dc.is_null(), "화면 초기화 실패");
            p.bitmap = CreateDIBSection(p.dc, &info, DIB_RGB_COLORS, &mut p.bits, null_mut(), 0);
            ensure!(
                !p.bitmap.is_null() && !p.bits.is_null(),
                "표시할 메모리가 부족합니다."
            );
            p.old = SelectObject(p.dc, p.bitmap);
            SetBkMode(p.dc, TRANSPARENT as i32);
            ensure!(
                GdipCreateFromHDC(p.dc, &mut p.graphics) == 0,
                "화면 구성 실패"
            );
            GdipSetSmoothingMode(p.graphics, SmoothingModeAntiAlias);
            Ok(p)
        }
    }
    pub fn dims(&self) -> (i32, i32) {
        (self.width, self.height)
    }
    pub fn size(&self) -> (i32, i32) {
        (
            (self.width as f32 / self.scale).round() as i32,
            (self.height as f32 / self.scale).round() as i32,
        )
    }
    fn px(&self, n: i32) -> i32 {
        (n as f32 * self.scale).round() as i32
    }
    pub fn show(&self, dst: HDC) {
        // SAFETY: destination comes from BeginPaint, dc owns its selected DIB.
        unsafe {
            BitBlt(dst, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        // SAFETY: 32bpp DIB rows have no additional padding. Synchronize GDI before reading the live buffer.
        let data = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(
                self.bits.cast::<u8>(),
                self.width as usize * self.height as usize * 4,
            )
        };
        let mut rgb = Vec::with_capacity(data.len() / 4 * 3);
        for p in data.chunks_exact(4) {
            rgb.extend([p[2], p[1], p[0]])
        }
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create(path)?),
            self.width as u32,
            self.height as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header()?.write_image_data(&rgb)?;
        Ok(())
    }
    pub fn rect(&self, Rect(x, y, w, h): Rect, r: i32, c: Color) {
        if w < 1 || h < 1 {
            return;
        }
        let (x, y, w, h) = (
            self.px(x),
            self.px(y),
            self.px(x + w) - self.px(x),
            self.px(y + h) - self.px(y),
        );
        let d = self.px(r * 2).min(w).min(h);
        if d == 0 {
            // SAFETY: fill only the requested pixel rectangle using a temporary owned brush.
            unsafe {
                let brush = CreateSolidBrush(c.swap_bytes() >> 8);
                FillRect(
                    self.dc,
                    &RECT {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    brush,
                );
                DeleteObject(brush);
            }
            return;
        }
        let mut brush = null_mut();
        // SAFETY: GDI+ objects are created, drawn and released synchronously on the UI thread.
        unsafe {
            if GdipCreateSolidFill(0xff000000 | c, &mut brush) != 0 {
                return;
            }
            let b = brush.cast();
            if d == w && d == h {
                GdipFillEllipseI(self.graphics, b, x, y, w, h);
            } else {
                let mut path = null_mut();
                if GdipCreatePath(FillModeWinding, &mut path) == 0 {
                    for (xx, yy, angle) in [
                        (x, y, 180.),
                        (x + w - d, y, 270.),
                        (x + w - d, y + h - d, 0.),
                        (x, y + h - d, 90.),
                    ] {
                        GdipAddPathArcI(path, xx, yy, d, d, angle, 90.);
                    }
                    GdipClosePathFigure(path);
                    GdipFillPath(self.graphics, b, path);
                    GdipDeletePath(path);
                }
            }
            GdipDeleteBrush(b);
        }
    }
    pub fn panel(&self, r: Rect, rad: i32, bg: Color, line: Color) {
        self.rect(r, rad, line);
        self.rect(r.inset(1), (rad - 1).max(0), bg)
    }
    fn label(
        &self,
        rect: Rect,
        s: &str,
        size: i32,
        bold: bool,
        c: Color,
        align: u32,
    ) -> (i32, i32) {
        if rect.2 < 1 || rect.3 < 1 || s.is_empty() {
            return (0, 0);
        }
        let text = wide(s);
        let korean = s.chars().any(|ch| ('가'..='힣').contains(&ch));
        let weight = if bold {
            if korean { 700 } else { 600 }
        } else {
            400
        };

        let mut r = RECT {
            left: self.px(rect.0),
            top: self.px(rect.1),
            right: self.px(rect.0 + rect.2),
            bottom: self.px(rect.1 + rect.3),
        };
        // SAFETY: fonts live in the canvas cache and the UTF-16 buffers are retained until DrawTextW returns.
        unsafe {
            let mut font_size = size;
            let mut extent = windows_sys::Win32::Foundation::SIZE::default();
            let old = GetCurrentObject(self.dc, OBJ_FONT as u32);
            loop {
                let font = *self
                    .fonts
                    .borrow_mut()
                    .entry((font_size, weight, korean))
                    .or_insert_with(|| {
                        let face = wide(if korean { "Malgun Gothic" } else { "Segoe UI" });
                        CreateFontW(
                            -self.px(font_size),
                            0,
                            0,
                            0,
                            weight,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET as u32,
                            0,
                            0,
                            CLEARTYPE_QUALITY as u32,
                            0,
                            face.as_ptr(),
                        )
                    });
                SelectObject(self.dc, font);
                if align & DT_WORDBREAK != 0
                    || font_size <= 12
                    || GetTextExtentPoint32W(
                        self.dc,
                        text.as_ptr(),
                        (text.len() - 1) as i32,
                        &mut extent,
                    ) == 0
                    || extent.cx <= r.right - r.left
                {
                    break;
                }
                font_size -= 1;
            }
            SetTextColor(self.dc, c.swap_bytes() >> 8);
            let flags = if align & DT_WORDBREAK != 0 {
                align | DT_EDITCONTROL
            } else {
                DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | align
            };
            DrawTextW(
                self.dc,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut r,
                flags | DT_NOPREFIX,
            );
            SelectObject(self.dc, old);
        }
        (
            ((r.right - r.left) as f32 / self.scale).ceil() as i32,
            ((r.bottom - r.top) as f32 / self.scale).ceil() as i32,
        )
    }
    pub fn measure(&self, max_width: i32, text: &str, size: i32) -> (i32, i32) {
        self.label(
            Rect(0, 0, max_width, 1),
            text,
            size,
            false,
            INK,
            DT_CALCRECT | DT_WORDBREAK,
        )
    }
    pub fn text(&self, r: Rect, s: &str, size: i32, bold: bool, c: Color) {
        self.label(r, s, size, bold, c, DT_LEFT);
    }
    pub fn center(&self, r: Rect, s: &str, size: i32, bold: bool, c: Color) {
        self.label(r, s, size, bold, c, DT_CENTER);
    }
    pub fn paragraph(&self, r: Rect, s: &str, size: i32, c: Color) {
        self.label(r, s, size, false, c, DT_WORDBREAK);
    }
    pub fn icon(&self, icon: Icon, x: i32, y: i32, sz: i32, c: Color) {
        let mut pen = null_mut();
        let unit = self.scale * sz as f32 / 24.;
        let (left, top) = (self.px(x) as f32, self.px(y) as f32);
        // SAFETY: all path commands borrow this canvas and a temporary pen for the duration of this draw.
        unsafe {
            if GdipCreatePen1(0xff000000 | c, (unit * 1.85).max(1.25), UnitPixel, &mut pen) != 0 {
                return;
            }
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            let path = |coords: &[(i32, i32)]| {
                for v in coords.windows(2) {
                    GdipDrawLine(
                        self.graphics,
                        pen,
                        left + v[0].0 as f32 * unit,
                        top + v[0].1 as f32 * unit,
                        left + v[1].0 as f32 * unit,
                        top + v[1].1 as f32 * unit,
                    );
                }
            };
            let line = |a, b, x, y| path(&[(a, b), (x, y)]);
            let circle = |x: i32, y: i32, r: i32| {
                GdipDrawEllipse(
                    self.graphics,
                    pen,
                    left + (x - r) as f32 * unit,
                    top + (y - r) as f32 * unit,
                    2. * r as f32 * unit,
                    2. * r as f32 * unit,
                );
            };
            use Icon::*;
            match icon {
                Cat => {
                    path(&[
                        (3, 4),
                        (9, 8),
                        (15, 8),
                        (21, 4),
                        (21, 15),
                        (19, 19),
                        (15, 21),
                        (9, 21),
                        (5, 19),
                        (3, 15),
                        (3, 4),
                    ]);
                    line(8, 12, 8, 14);
                    line(16, 12, 16, 14);
                    line(11, 16, 13, 16);
                }
                Local => {
                    path(&[(3, 4), (21, 4), (21, 17), (3, 17), (3, 4)]);
                    line(12, 17, 12, 21);
                    line(7, 21, 17, 21);
                }
                Cloud => {
                    path(&[
                        (6, 19),
                        (3, 18),
                        (1, 15),
                        (2, 11),
                        (5, 10),
                        (7, 6),
                        (11, 4),
                        (15, 5),
                        (18, 9),
                        (21, 10),
                        (23, 14),
                        (22, 17),
                        (19, 19),
                        (6, 19),
                    ]);
                }
                Gear => {
                    circle(12, 12, 7);
                    circle(12, 12, 2);
                    for (a, b, d, e) in [
                        (12, 2, 12, 5),
                        (12, 19, 12, 22),
                        (2, 12, 5, 12),
                        (19, 12, 22, 12),
                        (5, 5, 7, 7),
                        (17, 17, 19, 19),
                        (5, 19, 7, 17),
                        (17, 7, 19, 5),
                    ] {
                        line(a, b, d, e)
                    }
                }
                Star => path(&[
                    (12, 2),
                    (15, 9),
                    (22, 10),
                    (17, 15),
                    (18, 22),
                    (12, 18),
                    (6, 22),
                    (7, 15),
                    (2, 10),
                    (9, 9),
                    (12, 2),
                ]),
                Check => path(&[(4, 12), (9, 17), (20, 6)]),
                Copy => {
                    path(&[(9, 9), (21, 9), (21, 21), (9, 21), (9, 9)]);
                    path(&[(6, 15), (3, 15), (3, 3), (15, 3), (15, 6)]);
                }
                Play => path(&[(6, 3), (20, 12), (6, 21), (6, 3)]),
                Stop => path(&[(5, 5), (19, 5), (19, 19), (5, 19), (5, 5)]),
                Down => path(&[(5, 9), (12, 16), (19, 9)]),
                Folder => path(&[(2, 5), (10, 5), (12, 8), (22, 8), (22, 20), (2, 20), (2, 5)]),
                Plus => {
                    line(4, 12, 20, 12);
                    line(12, 4, 12, 20);
                }
                Globe => {
                    circle(12, 12, 10);
                    line(2, 12, 22, 12);
                    GdipDrawEllipse(
                        self.graphics,
                        pen,
                        left + 8. * unit,
                        top + 2. * unit,
                        8. * unit,
                        20. * unit,
                    );
                }
                Disk => {
                    path(&[
                        (2, 14),
                        (6, 5),
                        (18, 5),
                        (22, 14),
                        (22, 20),
                        (2, 20),
                        (2, 14),
                        (22, 14),
                    ]);
                    line(16, 17, 18, 17);
                }
                Chip => {
                    path(&[(5, 5), (19, 5), (19, 19), (5, 19), (5, 5)]);
                    path(&[(9, 9), (15, 9), (15, 15), (9, 15), (9, 9)]);
                    for i in [8, 12, 16] {
                        line(i, 2, i, 5);
                        line(i, 19, i, 22);
                        line(2, i, 5, i);
                        line(19, i, 22, i);
                    }
                }
                Ram => {
                    path(&[(2, 6), (22, 6), (22, 16), (2, 16), (2, 6)]);
                    for i in [6, 10, 14, 18] {
                        line(i, 9, i, 12);
                        line(i, 16, i, 19);
                    }
                }
                Book => {
                    path(&[
                        (2, 4),
                        (8, 4),
                        (12, 6),
                        (16, 4),
                        (22, 4),
                        (22, 18),
                        (16, 18),
                        (12, 20),
                        (8, 18),
                        (2, 18),
                        (2, 4),
                    ]);
                    line(12, 6, 12, 20);
                }
                Bolt => path(&[
                    (14, 2),
                    (4, 14),
                    (11, 14),
                    (10, 22),
                    (20, 10),
                    (13, 10),
                    (14, 2),
                ]),
                Bubble => path(&[
                    (3, 4),
                    (21, 4),
                    (21, 17),
                    (11, 17),
                    (5, 21),
                    (5, 17),
                    (3, 17),
                    (3, 4),
                ]),
                Stack => {
                    path(&[(2, 7), (12, 2), (22, 7), (12, 12), (2, 7)]);
                    for i in [12, 17] {
                        path(&[(2, i), (12, i + 5), (22, i)])
                    }
                }
                Link => {
                    path(&[(14, 4), (21, 4), (21, 11)]);
                    line(11, 14, 21, 4);
                    path(&[(10, 5), (4, 5), (4, 20), (19, 20), (19, 14)]);
                }
                Up => path(&[(5, 15), (12, 8), (19, 15)]),
                Next => path(&[(9, 5), (16, 12), (9, 19)]),
                Close => {
                    line(5, 5, 19, 19);
                    line(5, 19, 19, 5);
                }
                Info => {
                    circle(12, 12, 9);
                    line(12, 11, 12, 16);
                    line(12, 7, 12, 8);
                }
            }
            GdipDeletePen(pen);
        }
    }
}
impl Drop for Paint {
    fn drop(&mut self) {
        // SAFETY: release only objects allocated by this canvas, after deselecting the backing bitmap.
        unsafe {
            if !self.graphics.is_null() {
                GdipDeleteGraphics(self.graphics);
            }
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            for f in self.fonts.get_mut().values() {
                DeleteObject(*f);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            GdiplusShutdown(self.token);
        }
    }
}
