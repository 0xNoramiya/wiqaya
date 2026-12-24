//! Drawing: Direct2D on the GPU, shown through a transparent composition window.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Direct3D::*,
    Direct3D11::*,
    DirectComposition::*,
    DirectWrite::*,
    Dxgi::{Common::*, *},
};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{IUnknown, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};
use wiqaya_core::settings::Theme;
use wiqaya_core::words;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Color {
    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 255) as f32 / 255.0,
            g: ((rgb >> 8) & 255) as f32 / 255.0,
            b: (rgb & 255) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let m = |x: f32, y: f32| x + (y - x) * t.clamp(0.0, 1.0);
        Self { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: m(self.a, other.a) }
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
}

/// A theme's colours. Text on `page` and `lift` keeps a contrast of at least 4.5.
pub struct Palette {
    pub page: Color,
    /// Controls, and controls under the pointer.
    pub lift: Color,
    pub lift_more: Color,
    pub ayat: Color,
    /// The ayah being recited.
    pub lit: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub soft: Color,
    pub text: Color,
    /// The grain of the page.
    surface: Option<&'static [u8]>,
}

const fn palette_of(page: u32, lift: [u32; 2], ayat: [u32; 2], accent: [u32; 2], text: [u32; 2]) -> Palette {
    Palette {
        page: Color::hex(page),
        lift: Color::hex(lift[0]),
        lift_more: Color::hex(lift[1]),
        ayat: Color::hex(ayat[0]),
        lit: Color::hex(ayat[1]),
        accent: Color::hex(accent[0]),
        on_accent: Color::hex(accent[1]),
        soft: Color::hex(text[0]),
        text: Color::hex(text[1]),
        surface: None,
    }
}

const fn on(surface: &'static [u8], palette: Palette) -> Palette {
    Palette { surface: Some(surface), ..palette }
}

static KAIROUAN: Palette = on(
    include_bytes!("../../assets/themes/kairouan.jpg"),
    palette_of(0x15244A, [0x233766, 0x2F4780], [0xE6C675, 0xF0F1EC], [0xE6C675, 0x15244A], [0xAEBBD3, 0xF0F1EC]),
);
static MUSHAF: Palette = on(
    include_bytes!("../../assets/themes/mushaf.jpg"),
    palette_of(0xF5EFDD, [0xE8DFC6, 0xDACFB0], [0x1E1B16, 0x17705A], [0x1F5C4D, 0xF5EFDD], [0x665D4A, 0x221E18]),
);
static IZNIK: Palette = on(
    include_bytes!("../../assets/themes/iznik.jpg"),
    palette_of(0x06343A, [0x0E464D, 0x175A62], [0xF3F6F0, 0xF0876A], [0xF0876A, 0x06262B], [0x9CC6C5, 0xEFF5F1]),
);
static SHIRAZ: Palette = on(
    include_bytes!("../../assets/themes/shiraz.jpg"),
    palette_of(0xEBC4BC, [0xE0B0A7, 0xD39C93], [0x4A1024, 0x1B3A75], [0x7A1F3D, 0xFBEDE9], [0x6E3A40, 0x381019]),
);
static NIGHT: Palette =
    palette_of(0x000000, [0x1B1A18, 0x2A2825], [0xC9B27A, 0xF2EBDA], [0xC9B27A, 0x000000], [0x8F8A80, 0xC9C4B9]);

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Kairouan => &KAIROUAN,
        Theme::Mushaf => &MUSHAF,
        Theme::Iznik => &IZNIK,
        Theme::Shiraz => &SHIRAZ,
        Theme::Night => &NIGHT,
    }
}

const fn black(glow: u32) -> Palette {
    palette_of(0x000000, [0x1C1D20, 0x2A2C30], [glow, 0xF0F1EC], [glow, 0x000000], [0xB4BAC4, 0xF0F1EC])
}

