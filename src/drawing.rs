use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs, mem,
    path::PathBuf,
    ptr,
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::{Gdi::*, GdiPlus::*},
    Storage::FileSystem::SearchPathW,
    System::Com::CoTaskMemFree,
    UI::{
        Shell::{
            SHCreateMemStream, SHGetFileInfoW, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON,
            SHGFI_LARGEICON, SHGFI_PIDL,
        },
        WindowsAndMessaging::{DestroyIcon, UpdateLayeredWindow, HICON, ULW_ALPHA},
    },
};

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    fn gdip(self) -> RectF {
        RectF {
            X: self.x,
            Y: self.y,
            Width: self.w,
            Height: self.h,
        }
    }
}

pub struct Renderer {
    token: usize,
    font: *mut GpFontFamily,
    semibold: *mut GpFontFamily,
    symbols: *mut GpFontFamily,
    serif: *mut GpFontFamily,
    art: Option<Artwork>,
    avatar: Option<Artwork>,
    avatar_source: String,
    icons: RefCell<HashMap<String, *mut GpBitmap>>,
    fonts: RefCell<HashMap<(i32, Face), *mut GpFont>>,
    surface: RefCell<Option<Surface>>,
}

struct Surface {
    width: i32,
    height: i32,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    image: *mut GpBitmap,
}
impl Surface {
    unsafe fn new(width: i32, height: i32) -> Option<Self> {
        let mut info: BITMAPINFO = mem::zeroed();
        info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let dc = CreateCompatibleDC(ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut pixels = ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
        if bitmap.is_null() || pixels.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let mut image = ptr::null_mut();
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            0x000e200b,
            pixels.cast(),
            &mut image,
        ) != 0
        {
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some(Self {
            width,
            height,
            dc,
            bitmap,
            old,
            image,
        })
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.image.cast());
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Regular,
    Semibold,
    Symbols,
    Serif,
    SerifBold,
}

struct Artwork {
    bytes: Arc<Vec<u8>>,
    image: *mut GpBitmap,
    /// Square-cropped copy used for the player cover.
    cover: *mut GpBitmap,
    /// Three colours taken from the cover, washed behind the player.
    wash: Option<[u32; 3]>,
    stream: *mut std::ffi::c_void,
}

impl Drop for Artwork {
    fn drop(&mut self) {
        unsafe {
            if !self.cover.is_null() {
                GdipDisposeImage(self.cover.cast());
            }
            if !self.image.is_null() {
                GdipDisposeImage(self.image.cast());
            }
            if !self.stream.is_null() {
                let vtable = *(self.stream as *mut *mut *mut std::ffi::c_void);
                let release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
                    mem::transmute(*vtable.add(2));
                release(self.stream);
            }
        }
    }
}

impl Artwork {
    fn new(bytes: Arc<Vec<u8>>) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        unsafe {
            let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
            if stream.is_null() {
                return None;
            }
            let mut artwork = Self {
                bytes,
                image: ptr::null_mut(),
                cover: ptr::null_mut(),
                wash: None,
                stream,
            };
            if GdipCreateBitmapFromStream(stream, &mut artwork.image) == 0 {
                artwork.cover = square_copy(artwork.image, 256);
                artwork.wash = wash_colors(artwork.cover);
                Some(artwork)
            } else {
                None
            }
        }
    }
}

impl Renderer {
    pub fn new() -> Option<Self> {
        unsafe {
            let startup = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            let mut token = 0;
            if GdiplusStartup(&mut token, &startup, ptr::null_mut()) != 0 {
                return None;
            }
            let mut font = ptr::null_mut();
            let name: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
            if GdipCreateFontFamilyFromName(name.as_ptr(), ptr::null_mut(), &mut font) != 0 {
                GdipGetGenericFontFamilySansSerif(&mut font);
            }
            let semibold = family("Segoe UI Semibold");
            let mut symbols = family("Segoe Fluent Icons");
            if symbols.is_null() {
                symbols = family("Segoe MDL2 Assets");
            }
            let serif = family("Cambria");
            Some(Self {
                token,
                serif,
                font,
                semibold,
                symbols,
                art: None,
                avatar: None,
                avatar_source: String::new(),
                icons: RefCell::new(HashMap::new()),
                fonts: RefCell::new(HashMap::new()),
                surface: RefCell::new(None),
            })
        }
    }

    pub fn artwork(&mut self, bytes: &Arc<Vec<u8>>) {
        if self
            .art
            .as_ref()
            .is_some_and(|a| Arc::ptr_eq(&a.bytes, bytes))
        {
            return;
        }
        self.art = Artwork::new(bytes.clone());
    }

    pub fn call_avatar(&mut self, source: &str) {
        if source == self.avatar_source {
            return;
        }
        self.avatar_source = source.into();
        self.avatar = local_avatar(source).and_then(|bytes| Artwork::new(Arc::new(bytes)));
    }

    pub fn release_surface(&self) {
        self.surface.borrow_mut().take();
    }

