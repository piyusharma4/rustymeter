//! A window's picture: drawn with Direct2D and DirectWrite into a bitmap in memory, then handed to Windows with its transparency
//! (`UpdateLayeredWindow`). Nothing is drawn between two changes, and there is no graphics device that can get lost.

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{HSTRING, Result, w};
use windows_numerics::Vector2;

use super::look::Color;

/// The program draws on one thread. Tests run on several and take turns with this.
#[cfg(test)]
pub static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct Canvas {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    picture: Option<Picture>,
}

/// The bitmap and the device context it is selected into.
struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    size: SIZE,
}

impl Picture {
    fn new(size: SIZE) -> Result<Picture> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy, // (the first line on top)
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => Ok(Picture { dc, bitmap, before: SelectObject(dc, bitmap.into()), size }),
                Err(e) => {
                    let _ = DeleteDC(dc);
                    Err(e)
                }
            }
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How a text looks.
#[derive(Clone, Copy)]
pub struct Style<'a> {
    pub font: &'a str,
    pub size: f32,
    pub bold: bool,
    pub align: Align,
    pub color: Color,
}

/// Left, top, width and height in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area(pub f32, pub f32, pub f32, pub f32);

impl Canvas {
    pub fn new() -> Result<Canvas> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = factory.CreateDCRenderTarget(&props)?;
            // (coloured edges are for a known background)
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Canvas { target, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, picture: None })
        }
    }

    /// Draws the window anew and puts it at `at` in one step, so it never shows an old picture in a new size.
    pub fn show(&mut self, hwnd: HWND, at: RECT, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
        let size = SIZE { cx: (at.right - at.left).max(1), cy: (at.bottom - at.top).max(1) };
        if self.picture.as_ref().is_none_or(|p| p.size != size) {
            self.picture = None;
            self.picture = Some(Picture::new(size)?);
        }
        let Some(dc) = self.picture.as_ref().map(|p| p.dc) else { return Ok(()) };
        unsafe {
            self.target.BindDC(dc, &RECT { left: 0, top: 0, right: size.cx, bottom: size.cy })?;
            self.target.BeginDraw();
            self.target.Clear(None);
            let drawn = draw(self);
            self.target.EndDraw(None, None)?;
            drawn?;
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let (to, from) = (POINT { x: at.left, y: at.top }, POINT::default());
            UpdateLayeredWindow(hwnd, None, Some(&to), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }

    fn brush(&self, c: Color) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] }, None) }
    }

    pub fn fill(&self, a: Area, radius: f32, c: Color) -> Result<()> {
        unsafe { self.target.FillRoundedRectangle(&rounded(a, radius), &self.brush(c)?) };
        Ok(())
    }

    /// A line just inside the area's edge.
    pub fn outline(&self, a: Area, radius: f32, c: Color) -> Result<()> {
        let inside = Area(a.0 + 0.5, a.1 + 0.5, a.2 - 1.0, a.3 - 1.0);
        unsafe { self.target.DrawRoundedRectangle(&rounded(inside, radius - 0.5), &self.brush(c)?, 1.0, None) };
        Ok(())
    }

    fn layout(&self, text: &str, s: &Style, width: f32, height: f32) -> Result<IDWriteTextLayout> {
        unsafe {
            let weight = if s.bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            let format = self.write.CreateTextFormat(&HSTRING::from(s.font), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, s.size, w!(""))?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let dots = self.write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetTextAlignment(match s.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            self.write.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &format, width.max(0.0), height)
        }
    }

    /// One line of text, in the middle of the area's height and with dots where it is too long.
    pub fn text(&self, text: &str, a: Area, s: &Style) -> Result<()> {
        let layout = self.layout(text, s, a.2, a.3)?;
        unsafe { self.target.DrawTextLayout(Vector2 { X: a.0, Y: a.1 }, &layout, &self.brush(s.color)?, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
        Ok(())
    }

    /// Text over as many lines as it needs, from the area's top. The height it takes comes back.
    pub fn paragraph(&self, text: &str, a: Area, s: &Style) -> Result<f32> {
        let layout = self.layout(text, s, a.2, a.3)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            self.target.DrawTextLayout(Vector2 { X: a.0, Y: a.1 }, &layout, &self.brush(s.color)?, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            layout.GetMetrics(&mut m)?;
        }
        Ok(m.height)
    }

    pub fn width(&self, text: &str, s: &Style) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        let asked = self.layout(text, &Style { align: Align::Left, ..*s }, 10_000.0, 100.0).and_then(|l| unsafe { l.GetMetrics(&mut m) });
        if asked.is_ok() { m.widthIncludingTrailingWhitespace } else { 0.0 }
    }
}

fn rounded(a: Area, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(a.2 / 2.0).min(a.3 / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: a.0, top: a.1, right: a.0 + a.2, bottom: a.1 + a.3 }, radiusX: radius, radiusY: radius }
}