/// The closed island is black in every theme, so it reads as part of the screen's edge.
pub fn closed(theme: Theme) -> &'static Palette {
    static GOLD: Palette = black(0xE6C675);
    static CORAL: Palette = black(0xF0876A);
    static ROSE: Palette = black(0xF0A9B5);
    static DIM: Palette = black(0xC9B27A);
    match theme {
        Theme::Kairouan | Theme::Mushaf => &GOLD,
        Theme::Iznik => &CORAL,
        Theme::Shiraz => &ROSE,
        Theme::Night => &DIM,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn grow(&self, by: f32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }

    /// The part inside `clip`, if any.
    pub fn within(&self, clip: &Rect) -> Option<Rect> {
        let x = self.x.max(clip.x);
        let y = self.y.max(clip.y);
        let r = (self.x + self.w).min(clip.x + clip.w);
        let b = (self.y + self.h).min(clip.y + clip.h);
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }

    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Face {
    /// Amiri Quran, for ayat.
    Quran,
    /// Amiri, for other Arabic.
    Arabic,
    /// Alegreya, for reading.
    Serif,
    /// Alegreya Sans, for controls.
    Sans,
    SansMedium,
    SansBold,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub face: Face,
    pub size: f32,
    pub line: f32,
}

impl Style {
    pub const fn new(face: Face, size: f32, line: f32) -> Self {
        Self { face, size, line }
    }

    pub fn scaled(self, by: f32) -> Self {
        Self { size: self.size * by, line: self.line * by, ..self }
    }
}

const FONTS: [&[u8]; 6] = [
    include_bytes!("../../assets/fonts/AmiriQuran-Regular.ttf"),
    include_bytes!("../../assets/fonts/Amiri-Regular.ttf"),
    include_bytes!("../../assets/fonts/Alegreya.ttf"),
    include_bytes!("../../assets/fonts/AlegreyaSans-Regular.ttf"),
    include_bytes!("../../assets/fonts/AlegreyaSans-Medium.ttf"),
    include_bytes!("../../assets/fonts/AlegreyaSans-Bold.ttf"),
];

/// Layouts not drawn for this many frames are dropped.
const KEEP_FRAMES: u64 = 240;

struct Kept {
    layout: IDWriteTextLayout,
    used: u64,
    /// How its words are coloured now.
    tints: Vec<Tint>,
}

/// How a word of an ayah is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Plain,
    /// Being recited, or just recited.
    Lit,
    /// Not shown at all, for someone who recites it from memory.
    Covered,
}

/// A word of the ayat on the page: which ayah, which word, and where in the text.
pub type Word = (usize, usize, std::ops::Range<usize>);

pub struct Gfx {
    ctx: ID2D1DeviceContext,
    factory: ID2D1Factory1,
    device: ID3D11Device,
    write: IDWriteFactory5,
    fonts: IDWriteFontCollection1,
    figures: IDWriteTypography,
    theme: Theme,
    brush: ID2D1SolidColorBrush,
    /// These two colour parts of the ayat, and layouts hold on to them.
    marks: ID2D1SolidColorBrush,
    lit: ID2D1SolidColorBrush,
    /// For covered words, which keep their place.
    clear: ID2D1SolidColorBrush,
    grain: Option<ID2D1BitmapBrush1>,
    layouts: HashMap<u64, Kept>,
    petals: HashMap<(u32, u32), ID2D1PathGeometry>,
    frame: u64,
}

impl Gfx {
    pub fn new(theme: Theme) -> Result<Self> {
        unsafe {
            let device = d3d_device()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx = factory
                .CreateDevice(&device.cast::<IDXGIDevice>()?)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // ClearType needs an opaque background, and the window is transparent.
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let write: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = write.CreateInMemoryFontFileLoader()?;
            write.RegisterFontFileLoader(&loader)?;
            let set = write.CreateFontSetBuilder()?;
            for font in FONTS {
                let file = loader.CreateInMemoryFontFileReference(&write, font.as_ptr().cast(), font.len() as u32, None)?;
                set.AddFontFile(&file)?;
            }
            let fonts = write.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;

            let figures = write.CreateTypography()?;
            for tag in [DWRITE_FONT_FEATURE_TAG_LINING_FIGURES, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES] {
                figures.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: tag, parameter: 1 })?;
            }

