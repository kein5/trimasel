//! CPU rasterizer for [`Scene`] (D4, D15): a thin layer over `tiny-skia`
//! (shapes) and `cosmic-text` (shaping and glyph rasterization).
//!
//! Output is 8-bit RGBA with straight alpha, rows top to bottom, ready for
//! [`trimasel_vr::Texture`]-style upload. Rendering is deterministic for a
//! given set of fonts.

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap,
    fontdb,
};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

use crate::fonts::FontProvider;
use crate::geom::{Color, Rect};
use crate::layout::Layout;
use crate::scene::{Align, Item, Scene, Span, Underline, build_scene};
use crate::theme::{Strings, Theme};
use crate::view::KeyboardView;

/// An RGBA image with straight alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbaImage {
    /// Pixel at `(x, y)` as `[r, g, b, a]`.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(x < self.width && y < self.height, "pixel out of bounds");
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    /// 64-bit FNV-1a hash of the pixels, for snapshot tests.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in self
            .width
            .to_le_bytes()
            .iter()
            .chain(&self.height.to_le_bytes())
            .chain(&self.data)
        {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }
}

/// Rasterizes scenes. Keep one instance alive: it caches shaped glyphs.
pub struct Renderer {
    fonts: FontSystem,
    cache: SwashCache,
    family: Option<String>,
    face_count: usize,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("family", &self.family)
            .field("face_count", &self.face_count)
            .finish()
    }
}

impl Renderer {
    /// Loads the provider's fonts. Missing or unreadable files are skipped;
    /// with no fonts at all the renderer still draws every shape.
    pub fn new(provider: &dyn FontProvider) -> Self {
        let mut db = fontdb::Database::new();
        for file in provider.files() {
            // An unreadable file only removes that font from the fallback.
            let _ = db.load_font_file(&file.path);
        }
        let family = provider.families().into_iter().find(|name| {
            db.faces()
                .any(|face| face.families.iter().any(|(n, _)| n == name))
        });
        if let Some(name) = &family {
            db.set_sans_serif_family(name.clone());
        }
        let face_count = db.len();
        Self {
            fonts: FontSystem::new_with_locale_and_db("ja-JP".to_owned(), db),
            cache: SwashCache::new(),
            family,
            face_count,
        }
    }

    /// The preferred family that was found, if any.
    pub fn family(&self) -> Option<&str> {
        self.family.as_deref()
    }

    /// Number of loaded font faces.
    pub fn face_count(&self) -> usize {
        self.face_count
    }

    /// Renders the keyboard for `view`.
    pub fn render_keyboard(
        &mut self,
        layout: &Layout,
        view: &KeyboardView,
        theme: &Theme,
        strings: &Strings,
    ) -> RgbaImage {
        self.render(&build_scene(layout, view, theme, strings))
    }

    /// Rasterizes a scene.
    pub fn render(&mut self, scene: &Scene) -> RgbaImage {
        let pixmap = self.render_pixmap(scene);
        to_straight_rgba(&pixmap)
    }