    pub fn frame(
        &self,
        hwnd: HWND,
        x: i32,
        y: i32,
        (width, height): (i32, i32),
        scale: f32,
        opacity: u8,
        draw: impl FnOnce(&Canvas),
    ) -> bool {
        unsafe {
            let Some(dc) = self.render_to_surface(width, height, scale, draw) else {
                return false;
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                ptr::null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: width,
                    cy: height,
                },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }

    /// Renders a frame to the offscreen DIB surface and blits it onto a standard Win32 window.
    pub fn paint_window(
        &self,
        hwnd: HWND,
        w: f32,
        h: f32,
        scale: f32,
        draw: impl FnOnce(&Canvas),
    ) -> bool {
        unsafe {
            let mut ps: PAINTSTRUCT = mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if hdc.is_null() {
                return false;
            }
            let width = (w * scale).ceil() as i32;
            let height = (h * scale).ceil() as i32;
            let mut ok = false;
            if let Some(dc) = self.render_to_surface(width, height, scale, draw) {
                ok = BitBlt(hdc, 0, 0, width, height, dc, 0, 0, SRCCOPY) != 0;
            }
            EndPaint(hwnd, &ps);
            ok
        }
    }

    unsafe fn render_to_surface(
        &self,
        width: i32,
        height: i32,
        scale: f32,
        draw: impl FnOnce(&Canvas),
    ) -> Option<HDC> {
        if width < 1 || height < 1 {
            return None;
        }
        let mut surface = self.surface.borrow_mut();
        if surface
            .as_ref()
            .is_none_or(|surface| {
                surface.width < width
                    || surface.height < height
                    || surface.width > (width * 2 + 256).max(640)
                    || surface.height > (height * 2 + 256).max(640)
            })
        {
            // Rounded up so a resize animation does not allocate a bitmap every frame.
            *surface = Surface::new((width + 127) & !127, (height + 127) & !127);
        }
        let surface = surface.as_ref()?;
        let mut graphics = ptr::null_mut();
        if GdipGetImageGraphicsContext(surface.image.cast(), &mut graphics) != 0 {
            return None;
        }
        GdipGraphicsClear(graphics, 0);
        // The surface may be larger than this frame.
        GdipSetClipRect(graphics, 0.0, 0.0, width as f32, height as f32, CombineModeReplace);
        GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias8x8);
        GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAliasGridFit);
        GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
        GdipScaleWorldTransform(graphics, scale, scale, MatrixOrderPrepend);
        let canvas = Canvas {
            graphics,
            font: self.font,
            semibold: self.semibold,
            symbols: self.symbols,
            serif: self.serif,
            ornate: Cell::new(false),
            cover: self
                .art
                .as_ref()
                .map(|a| a.cover)
                .unwrap_or(ptr::null_mut()),
            wash: self.art.as_ref().and_then(|a| a.wash),
            icons: &self.icons,
            fonts: &self.fonts,
            image: self
                .art
                .as_ref()
                .map(|a| a.image)
                .unwrap_or(ptr::null_mut()),
            avatar: self
                .avatar
                .as_ref()
                .map(|a| a.image)
                .unwrap_or(ptr::null_mut()),
            alpha: Cell::new(1.0),
        };
        draw(&canvas);
        GdipDeleteGraphics(graphics);
        Some(surface.dc)
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.art = None;
        self.avatar = None;
        self.surface.get_mut().take();
        unsafe {
            for (_, image) in self.icons.get_mut().drain() {
                if !image.is_null() {
                    GdipDisposeImage(image.cast());
                }
            }
            for (_, font) in self.fonts.get_mut().drain() {
                GdipDeleteFont(font);
            }
            for family in [self.font, self.semibold, self.symbols, self.serif] {
                if !family.is_null() {
                    GdipDeleteFontFamily(family);
                }
            }
            GdiplusShutdown(self.token);
        }
    }
}

pub struct Canvas<'a> {
    graphics: *mut GpGraphics,
    font: *mut GpFontFamily,
    semibold: *mut GpFontFamily,
    symbols: *mut GpFontFamily,
    serif: *mut GpFontFamily,
    /// Set while drawing an ornate theme so text uses the serif face.
    ornate: Cell<bool>,
    cover: *mut GpBitmap,
    wash: Option<[u32; 3]>,
    image: *mut GpBitmap,
    avatar: *mut GpBitmap,
    icons: &'a RefCell<HashMap<String, *mut GpBitmap>>,
    fonts: &'a RefCell<HashMap<(i32, Face), *mut GpFont>>,
    alpha: Cell<f32>,
}