            let colors = palette(theme);
            let brush = ctx.CreateSolidColorBrush(&colors.text.d2d(), None)?;
            let marks = ctx.CreateSolidColorBrush(&colors.soft.d2d(), None)?;
            let lit = ctx.CreateSolidColorBrush(&colors.lit.d2d(), None)?;
            let clear = ctx.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Self {
                ctx,
                factory,
                device,
                write,
                fonts,
                figures,
                theme,
                brush,
                marks,
                lit,
                clear,
                grain: None,
                layouts: HashMap::new(),
                petals: HashMap::new(),
                frame: 0,
            })
        }
    }

    pub fn wear(&mut self, theme: Theme) {
        self.theme = theme;
        self.grain = None;
        let colors = palette(theme);
        unsafe {
            self.marks.SetColor(&colors.soft.d2d());
            self.lit.SetColor(&colors.lit.d2d());
        }
    }

    /// Unpacks the page's grain. Without it the page is one plain colour.
    pub fn warm(&mut self) {
        if self.grain.is_none()
            && let Some(jpeg) = palette(self.theme).surface
        {
            self.grain = self.unpack(jpeg).ok();
        }
    }

    fn unpack(&self, jpeg: &[u8]) -> Result<ID2D1BitmapBrush1> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromMemory(jpeg)?;
            let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let pixels = wic.CreateFormatConverter()?;
            pixels.Initialize(
                &decoder.GetFrame(0)?,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let bitmap = self.ctx.CreateBitmapFromWicBitmap(&pixels, None)?;
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_MIRROR,
                extendModeY: D2D1_EXTEND_MODE_MIRROR,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            self.ctx.CreateBitmapBrush(&bitmap, Some(&how), None)
        }
    }

    pub fn begin(&mut self, target: &ID2D1Bitmap1, scale: f32) {
        self.frame += 1;
        unsafe {
            self.ctx.SetTarget(target);
            self.ctx.SetDpi(96.0 * scale, 96.0 * scale);
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(Some(&D2D1_COLOR_F::default()));
        }
    }

    pub fn end(&mut self) -> Result<()> {
        let frame = self.frame;
        self.layouts.retain(|_, kept| frame - kept.used < KEEP_FRAMES);
        unsafe {
            let done = self.ctx.EndDraw(None, None);
            self.ctx.SetTarget(None);
            done
        }
    }

    /// Gives GPU and layout memory back while nothing is open.
    pub fn rest(&mut self) {
        self.layouts.clear();
        self.grain = None;
        unsafe {
            if let Ok(d) = self.device.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }

    fn ink(&self, color: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color.d2d()) };
        &self.brush
    }

    // --- Shapes ---

    pub fn fill(&self, r: Rect, radius: f32, color: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.ctx.FillRoundedRectangle(&shape, self.ink(color)) }
    }

    pub fn outline(&self, r: Rect, radius: f32, width: f32, color: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.grow(-width / 2.0).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.ctx.DrawRoundedRectangle(&shape, self.ink(color), width, None) }
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, color: Color) {
        let shape = D2D1_ELLIPSE { point: Vector2 { x, y }, radiusX: r, radiusY: r };
        unsafe { self.ctx.FillEllipse(&shape, self.ink(color)) }
    }

    pub fn polygon(&self, points: &[(f32, f32)], color: Color) {
        let shape = self.path(|sink| unsafe {
            sink.BeginFigure(v(points[0]), D2D1_FIGURE_BEGIN_FILLED);
            points[1..].iter().for_each(|p| sink.AddLine(v(*p)));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Ok(shape) = shape {
            unsafe { self.ctx.FillGeometry(&shape, self.ink(color), None) }
        }
    }

    pub fn plus(&self, x: f32, y: f32, down: bool, color: Color) {
        self.fill(Rect::new(x - 6.0, y - 0.9, 12.0, 1.8), 0.9, color);
        if down {
            self.fill(Rect::new(x - 0.9, y - 6.0, 1.8, 12.0), 0.9, color);
        }
    }

    pub fn chevron(&self, x: f32, y: f32, size: f32, color: Color) {
        let ink = self.ink(color);
        unsafe {
            self.ctx.DrawLine(v((x, y - size)), v((x + size, y)), ink, 1.6, None);
            self.ctx.DrawLine(v((x + size, y)), v((x, y + size)), ink, 1.6, None);
        }
    }

    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Result<ID2D1PathGeometry> {
        unsafe {
            let shape: ID2D1PathGeometry = self.factory.cast::<ID2D1Factory>()?.CreatePathGeometry()?;
            let sink = shape.Open()?;
            build(&sink);
            sink.Close()?;
            Ok(shape)
        }
    }

    /// The island: flat against the top edge, flaring into it, with rounded lower corners.
    /// `open` goes from 0, closed and black, to 1, a page of the theme.
    pub fn island(&mut self, cx: f32, w: f32, h: f32, open: f32) {
        let colors = palette(self.theme);
        let fill = closed(self.theme).page.mix(colors.page, open);
        let edge = colors.lift_more.alpha(open * 0.8);
        let radius = 13.0 + 11.0 * open;
        if open > 0.0 {
            self.warm();
        }
        let flare = 10.0_f32.min(h * 0.5);
        let r = radius.min(h - flare).max(0.0);
        let (l, t) = (cx - w / 2.0, cx + w / 2.0);
        let shape = self.path(|s| unsafe {
            let curve = |c: (f32, f32), e: (f32, f32)| {
                s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(c), point2: v(e) })
            };
            let arc = |e: (f32, f32)| {
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: v(e),
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                })
            };
            s.BeginFigure(v((l - flare, -1.0)), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(v((l - flare, 0.0)));
            curve((l, 0.0), (l, flare));
            s.AddLine(v((l, h - r)));
            arc((l + r, h));
            s.AddLine(v((t - r, h)));
            arc((t, h - r));
            s.AddLine(v((t, flare)));
            curve((t, 0.0), (t + flare, 0.0));
            s.AddLine(v((t + flare, -1.0)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Ok(shape) = shape {
            unsafe {
                self.ctx.FillGeometry(&shape, self.ink(fill), None);
                if let Some(grain) = self.grain.as_ref().filter(|_| open > 0.0) {
                    // Two of its pixels to a point stay sharp on dense screens. It hangs from the middle,
                    // so it lies still while the island grows.
                    let m = Matrix3x2 { m11: 0.5, m12: 0.0, m21: 0.0, m22: 0.5, m31: cx - 320.0, m32: 0.0 };
                    grain.SetTransform(&m);
                    grain.SetOpacity(open.min(1.0));
                    self.ctx.FillGeometry(&shape, grain, None);
                }
                if edge.a > 0.01 {
                    self.ctx.DrawGeometry(&shape, self.ink(edge), 1.0, None);
                }
            }
        }
    }

    /// An ayah rosette. Its petals light up one after another as `progress` goes from 0 to 1.
    pub fn rosette(&mut self, colors: &Palette, at: (f32, f32), r: f32, shape: (u32, f32), progress: f32, turn: f32) {
        let (petals, inner) = shape;
        let key = (petals, inner.to_bits());
        if !self.petals.contains_key(&key) {
            let half = (std::f32::consts::PI / petals as f32).tan() * (inner + 1.0) * 0.5 * 1.15;
            let mid = |t: f32| -(inner + (1.0 - inner) * t);
            let petal = self.path(|s| unsafe {
                s.BeginFigure(v((0.0, -inner)), D2D1_FIGURE_BEGIN_FILLED);
                s.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: v((half, mid(0.2))),
                    point2: v((half, mid(0.65))),
                    point3: v((0.0, -1.0)),
                });
                s.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: v((-half, mid(0.65))),
                    point2: v((-half, mid(0.2))),
                    point3: v((0.0, -inner)),
                });
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            let Ok(petal) = petal else { return };
            self.petals.insert(key, petal);
        }
        let petal = &self.petals[&key];
        let step = std::f32::consts::TAU / petals as f32;
        let unlit = colors.soft.alpha(0.26);
        for i in 0..petals {
            let lit = (progress * petals as f32 - i as f32).clamp(0.0, 1.0);
            let a = i as f32 * step + turn;
            let (sin, cos) = a.sin_cos();
            let m = Matrix3x2 { m11: r * cos, m12: r * sin, m21: -r * sin, m22: r * cos, m31: at.0, m32: at.1 };
            unsafe {
                self.ctx.SetTransform(&m);
                self.ctx.FillGeometry(petal, self.ink(unlit.mix(colors.accent, lit)), None);
            }
        }
        unsafe { self.ctx.SetTransform(&Matrix3x2::identity()) };
    }

    // --- Clips and fades ---

    pub fn clip(&self, r: Rect) {
        unsafe { self.ctx.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn unclip(&self) {
        unsafe { self.ctx.PopAxisAlignedClip() }
    }

    pub fn fade(&self, r: Rect, opacity: f32) {
        let layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: r.d2d(),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED,
            maskTransform: Matrix3x2::identity(),
            opacity,
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            ..Default::default()
        };
        unsafe { self.ctx.PushLayer(&layer, None) }
    }

    pub fn unfade(&self) {
        unsafe { self.ctx.PopLayer() }
    }

    // --- Text ---

    pub fn text(&mut self, style: Style, text: &str, width: f32) -> IDWriteTextLayout {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.units(style, &units, width)
    }

    pub fn units(&mut self, style: Style, units: &[u16], width: f32) -> IDWriteTextLayout {
        let key = (units, style.face, style.size.to_bits(), style.line.to_bits(), width.to_bits());
        self.cached(key, |g| g.build(style, units, width)).layout.clone()
    }

    /// Ayat as one flowing text, each closed by its numbered rosette, as in a printed mushaf.
    /// `tint` gets the ayah's place and the word's.
    pub fn ayat(
        &mut self,
        style: Style,
        ayat: &[(u16, &str)],
        width: f32,
        tint: impl Fn(usize, usize) -> Tint,
    ) -> (IDWriteTextLayout, Vec<Word>) {
        let mut text: Vec<u16> = Vec::new();
        let mut marks = Vec::new();
        let mut found: Vec<Word> = Vec::new();
        for (i, (number, arabic)) in ayat.iter().enumerate() {
            if i > 0 {
                text.push(0x20);
            }
            let start = text.len();
            text.extend(arabic.encode_utf16());
            found.extend(words::split(arabic).into_iter().enumerate().map(|(w, r)| (i, w, start + r.start..start + r.end)));
            text.push(0xA0);
            let start = text.len();
            text.push(0x06DD);
            text.extend(number.to_string().bytes().map(|d| 0x0660 + (d - b'0') as u16));
            marks.push(start..text.len());
        }
        let tints: Vec<Tint> = found.iter().map(|(ayah, word, _)| tint(*ayah, *word)).collect();
        let (soft, lit, clear) = (self.marks.clone(), self.lit.clone(), self.clear.clone());

        let kept = self.cached(("ayat", &text, style.size.to_bits(), style.line.to_bits(), width.to_bits()), |g| {
            let layout = g.build(style, &text, width)?;
            for m in &marks {
                unsafe { layout.SetDrawingEffect(&soft, range(m))? };
            }
            Ok(layout)
        });
        kept.tints.resize(tints.len(), Tint::Plain);
        for (i, (_, _, at)) in found.iter().enumerate().filter(|(i, _)| kept.tints[*i] != tints[*i]) {
            let brush = match tints[i] {
                Tint::Plain => None,
                Tint::Lit => Some(&lit),
                Tint::Covered => Some(&clear),
            };
            let brush = brush.and_then(|b| b.cast::<IUnknown>().ok());
            unsafe {
                let _ = kept.layout.SetDrawingEffect(brush.as_ref(), range(at));
            }
        }
        kept.tints = tints;
        (kept.layout.clone(), found)
    }

    fn cached(&mut self, key: impl Hash, build: impl FnOnce(&Self) -> Result<IDWriteTextLayout>) -> &mut Kept {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        let key = h.finish();
        if !self.layouts.contains_key(&key) {
            // Only running out of memory gets here, and there is nothing sensible to draw then.
            let layout = build(self).expect("text layout");
            self.layouts.insert(key, Kept { layout, used: 0, tints: Vec::new() });
        }
        let kept = self.layouts.get_mut(&key).expect("just made");
        kept.used = self.frame;
        kept
    }

    fn build(&self, style: Style, units: &[u16], width: f32) -> Result<IDWriteTextLayout> {
        let (family, weight) = match style.face {
            Face::Quran => (w!("Amiri Quran"), DWRITE_FONT_WEIGHT_NORMAL),
            Face::Arabic => (w!("Amiri"), DWRITE_FONT_WEIGHT_NORMAL),
            Face::Serif => (w!("Alegreya"), DWRITE_FONT_WEIGHT_NORMAL),
            Face::Sans => (w!("Alegreya Sans"), DWRITE_FONT_WEIGHT_NORMAL),
            Face::SansMedium => (w!("Alegreya Sans"), DWRITE_FONT_WEIGHT_MEDIUM),
            Face::SansBold => (w!("Alegreya Sans"), DWRITE_FONT_WEIGHT_BOLD),
        };
        let arabic = matches!(style.face, Face::Quran | Face::Arabic);
        unsafe {
            let format = self.write.CreateTextFormat(
                family,
                &self.fonts,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                if arabic { w!("ar") } else { w!("en") },
            )?;
            if arabic {
                // Right to left, so "leading" is the right edge.
                format.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
            }
            let baseline = if arabic { 0.62 } else { 0.76 };
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, style.line, style.line * baseline)?;
            let layout = self.write.CreateTextLayout(units, &format, width.max(1.0), 1.0e6)?;
            if matches!(style.face, Face::Sans | Face::SansMedium | Face::SansBold) {
                layout.SetTypography(&self.figures, range(&(0..units.len())))?;
            }
            Ok(layout)
        }
    }

    pub fn draw(&self, layout: &IDWriteTextLayout, x: f32, y: f32, color: Color) {
        unsafe { self.ctx.DrawTextLayout(v((x, y)), layout, self.ink(color), D2D1_DRAW_TEXT_OPTIONS_NONE) }
    }
}