    /// Rasterizes a scene into a premultiplied `tiny-skia` pixmap.
    pub fn render_pixmap(&mut self, scene: &Scene) -> Pixmap {
        let mut pixmap =
            Pixmap::new(scene.width.max(1), scene.height.max(1)).expect("canvas size is non-zero");
        pixmap.fill(sk_color(scene.background));
        for item in &scene.items {
            match item {
                Item::Fill {
                    rect,
                    radius,
                    color,
                } => {
                    if let Some(path) = rounded_rect(rect, *radius) {
                        pixmap.fill_path(
                            &path,
                            &paint(*color),
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                    }
                }
                Item::Stroke {
                    rect,
                    radius,
                    color,
                    width,
                } => {
                    if let Some(path) = rounded_rect(rect, *radius) {
                        let stroke = Stroke {
                            width: *width,
                            ..Stroke::default()
                        };
                        pixmap.stroke_path(
                            &path,
                            &paint(*color),
                            &stroke,
                            Transform::identity(),
                            None,
                        );
                    }
                }
                Item::Circle {
                    center,
                    radius,
                    fill,
                    stroke,
                } => {
                    if let Some(path) = PathBuilder::from_circle(center.x, center.y, *radius) {
                        if let Some(c) = fill {
                            pixmap.fill_path(
                                &path,
                                &paint(*c),
                                FillRule::Winding,
                                Transform::identity(),
                                None,
                            );
                        }
                        if let Some((c, w)) = stroke {
                            let stroke = Stroke {
                                width: *w,
                                ..Stroke::default()
                            };
                            pixmap.stroke_path(
                                &path,
                                &paint(*c),
                                &stroke,
                                Transform::identity(),
                                None,
                            );
                        }
                    }
                }
                Item::Text { rect, text, style } => {
                    self.draw_text(
                        &mut pixmap,
                        rect,
                        text,
                        style.size,
                        style.weight,
                        style.color,
                        style.align,
                        style.fit,
                    );
                }
                Item::Spans {
                    rect,
                    spans,
                    size,
                    weight,
                    caret,
                } => self.draw_spans(&mut pixmap, rect, spans, *size, *weight, *caret),
            }
        }
        pixmap
    }

    fn attrs(&self, weight: u16) -> Attrs<'_> {
        let family = match &self.family {
            Some(name) => Family::Name(name),
            None => Family::SansSerif,
        };
        Attrs::new().family(family).weight(Weight(weight))
    }