impl Canvas<'_> {
    fn color(&self, argb: u32) -> u32 {
        let mul = self.alpha.get();
        if mul >= 0.999 {
            return argb;
        }
        let a = (((argb >> 24) & 0xff) as f32 * mul)
            .round()
            .clamp(0.0, 255.0) as u32;
        (argb & 0x00ff_ffff) | (a << 24)
    }

    pub fn with_alpha(&self, alpha: f32, draw: impl FnOnce()) {
        let prev = self.alpha.get();
        let next = (prev * alpha).clamp(0.0, 1.0);
        if next <= 0.004 {
            return;
        }
        self.alpha.set(next);
        draw();
        self.alpha.set(prev);
    }

    pub fn clip_rounded(&self, rect: Rect, radius: f32, draw: impl FnOnce()) {
        unsafe {
            let path = round_path(rect, radius);
            if path.is_null() {
                draw();
                return;
            }
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipSetClipPath(self.graphics, path, CombineModeIntersect);
            GdipDeletePath(path);
            draw();
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    pub fn translated(&self, dx: f32, dy: f32, draw: impl FnOnce()) {
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            draw();
            return;
        }
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipTranslateWorldTransform(self.graphics, dx, dy, MatrixOrderPrepend);
            draw();
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    /// Draws scaled by `factor` around (`x`, `y`).
    pub fn scaled(&self, factor: f32, x: f32, y: f32, draw: impl FnOnce()) {
        if (factor - 1.0).abs() < 0.001 {
            draw();
            return;
        }
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipTranslateWorldTransform(self.graphics, x, y, MatrixOrderPrepend);
            GdipScaleWorldTransform(self.graphics, factor, factor, MatrixOrderPrepend);
            GdipTranslateWorldTransform(self.graphics, -x, -y, MatrixOrderPrepend);
            draw();
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    /// Grid-fitted text snaps to whole pixels, which makes moving text shiver.
    pub fn set_moving(&self, moving: bool) {
        let hint = if moving {
            TextRenderingHintAntiAlias
        } else {
            TextRenderingHintAntiAliasGridFit
        };
        let interp = if moving {
            InterpolationModeBilinear
        } else {
            InterpolationModeHighQualityBicubic
        };
        unsafe {
            GdipSetTextRenderingHint(self.graphics, hint);
            GdipSetInterpolationMode(self.graphics, interp);
        }
    }

    pub fn headphones(&self, x: f32, y: f32, color: u32) {
        let tinted = self.color(color);
        unsafe {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(tinted, 1.8, UnitPixel, &mut pen) == 0 {
                GdipDrawArc(self.graphics, pen, x + 1.0, y, 16.0, 16.0, 180.0, 180.0);
                GdipDeletePen(pen);
            }
        }
        self.rounded(Rect::new(x, y + 7.0, 4.6, 8.0), 2.0, color, None);
        self.rounded(Rect::new(x + 14.0, y + 7.0, 4.6, 8.0), 2.0, color, None);
    }

    pub fn rounded(&self, rect: Rect, radius: f32, fill: u32, stroke: Option<u32>) {
        self.rounded_stroke(rect, radius, fill, stroke.map(|c| (c, 1.0)));
    }

    pub fn rounded_stroke(
        &self,
        rect: Rect,
        radius: f32,
        fill: u32,
        stroke: Option<(u32, f32)>,
    ) {
        let fill = self.color(fill);
        let stroke = stroke.map(|(c, w)| (self.color(c), w));
        unsafe {
            let path = round_path(rect, radius);
            if path.is_null() {
                return;
            }
            if (fill >> 24) > 0 {
                let brush = solid(fill);
                GdipFillPath(self.graphics, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            if let Some((color, width)) = stroke {
                if (color >> 24) > 0 {
                    let mut pen = ptr::null_mut();
                    if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 {
                        GdipDrawPath(self.graphics, pen, path);
                        GdipDeletePen(pen);
                    }
                }
            }
            GdipDeletePath(path);
        }
    }

    pub fn circle(&self, x: f32, y: f32, diameter: f32, fill: u32) {
        let fill = self.color(fill);
        if (fill >> 24) == 0 {
            return;
        }
        unsafe {
            let brush = solid(fill);
            GdipFillEllipse(self.graphics, brush.cast(), x, y, diameter, diameter);
            GdipDeleteBrush(brush.cast());
        }
    }

    pub fn gradient(&self, rect: Rect, radius: f32, colors: [u32; 3], phase: f32, border: u32) {
        let colors = [
            self.color(colors[0]),
            self.color(colors[1]),
            self.color(colors[2]),
        ];
        let border = self.color(border);
        unsafe {
            let path = round_path(rect, radius);
            let angle = 30.0 + 120.0 * (phase * 0.47).sin();
            let mut brush = ptr::null_mut();
            if GdipCreateLineBrushFromRectWithAngle(
                &rect.gdip(),
                colors[0],
                colors[2],
                angle,
                1,
                WrapModeTileFlipXY,
                &mut brush,
            ) == 0
            {
                let midpoint = 0.48 + 0.26 * phase.sin();
                GdipSetLinePresetBlend(brush, colors.as_ptr(), [0.0, midpoint, 1.0].as_ptr(), 3);
                GdipFillPath(self.graphics, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(border, 1.0, UnitPixel, &mut pen) == 0 {
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn set_ornate(&self, ornate: bool) {
        self.ornate.set(ornate);
    }

    unsafe fn font_for(&self, size: f32, face: Face) -> *mut GpFont {
        let face = match face {
            Face::Regular if self.ornate.get() && !self.serif.is_null() => Face::Serif,
            Face::Semibold if self.ornate.get() && !self.serif.is_null() => Face::SerifBold,
            other => other,
        };
        let key = ((size * 10.0).round() as i32, face);
        *self.fonts.borrow_mut().entry(key).or_insert_with(|| {
            let (family, style) = match face {
                Face::Semibold if !self.semibold.is_null() => (self.semibold, FontStyleRegular),
                Face::Semibold => (self.font, FontStyleBold),
                Face::Symbols if !self.symbols.is_null() => (self.symbols, FontStyleRegular),
                Face::Serif => (self.serif, FontStyleRegular),
                Face::SerifBold => (self.serif, FontStyleBold),
                _ => (self.font, FontStyleRegular),
            };
            let mut font = ptr::null_mut();
            GdipCreateFont(family, size, style, UnitPixel, &mut font);
            font
        })
    }

    /// Width of a single line of text, without GDI+'s default side padding.
    pub fn measure(&self, value: &str, size: f32, bold: bool) -> f32 {
        let value: Vec<u16> = value.encode_utf16().collect();
        if value.is_empty() {
            return 0.0;
        }
        unsafe {
            let font = self.font_for(size, if bold { Face::Semibold } else { Face::Regular });
            let mut format = ptr::null_mut();
            GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut format);
            let layout = Rect::new(0.0, 0.0, 2000.0, size * 3.0).gdip();
            let mut bounds: RectF = mem::zeroed();
            GdipMeasureString(
                self.graphics,
                value.as_ptr(),
                value.len() as i32,
                font,
                &layout,
                format,
                &mut bounds,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            GdipDeleteStringFormat(format);
            (bounds.Width - size / 3.0).max(0.0)
        }
    }

    /// Left-aligned text whose first glyph starts at `x`, sized to fit.
    pub fn text_left(
        &self,
        value: &str,
        x: f32,
        y: f32,
        h: f32,
        size: f32,
        color: u32,
        bold: bool,
    ) {
        let width = self.measure(value, size, bold) + size;
        let rect = Rect::new(x - size / 6.0, y, width, h);
        self.draw_text(value, rect, size, color, bold, false, false);
    }

    /// A glyph from the Windows symbol font, centred in `rect`.
    pub fn icon(&self, glyph: char, rect: Rect, size: f32, color: u32) {
        let color = self.color(color);
        if (color >> 24) == 0 {
            return;
        }
        let mut buffer = [0u16; 2];
        let value = glyph.encode_utf16(&mut buffer);
        unsafe {
            let font = self.font_for(size, Face::Symbols);
            if font.is_null() {
                return;
            }
            let mut format = ptr::null_mut();
            GdipCreateStringFormat(StringFormatFlagsNoWrap | StringFormatFlagsNoClip, 0, &mut format);
            GdipSetStringFormatAlign(format, StringAlignmentCenter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            let brush = solid(color);
            GdipDrawString(
                self.graphics,
                value.as_ptr(),
                value.len() as i32,
                font,
                &rect.gdip(),
                format,
                brush.cast(),
            );
            GdipDeleteBrush(brush.cast());
            GdipDeleteStringFormat(format);
        }
    }

    /// Stroked arc around (`x`, `y`); angles in degrees, clockwise from three o'clock.
    pub fn arc(&self, x: f32, y: f32, radius: f32, start: f32, sweep: f32, width: f32, color: u32) {
        let color = self.color(color);
        unsafe {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                let d = radius * 2.0;
                GdipDrawArc(self.graphics, pen, x - radius, y - radius, d, d, start, sweep);
                GdipDeletePen(pen);
            }
        }
    }

    /// Outline of an ellipse centred on (`x`, `y`), tilted by `angle` degrees.
    pub fn ring(&self, x: f32, y: f32, rx: f32, ry: f32, angle: f32, width: f32, color: u32) {
        let color = self.color(color);
        unsafe {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(color, width, UnitPixel, &mut pen) == 0 {
                let mut saved = 0;
                GdipSaveGraphics(self.graphics, &mut saved);
                GdipTranslateWorldTransform(self.graphics, x, y, MatrixOrderPrepend);
                GdipRotateWorldTransform(self.graphics, angle, MatrixOrderPrepend);
                GdipDrawEllipse(self.graphics, pen, -rx, -ry, rx * 2.0, ry * 2.0);
                GdipRestoreGraphics(self.graphics, saved);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn dashed(&self, rect: Rect, radius: f32, color: u32) {
        let color = self.color(color);
        unsafe {
            let path = round_path(rect, radius);
            if path.is_null() {
                return;
            }
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(color, 1.0, UnitPixel, &mut pen) == 0 {
                GdipSetPenDashStyle(pen, DashStyleDash);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    pub fn triangle(&self, points: [(f32, f32); 3], fill: u32) {
        self.polygon(&points, fill);
    }

    pub fn polygon(&self, points: &[(f32, f32)], fill: u32) {
        let fill = self.color(fill);
        let points: Vec<PointF> = points.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        unsafe {
            let brush = solid(fill);
            GdipFillPolygon(
                self.graphics,
                brush.cast(),
                points.as_ptr(),
                points.len() as i32,
                FillModeAlternate,
            );
            GdipDeleteBrush(brush.cast());
        }
    }

    /// Smooth closed shape through `points`, filled and outlined.
    pub fn blob(&self, points: &[(f32, f32)], fill: u32, stroke: u32, width: f32) {
        let fill = self.color(fill);
        let stroke = self.color(stroke);
        let points: Vec<PointF> = points.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        unsafe {
            let mut path = ptr::null_mut();
            if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
                return;
            }
            GdipAddPathClosedCurve2(path, points.as_ptr(), points.len() as i32, 0.5);
            if (fill >> 24) > 0 {
                let brush = solid(fill);
                GdipFillPath(self.graphics, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            let mut pen = ptr::null_mut();
            if (stroke >> 24) > 0 && GdipCreatePen1(stroke, width, UnitPixel, &mut pen) == 0 {
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// Previous / next track glyph centred on (`x`, `y`).
    pub fn skip(&self, x: f32, y: f32, forward: bool, color: u32) {
        let side = if forward { 1.0 } else { -1.0 };
        self.triangle(
            [
                (x - 5.5 * side, y - 6.5),
                (x + 4.0 * side, y),
                (x - 5.5 * side, y + 6.5),
            ],
            color,
        );
        self.rounded(
            Rect::new(x + 4.5 * side - 1.25, y - 6.5, 2.5, 13.0),
            1.0,
            color,
            None,
        );
    }

    pub fn spotify(&self, x: f32, y: f32, d: f32, color: u32, wave: u32) {
        self.circle(x, y, d, color);
        let wave = self.color(wave);
        unsafe {
            for (inset, top, width) in [(0.18, 0.28, 1.5), (0.23, 0.46, 1.25), (0.28, 0.63, 1.1)] {
                let mut pen = ptr::null_mut();
                if GdipCreatePen1(wave, width, UnitPixel, &mut pen) == 0 {
                    GdipSetPenStartCap(pen, LineCapRound);
                    GdipSetPenEndCap(pen, LineCapRound);
                    let span = d * (1.0 - inset * 2.0);
                    GdipDrawArc(
                        self.graphics,
                        pen,
                        x + d * inset,
                        y + d * top,
                        span,
                        span * 0.6,
                        215.0,
                        110.0,
                    );
                    GdipDeletePen(pen);
                }
            }
        }
    }

    /// The album cover as a rounded square, or a placeholder when there is none.
    pub fn cover(&self, rect: Rect, radius: f32, fallback: u32, note: u32) {
        if self.cover.is_null() {
            self.rounded(rect, radius, fallback, None);
            self.text("♫", rect, rect.h * 0.34, note, false, true);
        } else {
            self.textured(self.cover, rect, radius);
        }
    }

    /// Soft wash of the cover's colours behind the player, dimmed by `veil`.
    ///
    /// A gradient rather than a stretched picture: the picture took most of each frame,
    /// which made every animation stutter.
    pub fn backdrop(&self, rect: Rect, radius: f32, veil: u32) {
        let Some(colors) = self.wash else {
            return;
        };
        let amount = veil >> 24;
        let dim = |color: u32| {
            let channel = |shift: u32| {
                ((color >> shift & 255) * (255 - amount) + (veil >> shift & 255) * amount) / 255
            };
            0xff00_0000 | channel(16) << 16 | channel(8) << 8 | channel(0)
        };
        self.gradient(rect, radius, colors.map(dim), 0.0, 0);
    }

    /// Fills a rounded rectangle with a stretched image, keeping edges antialiased and
    /// honouring the current fade.
    fn textured(&self, image: *mut GpBitmap, rect: Rect, radius: f32) {
        unsafe {
            let (mut width, mut height) = (0, 0);
            GdipGetImageWidth(image.cast(), &mut width);
            GdipGetImageHeight(image.cast(), &mut height);
            if width == 0 || height == 0 {
                return;
            }
            let mut attributes = ptr::null_mut();
            if GdipCreateImageAttributes(&mut attributes) != 0 {
                return;
            }
            let mut matrix = ColorMatrix { m: [0.0; 25] };
            for i in 0..5 {
                matrix.m[i * 6] = 1.0;
            }
            matrix.m[18] = self.alpha.get();
            GdipSetImageAttributesColorMatrix(
                attributes,
                ColorAdjustTypeDefault,
                1,
                &matrix,
                ptr::null(),
                ColorMatrixFlagsDefault,
            );
            let mut brush = ptr::null_mut();
            let path = round_path(rect, radius);
            if !path.is_null()
                && GdipCreateTextureIA(
                    image.cast(),
                    attributes,
                    0.0,
                    0.0,
                    width as f32,
                    height as f32,
                    &mut brush,
                ) == 0
            {
                GdipSetTextureWrapMode(brush, WrapModeTileFlipXY);
                GdipTranslateTextureTransform(brush, rect.x, rect.y, MatrixOrderPrepend);
                GdipScaleTextureTransform(
                    brush,
                    rect.w / width as f32,
                    rect.h / height as f32,
                    MatrixOrderPrepend,
                );
                GdipFillPath(self.graphics, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            if !path.is_null() {
                GdipDeletePath(path);
            }
            GdipDisposeImageAttributes(attributes);
        }
    }

    pub fn text(&self, value: &str, rect: Rect, size: f32, color: u32, bold: bool, center: bool) {
        self.draw_text(value, rect, size, color, bold, center, false);
    }

    pub fn wrapped(
        &self,
        value: &str,
        rect: Rect,
        size: f32,
        color: u32,
        bold: bool,
        center: bool,
    ) {
        self.draw_text(value, rect, size, color, bold, center, true);
    }

    fn draw_text(
        &self,
        value: &str,
        rect: Rect,
        size: f32,
        color: u32,
        bold: bool,
        center: bool,
        wrap: bool,
    ) {
        if value.is_empty() || rect.w <= 0.0 || rect.h <= 0.0 || self.font.is_null() {
            return;
        }
        let value: Vec<u16> = value.encode_utf16().collect();
        unsafe {
            let font = self.font_for(size, if bold { Face::Semibold } else { Face::Regular });
            if font.is_null() {
                return;
            }
            let mut format = ptr::null_mut();
            GdipCreateStringFormat(
                if wrap { 0 } else { StringFormatFlagsNoWrap },
                0,
                &mut format,
            );
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipSetStringFormatAlign(
                format,
                if center {
                    StringAlignmentCenter
                } else {
                    StringAlignmentNear
                },
            );
            let color = self.color(color);
            if (color >> 24) > 0 {
                let brush = solid(color);
                GdipDrawString(
                    self.graphics,
                    value.as_ptr(),
                    value.len() as i32,
                    font,
                    &rect.gdip(),
                    format,
                    brush.cast(),
                );
                GdipDeleteBrush(brush.cast());
            }
            GdipDeleteStringFormat(format);
        }
    }

    pub fn clip(&self, rect: Rect, draw: impl FnOnce()) {
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.graphics, &mut state);
            GdipSetClipRect(
                self.graphics,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                CombineModeIntersect,
            );
            draw();
            GdipRestoreGraphics(self.graphics, state);
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: u32) {
        let color = self.color(color);
        if (color >> 24) == 0 {
            return;
        }
        unsafe {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(color, thickness, UnitPixel, &mut pen) == 0 {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawLine(self.graphics, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    pub fn disc(&self, rect: Rect, tint: u32, angle: f32) {
        let d = rect.w.min(rect.h);
        self.circle(rect.x, rect.y, d, 0xff090b14);
        unsafe {
            let mut pen = ptr::null_mut();
            if GdipCreatePen1(self.color(0x60d7dfff), 0.8, UnitPixel, &mut pen) == 0 {
                for inset in [2.0, 5.0, 8.0] {
                    GdipDrawEllipse(
                        self.graphics,
                        pen,
                        rect.x + inset,
                        rect.y + inset,
                        d - inset * 2.0,
                        d - inset * 2.0,
                    );
                }
                GdipDeletePen(pen);
            }
            let mut saved = 0;
            GdipSaveGraphics(self.graphics, &mut saved);
            GdipTranslateWorldTransform(
                self.graphics,
                rect.x + d / 2.0,
                rect.y + d / 2.0,
                MatrixOrderPrepend,
            );
            GdipRotateWorldTransform(self.graphics, angle, MatrixOrderPrepend);
            let inset = d * 0.12;
            let art = Rect::new(
                -d / 2.0 + inset,
                -d / 2.0 + inset,
                d - 2.0 * inset,
                d - 2.0 * inset,
            );
            if !self.image.is_null() && self.alpha.get() > 0.18 {
                self.image_at(self.image, art, art.w / 2.0);
                let fade = ((1.0 - self.alpha.get()) * 255.0).round() as u32;
                if fade > 6 {
                    let veil = (0x0009_0b14) | (fade.min(255) << 24);
                    let brush = solid(veil);
                    GdipFillEllipse(self.graphics, brush.cast(), art.x, art.y, art.w, art.h);
                    GdipDeleteBrush(brush.cast());
                }
            } else {
                self.circle(art.x, art.y, art.w, tint);
                self.text("♫", art, d * 0.28, 0xff0a1424, true, true);
            }
            GdipRestoreGraphics(self.graphics, saved);
        }
        let hub = (d * 0.08).max(3.0);
        self.circle(
            rect.x + (d - hub) / 2.0,
            rect.y + (d - hub) / 2.0,
            hub,
            0xff10131b,
        );
    }

    pub fn app_icon(
        &self,
        key: &str,
        target: &str,
        icon_uri: &str,
        name: &str,
        rect: Rect,
        theme: crate::config::Theme,
    ) {
        let image = {
            let mut icons = self.icons.borrow_mut();
            if icons.len() >= 64 && !icons.contains_key(key) {
                if let Some(old) = icons.keys().next().cloned() {
                    if let Some(image) = icons.remove(&old) {
                        if !image.is_null() {
                            unsafe {
                                GdipDisposeImage(image.cast());
                            }
                        }
                    }
                }
            }
            *icons
                .entry(key.to_owned())
                .or_insert_with(|| icon_bitmap(target, icon_uri))
        };
        if image.is_null() || self.alpha.get() <= 0.18 {
            self.rounded(rect, 10.0, theme.border, None);
            self.text(
                &name
                    .chars()
                    .next()
                    .unwrap_or('A')
                    .to_uppercase()
                    .to_string(),
                rect,
                rect.h * 0.5,
                theme.accent,
                true,
                true,
            );
        } else {
            unsafe {
                GdipDrawImageRect(self.graphics, image.cast(), rect.x, rect.y, rect.w, rect.h);
            }
            let fade = ((1.0 - self.alpha.get()) * 255.0).round() as u32;
            if fade > 6 {
                let veil = (theme.card & 0x00ff_ffff) | (fade.min(255) << 24);
                let prev = self.alpha.replace(1.0);
                self.rounded(rect, 8.0, veil, None);
                self.alpha.set(prev);
            }
        }
    }

    pub fn caller(&self, rect: Rect, fallback: u32, tint: u32) {
        self.circle(rect.x, rect.y, rect.w, fallback);
        if self.avatar.is_null() || self.alpha.get() <= 0.18 {
            self.text("☎", rect, 23.0, tint, true, true);
        } else {
            self.image_at(self.avatar, rect, rect.w / 2.0);
        }
    }

    fn image_at(&self, image: *mut GpBitmap, rect: Rect, radius: f32) {
        unsafe {
            let mut width = 0;
            let mut height = 0;
            GdipGetImageWidth(image.cast(), &mut width);
            GdipGetImageHeight(image.cast(), &mut height);
            if width == 0 || height == 0 {
                return;
            }
            let size = width.min(height) as f32;
            let path = round_path(rect, radius);
            if path.is_null() {
                return;
            }
            let mut saved = 0;
            GdipSaveGraphics(self.graphics, &mut saved);
            GdipSetClipPath(self.graphics, path, CombineModeIntersect);
            GdipDrawImageRectRect(
                self.graphics,
                image.cast(),
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                (width as f32 - size) / 2.0,
                (height as f32 - size) / 2.0,
                size,
                size,
                UnitPixel,
                ptr::null(),
                0,
                ptr::null_mut(),
            );
            GdipRestoreGraphics(self.graphics, saved);
            GdipDeletePath(path);
        }
    }

    pub fn battery(
        &self,
        x: f32,
        y: f32,
        percent: u8,
        charging: bool,
        theme: crate::config::Theme,
    ) {
        self.rounded(
            Rect::new(x, y, 23.0, 11.0),
            3.0,
            0x00000000,
            Some(theme.muted),
        );
        self.rounded(
            Rect::new(x + 24.0, y + 3.5, 2.0, 4.0),
            1.0,
            theme.muted,
            None,
        );
        let fill = ((percent as f32 / 100.0) * 19.0).max(1.0);
        self.rounded(
            Rect::new(x + 2.0, y + 2.0, fill, 7.0),
            2.0,
            if charging {
                theme.positive
            } else if percent < 20 {
                theme.danger
            } else {
                theme.accent
            },
            None,
        );
    }
}

fn icon_bitmap(target: &str, uri: &str) -> *mut GpBitmap {
    if target.is_empty() {
        return ptr::null_mut();
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    unsafe {
        let mut icon: HICON = ptr::null_mut();
        let mut info: SHFILEINFOW = mem::zeroed();
        let flags = SHGFI_ICON | SHGFI_LARGEICON;
        let path = PathBuf::from(target);
        let is_file = path.is_absolute() && !target.starts_with("\\\\");
        let path = if is_file {
            Some(target.to_owned())
        } else if target.to_ascii_lowercase().ends_with(".exe") && !target.contains(['\\', '/']) {
            let mut output = [0u16; 1024];
            let size = SearchPathW(
                ptr::null(),
                wide(target).as_ptr(),
                ptr::null(),
                output.len() as u32,
                output.as_mut_ptr(),
                ptr::null_mut(),
            );
            (size > 0 && size < output.len() as u32)
                .then(|| String::from_utf16_lossy(&output[..size as usize]))
        } else {
            None
        };
        if let Some(path) = path {
            if SHGetFileInfoW(
                wide(&path).as_ptr(),
                0,
                &mut info,
                mem::size_of::<SHFILEINFOW>() as u32,
                flags,
            ) != 0
            {
                icon = info.hIcon;
            }
        } else if !target.contains("://") && !target.starts_with("\\\\") {
            let shell = if target == "ms-settings:" {
                "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel".to_owned()
            } else if target.starts_with("shell:") {
                target.to_owned()
            } else {
                format!("shell:AppsFolder\\{target}")
            };
            let mut pidl = ptr::null_mut();
            if SHParseDisplayName(
                wide(&shell).as_ptr(),
                ptr::null_mut(),
                &mut pidl,
                0,
                ptr::null_mut(),
            ) >= 0
                && !pidl.is_null()
            {
                if SHGetFileInfoW(
                    pidl.cast(),
                    0,
                    &mut info,
                    mem::size_of::<SHFILEINFOW>() as u32,
                    flags | SHGFI_PIDL,
                ) != 0
                {
                    icon = info.hIcon;
                }
                CoTaskMemFree(pidl.cast());
            }
        }
        let mut bitmap = ptr::null_mut();
        if !icon.is_null() {
            GdipCreateBitmapFromHICON(icon, &mut bitmap);
            DestroyIcon(icon);
        }
        if bitmap.is_null() {
            if let Some((family, _)) = target.split_once('!') {
                if let Some(relative) = uri.strip_prefix("ms-appdata:///local/") {
                    if !relative.contains("..") && !family.contains(['\\', '/', ':']) {
                        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
                            let path = PathBuf::from(root)
                                .join("Packages")
                                .join(family)
                                .join("LocalState")
                                .join(relative);
                            if path.is_file() {
                                GdipCreateBitmapFromFile(
                                    wide(&path.to_string_lossy()).as_ptr(),
                                    &mut bitmap,
                                );
                            }
                        }
                    }
                }
            }
        }
        bitmap
    }
}

fn local_avatar(source: &str) -> Option<Vec<u8>> {
    if source.is_empty() {
        return None;
    }
    let value = source.strip_prefix("file:///").unwrap_or(source);
    let mut decoded = Vec::with_capacity(value.len());
    let mut bytes = value.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = (bytes.next()? as char).to_digit(16)?;
            let low = (bytes.next()? as char).to_digit(16)?;
            decoded.push((high * 16 + low) as u8);
        } else {
            decoded.push(byte);
        }
    }
    let path = PathBuf::from(String::from_utf8(decoded).ok()?);
    if !path.is_absolute() {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    if !path.starts_with(&root) {
        return None;
    }
    let root = fs::canonicalize(root).ok()?;
    let path = fs::canonicalize(path).ok()?;
    if !path.starts_with(root) || fs::metadata(&path).ok()?.len() > 2_000_000 {
        return None;
    }
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "gif" => fs::read(path).ok(),
        _ => None,
    }
}

unsafe fn family(name: &str) -> *mut GpFontFamily {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut family = ptr::null_mut();
    if GdipCreateFontFamilyFromName(name.as_ptr(), ptr::null_mut(), &mut family) != 0 {
        return ptr::null_mut();
    }
    family
}

/// Average colours from the left, middle and right of `cover`.
unsafe fn wash_colors(cover: *mut GpBitmap) -> Option<[u32; 3]> {
    let tiny = square_copy(cover, 6);
    if tiny.is_null() {
        return None;
    }
    let mut colors = [0u32; 3];
    for (color, (x, y)) in colors.iter_mut().zip([(1, 1), (3, 3), (4, 4)]) {
        GdipBitmapGetPixel(tiny, x, y, color);
    }
    GdipDisposeImage(tiny.cast());
    Some(colors)
}

/// Centre-cropped square resample of `source`.
unsafe fn square_copy(source: *mut GpBitmap, size: i32) -> *mut GpBitmap {
    let (mut width, mut height) = (0, 0);
    if source.is_null()
        || GdipGetImageWidth(source.cast(), &mut width) != 0
        || GdipGetImageHeight(source.cast(), &mut height) != 0
    {
        return ptr::null_mut();
    }
    let side = width.min(height) as f32;
    let mut copy = ptr::null_mut();
    // 0x000e200b is PixelFormat32bppPARGB.
    if side <= 0.0
        || GdipCreateBitmapFromScan0(size, size, 0, 0x000e200b, ptr::null(), &mut copy) != 0
    {
        return ptr::null_mut();
    }
    let mut graphics = ptr::null_mut();
    if GdipGetImageGraphicsContext(copy.cast(), &mut graphics) == 0 {
        GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
        GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
        // Mirror at the borders so resampling does not fade the edges to transparent.
        let mut attributes = ptr::null_mut();
        GdipCreateImageAttributes(&mut attributes);
        GdipSetImageAttributesWrapMode(attributes, WrapModeTileFlipXY, 0, 0);
        GdipDrawImageRectRect(
            graphics,
            source.cast(),
            0.0,
            0.0,
            size as f32,
            size as f32,
            (width as f32 - side) / 2.0,
            (height as f32 - side) / 2.0,
            side,
            side,
            UnitPixel,
            attributes,
            0,
            ptr::null_mut(),
        );
        GdipDisposeImageAttributes(attributes);
        GdipDeleteGraphics(graphics);
    }
    copy
}

unsafe fn solid(color: u32) -> *mut GpSolidFill {
    let mut brush = ptr::null_mut();
    GdipCreateSolidFill(color, &mut brush);
    brush
}

unsafe fn round_path(rect: Rect, radius: f32) -> *mut GpPath {
    let mut path = ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
        return ptr::null_mut();
    }
    let radius = radius.max(0.1).min(rect.h / 2.0).min(rect.w / 2.0);
    let d = radius * 2.0;
    GdipAddPathArc(path, rect.x, rect.y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, rect.x + rect.w - d, rect.y, d, d, 270.0, 90.0);
    GdipAddPathArc(
        path,
        rect.x + rect.w - d,
        rect.y + rect.h - d,
        d,
        d,
        0.0,
        90.0,
    );
    GdipAddPathArc(path, rect.x, rect.y + rect.h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}