pub fn size(layout: &IDWriteTextLayout) -> (f32, f32) {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = layout.GetMetrics(&mut m);
    }
    (m.widthIncludingTrailingWhitespace, m.height)
}

/// Where the caret stands before a UTF-16 position: x, top and height.
pub fn caret(layout: &IDWriteTextLayout, at: usize) -> (f32, f32, f32) {
    let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    unsafe {
        let _ = layout.HitTestTextPosition(at as u32, false, &mut x, &mut y, &mut m);
    }
    (x, y, m.height)
}

/// The UTF-16 position nearest a point.
pub fn position(layout: &IDWriteTextLayout, x: f32, y: f32) -> usize {
    let (mut after, mut inside, mut m) = (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
    unsafe {
        let _ = layout.HitTestPoint(x, y, &mut after, &mut inside, &mut m);
    }
    m.textPosition as usize + if after.as_bool() { m.length as usize } else { 0 }
}

/// The UTF-16 position of the letter right under a point.
pub fn inside(layout: &IDWriteTextLayout, x: f32, y: f32) -> Option<usize> {
    let (mut after, mut inside, mut m) = (Default::default(), Default::default(), DWRITE_HIT_TEST_METRICS::default());
    unsafe { layout.HitTestPoint(x, y, &mut after, &mut inside, &mut m).ok()? };
    inside.as_bool().then_some(m.textPosition as usize)
}

/// The boxes a selection covers, one or more a line.
pub fn boxes(layout: &IDWriteTextLayout, a: usize, b: usize) -> Vec<Rect> {
    let mut found = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
    let mut n = 0;
    unsafe {
        let ask = |list: &mut [DWRITE_HIT_TEST_METRICS], n: &mut u32| {
            layout.HitTestTextRange(a as u32, (b - a) as u32, 0.0, 0.0, Some(list), n)
        };
        if ask(&mut found, &mut n).is_err() && n as usize > found.len() {
            found.resize(n as usize, Default::default());
            let _ = ask(&mut found, &mut n);
        }
    }
    found.iter().take(n as usize).map(|m| Rect::new(m.left, m.top, m.width, m.height)).collect()
}

fn v((x, y): (f32, f32)) -> Vector2 {
    Vector2 { x, y }
}

fn range(r: &std::ops::Range<usize>) -> DWRITE_TEXT_RANGE {
    DWRITE_TEXT_RANGE { startPosition: r.start as u32, length: r.len() as u32 }
}

fn d3d_device() -> Result<ID3D11Device> {
    let make = |kind| {
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
        }
        Ok(device.expect("D3D11CreateDevice succeeded"))
    };
    // Software drawing keeps the app usable over remote desktop and on broken drivers.
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP))
}