    fn shape(&mut self, text: &str, size: f32, weight: u16) -> Buffer {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let attrs = self.attrs(weight);
        buffer.set_text(text, &attrs.clone(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        pixmap: &mut Pixmap,
        rect: &Rect,
        text: &str,
        size: f32,
        weight: u16,
        color: Color,
        align: Align,
        fit: bool,
    ) {
        if self.face_count == 0 || text.is_empty() {
            return;
        }
        let mut size = size;
        let mut buffer = self.shape(text, size, weight);
        let mut width = line_width(&buffer);
        if fit && width > rect.w && width > 0.0 {
            size = (size * rect.w / width).max(size * 0.6).floor();
            buffer = self.shape(text, size, weight);
            width = line_width(&buffer);
        }
        // Keep the distinguishing suffix of a long candidate. Use shaped
        // cluster boundaries so the ellipsis never cuts through a glyph.
        if fit && align == Align::Center && width > rect.w {
            let dots = self.shape("…", size, weight);
            let side = (rect.w - line_width(&dots)) / 2.0;
            if let Some(run) = buffer.layout_runs().next() {
                let left = run
                    .glyphs
                    .iter()
                    .take_while(|g| g.x + g.w <= side)
                    .last()
                    .map_or(0, |g| g.end);
                let right = run
                    .glyphs
                    .iter()
                    .rev()
                    .take_while(|g| width - g.x <= side)
                    .last()
                    .map_or(text.len(), |g| g.start);
                if left < right {
                    let label = format!("{}…{}", &text[..left], &text[right..]);
                    buffer = self.shape(&label, size, weight);
                    width = line_width(&buffer);
                }
            }
        }
        let align = if width > rect.w { Align::Left } else { align };
        let x = match align {
            Align::Left => rect.x,
            Align::Center => rect.x + (rect.w - width) / 2.0,
            Align::Right => rect.right() - width,
        };
        let y = rect.y + (rect.h - size * 1.25) / 2.0;
        self.blit_buffer(pixmap, &buffer, x, y, rect, |_| color);
    }

    fn draw_spans(
        &mut self,
        pixmap: &mut Pixmap,
        rect: &Rect,
        spans: &[Span],
        size: f32,
        weight: u16,
        caret: Option<(usize, Color)>,
    ) {
        if self.face_count == 0 {
            return;
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.25));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let attrs = self.attrs(weight);
        buffer.set_rich_text(
            spans
                .iter()
                .enumerate()
                .map(|(i, s)| (s.text.as_str(), attrs.clone().metadata(i))),
            &attrs.clone(),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = line_width(&buffer);
        let line_top = rect.y + (rect.h - size * 1.25) / 2.0;

        // Per-span horizontal extents and the baseline.
        let mut extents: Vec<Option<(f32, f32)>> = vec![None; spans.len()];
        let mut baseline = line_top + size;
        let mut caret_x = None;
        let caret_byte = caret.map(|(chars, _)| {
            let all: String = spans.iter().map(|s| s.text.as_str()).collect();
            all.char_indices().nth(chars).map_or(all.len(), |(b, _)| b)
        });
        if let Some(run) = buffer.layout_runs().next() {
            baseline = line_top + run.line_y;
            for g in run.glyphs {
                if let Some(e) = extents.get_mut(g.metadata) {
                    let (a, b) = (g.x, g.x + g.w);
                    *e = Some(e.map_or((a, b), |(l, r)| (l.min(a), r.max(b))));
                }
                // Glyph offsets are byte offsets into the concatenated line.
                if caret_byte.is_some_and(|b| (g.start..g.end).contains(&b)) {
                    caret_x = Some(g.x);
                }
            }
            if caret_x.is_none() && caret.is_some() {
                caret_x = Some(run.line_w);
            }
        }
        // Measure first, then move glyphs, decorations and caret together.
        let focus = spans
            .iter()
            .zip(&extents)
            .find_map(|(span, ext)| span.background.and(*ext));
        let anchor = match (focus, caret_x) {
            (Some((l, r)), Some(c)) if r.max(c) - l.min(c) <= rect.w - 8.0 => {
                (l.min(c) + r.max(c)) / 2.0
            }
            (Some((l, r)), Some(c)) if (l..=r).contains(&c) => c,
            (Some((l, r)), _) => (l + r.min(l + rect.w - 8.0)) / 2.0,
            (_, Some(c)) => c,
            _ => width,
        };
        let scroll = (anchor - rect.w / 2.0).clamp(0.0, (width + 4.0 - rect.w).max(0.0));
        let x = rect.x - scroll;
        for (l, r) in extents.iter_mut().flatten() {
            *l += x;
            *r += x;
        }
        for (span, ext) in spans.iter().zip(&extents) {
            if let (Some(bg), Some((l, r))) = (span.background, ext) {
                fill_rect_clipped(
                    pixmap,
                    &Rect::new(*l - 4.0, line_top, r - l + 8.0, size * 1.25),
                    bg,
                    rect,
                );
            }
        }
        self.blit_buffer(pixmap, &buffer, x, line_top, rect, |meta| {
            spans
                .get(meta)
                .map_or(Color::rgb(255, 255, 255), |s| s.color)
        });
        for (span, ext) in spans.iter().zip(&extents) {
            let Some((l, r)) = ext else { continue };
            let thickness = match span.underline {
                Underline::None => continue,
                Underline::Thin => 2.0,
                Underline::Bold => 5.0,
            };
            let y = baseline + size * 0.14;
            fill_rect_clipped(
                pixmap,
                &Rect::new(*l + 2.0, y, r - l - 4.0, thickness),
                span.color,
                rect,
            );
        }
        if let (Some(cx), Some((_, c))) = (caret_x, caret)
            && (rect.x..=rect.right()).contains(&(x + cx))
        {
            fill_rect_clipped(
                pixmap,
                &Rect::new(
                    (x + cx - 1.5).clamp(rect.x, (rect.right() - 3.0).max(rect.x)),
                    line_top + 4.0,
                    3.0,
                    size * 1.25 - 8.0,
                ),
                c,
                rect,
            );
        }
    }

    /// Draws every glyph of `buffer` with its line box at `(x, y)`, clipped
    /// to `clip`.
    fn blit_buffer(
        &mut self,
        pixmap: &mut Pixmap,
        buffer: &Buffer,
        x: f32,
        y: f32,
        clip: &Rect,
        color_of: impl Fn(usize) -> Color,
    ) {
        let Self { fonts, cache, .. } = self;
        for run in buffer.layout_runs() {
            for g in run.glyphs {
                let physical = g.physical((x, y + run.line_y), 1.0);
                let color = color_of(g.metadata);
                let Some(image) = cache.get_image(fonts, physical.cache_key) else {
                    continue;
                };
                let p = image.placement;
                let ox = physical.x + p.left;
                let oy = physical.y - p.top;
                for iy in 0..p.height as i32 {
                    for ix in 0..p.width as i32 {
                        let i = (iy as u32 * p.width + ix as u32) as usize;
                        let (c, coverage) = match image.content {
                            SwashContent::Mask => (color, image.data[i]),
                            SwashContent::SubpixelMask => {
                                let d = &image.data[i * 4..i * 4 + 3];
                                let avg = (u16::from(d[0]) + u16::from(d[1]) + u16::from(d[2])) / 3;
                                (color, avg as u8)
                            }
                            SwashContent::Color => {
                                let d = &image.data[i * 4..i * 4 + 4];
                                (Color::rgba(d[0], d[1], d[2], 255), d[3])
                            }
                        };
                        blend(pixmap, ox + ix, oy + iy, c, coverage, clip);
                    }
                }
            }
        }
    }
}

fn line_width(buffer: &Buffer) -> f32 {
    buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
}

fn sk_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn rounded_rect(r: &Rect, radius: f32) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    if rad <= 0.0 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(
            r.x, r.y, r.w, r.h,
        )?));
    }
    // Cubic approximation of quarter circles.
    let k = rad * 0.552_284_8;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
    pb.finish()
}