/// The window's own pixels.
pub struct Surface {
    swap: IDXGISwapChain1,
    target: ID2D1Bitmap1,
    _tree: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Surface {
    pub fn new(gfx: &Gfx, hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        unsafe {
            let dxgi: IDXGIDevice1 = gfx.device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&gfx.device, &desc, None)?;
            let props = bitmap_props(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            let target = gfx.ctx.CreateBitmapFromDxgiSurface(&swap.GetBuffer::<IDXGISurface>(0)?, Some(&props))?;

            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi.cast::<IDXGIDevice>()?)?;
            let root = comp.CreateTargetForHwnd(hwnd, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&swap)?;
            root.SetRoot(&visual)?;
            comp.Commit()?;
            Ok(Self { swap, target, _tree: (comp, root, visual) })
        }
    }

    pub fn target(&self) -> &ID2D1Bitmap1 {
        &self.target
    }

    /// Waits for the screen's refresh, which also paces animation.
    pub fn show(&self) -> Result<()> {
        unsafe { self.swap.Present(1, DXGI_PRESENT(0)).ok() }
    }
}

fn bitmap_props(options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: options,
        ..Default::default()
    }
}

/// A picture in memory, for reviewing pages without a window.
#[cfg(feature = "shots")]
pub struct Picture {
    pub target: ID2D1Bitmap1,
    copy: ID2D1Bitmap1,
    size: D2D_SIZE_U,
}

#[cfg(feature = "shots")]
impl Picture {
    pub fn new(gfx: &Gfx, width: u32, height: u32) -> Result<Self> {
        let size = D2D_SIZE_U { width, height };
        unsafe {
            let target = gfx.ctx.CreateBitmap(size, None, 0, &bitmap_props(D2D1_BITMAP_OPTIONS_TARGET))?;
            let read = bitmap_props(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
            let copy = gfx.ctx.CreateBitmap(size, None, 0, &read)?;
            Ok(Self { target, copy, size })
        }
    }

    /// Premultiplied BGRA rows.
    pub fn pixels(&self) -> Result<Vec<u8>> {
        unsafe {
            self.copy.CopyFromBitmap(None, &self.target, None)?;
            let map = self.copy.Map(D2D1_MAP_OPTIONS_READ)?;
            let row = self.size.width as usize * 4;
            let mut out = Vec::with_capacity(row * self.size.height as usize);
            for y in 0..self.size.height as usize {
                out.extend_from_slice(std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), row));
            }
            self.copy.Unmap()?;
            Ok(out)
        }
    }
}