fn fill_rect_clipped(pixmap: &mut Pixmap, r: &Rect, c: Color, clip: &Rect) {
    let x0 = r.x.max(clip.x).max(0.0);
    let y0 = r.y.max(clip.y).max(0.0);
    let x1 = r.right().min(clip.right()).min(pixmap.width() as f32);
    let y1 = r.bottom().min(clip.bottom()).min(pixmap.height() as f32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    if let Some(rect) = tiny_skia::Rect::from_ltrb(x0, y0, x1, y1) {
        pixmap.fill_rect(rect, &paint(c), Transform::identity(), None);
    }
}

/// Source-over blend of `c` at `coverage` into the premultiplied pixmap.
fn blend(pixmap: &mut Pixmap, x: i32, y: i32, c: Color, coverage: u8, clip: &Rect) {
    if coverage == 0
        || x < 0
        || y < 0
        || (x as f32) < clip.x.floor()
        || (y as f32) < clip.y.floor()
        || (x as f32) >= clip.right().ceil()
        || (y as f32) >= clip.bottom().ceil()
    {
        return;
    }
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    if x >= w || y >= h {
        return;
    }
    let a = u32::from(coverage) * u32::from(c.a) / 255;
    if a == 0 {
        return;
    }
    let i = ((y * w + x) * 4) as usize;
    let data = pixmap.data_mut();
    let inv = 255 - a;
    for (k, s) in [c.r, c.g, c.b].into_iter().enumerate() {
        let src = u32::from(s) * a / 255;
        let dst = u32::from(data[i + k]);
        data[i + k] = (src + (dst * inv + 127) / 255).min(255) as u8;
    }
    let da = u32::from(data[i + 3]);
    data[i + 3] = (a + (da * inv + 127) / 255).min(255) as u8;
}

/// Converts a premultiplied pixmap to straight-alpha RGBA.
pub fn to_straight_rgba(pixmap: &Pixmap) -> RgbaImage {
    let mut data = Vec::with_capacity(pixmap.data().len());
    for px in pixmap.pixels() {
        let c = px.demultiply();
        data.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    RgbaImage {
        width: pixmap.width(),
        height: pixmap.height(),
        data,
    }
}

/// The laser cursor drawn on the small pointer overlay: a ring with a dot
/// and a dark outline so it stays visible on light and dark surfaces.
pub fn pointer_image(color: Color, size: u32) -> RgbaImage {
    let s = size as f32;
    let scene = Scene {
        width: size,
        height: size,
        background: Color::rgba(0, 0, 0, 0),
        items: vec![
            Item::Circle {
                center: crate::geom::Point::new(s / 2.0, s / 2.0),
                radius: s * 0.36,
                fill: None,
                stroke: Some((Color::rgba(0, 0, 0, 200), s * 0.16)),
            },
            Item::Circle {
                center: crate::geom::Point::new(s / 2.0, s / 2.0),
                radius: s * 0.36,
                fill: None,
                stroke: Some((color, s * 0.09)),
            },
            Item::Circle {
                center: crate::geom::Point::new(s / 2.0, s / 2.0),
                radius: s * 0.09,
                fill: Some(color),
                stroke: Some((Color::rgba(0, 0, 0, 200), s * 0.03)),
            },
        ],
    };
    Renderer::new(&crate::fonts::NoFonts).render(&scene)
}

/// The laser beam texture: a narrow strip that fades toward its top (the
/// far end of the beam).
pub fn beam_image(color: Color, width: u32, height: u32) -> RgbaImage {
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    let scale = |a: u8| ((u16::from(a) * u16::from(color.a) + 127) / 255) as u8;
    for y in 0..height {
        let t = y as f32 / (height.max(2) - 1) as f32;
        let alpha = (40.0 + 150.0 * t).round() as u8;
        let center_alpha = scale(alpha);
        let edge_alpha = scale(alpha / 3);
        for x in 0..width {
            let edge = (x == 0 || x + 1 == width) && width > 2;
            let a = if edge { edge_alpha } else { center_alpha };
            data.extend_from_slice(&[color.r, color.g, color.b, a]);
        }
    }
    RgbaImage {
        width,
        height,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires system fonts with Japanese coverage"]
    fn kana_labels_have_visible_glyphs() {
        use crate::kana::{CELLS, KanaModifier::*, KanaPage};
        let mut renderer = Renderer::new(crate::system_fonts(None).as_ref());
        for modifier in [None, Some(Voiced), Some(SemiVoiced), Some(Small)] {
            let page = KanaPage {
                modifier,
                ..Default::default()
            };
            for i in 0..CELLS {
                if let Some(crate::KeyKind::Char { base, .. }) = page.key(i) {
                    let buffer = renderer.shape(&base.to_string(), 42.0, 400);
                    let mut glyphs = buffer.layout_runs().flat_map(|run| run.glyphs.iter());
                    assert!(glyphs.next().is_some_and(|g| g.glyph_id != 0), "{base}");
                }
            }
        }
    }

    #[test]
    #[ignore = "requires system fonts with Japanese coverage"]
    fn palette_labels_have_visible_glyphs() {
        let mut renderer = Renderer::new(crate::system_fonts(None).as_ref());
        for label in crate::layout::PALETTE.into_iter().chain([
            "和文",
            "JP",
            "ABC",
            "定型文",
            "フリック",
            "×",
            "Phrases",
            "入力する",
            "削除…",
            "一覧に戻る",
        ]) {
            let buffer = renderer.shape(label, 40.0, 400);
            let mut glyphs = buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter())
                .peekable();
            assert!(glyphs.peek().is_some(), "{label}");
            assert!(glyphs.all(|g| g.glyph_id != 0), "{label}");
        }
    }

    #[test]
    #[should_panic(expected = "pixel out of bounds")]
    fn pixel_cannot_cross_into_the_next_row() {
        let image = beam_image(Color::rgb(1, 2, 3), 2, 2);
        image.pixel(image.width, 0);
    }

    #[test]
    #[should_panic(expected = "pixel out of bounds")]
    fn pixel_checks_height_before_offset_arithmetic() {
        let image = beam_image(Color::rgb(1, 2, 3), 2, 2);
        image.pixel(0, 1 << 31);
    }
}
