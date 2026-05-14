pub mod style;

use cosmic_text::{
    Attrs, Buffer, Color as CtColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use thiserror::Error;
use tiny_skia::{Color as SkColor, Pixmap, PremultipliedColorU8};
use tracing::{debug, warn};

use crate::chunk::Chunk;
pub use style::CaptionStyle;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("invalid resolution: {0}x{1}")]
    Resolution(u32, u32),
}

pub struct FrameRenderer {
    pub width: u32,
    pub height: u32,
    pub style: CaptionStyle,
    pixmap: Pixmap,
    font_system: FontSystem,
    swash_cache: SwashCache,
}

impl FrameRenderer {
    pub fn new(width: u32, height: u32, style: CaptionStyle) -> Result<Self, RenderError> {
        let pixmap = Pixmap::new(width, height).ok_or(RenderError::Resolution(width, height))?;
        let font_system = FontSystem::new();
        Ok(Self {
            width,
            height,
            style,
            pixmap,
            font_system,
            swash_cache: SwashCache::new(),
        })
    }

    pub fn clear(&mut self) {
        self.pixmap.fill(SkColor::TRANSPARENT);
    }

    pub fn rgba_bytes(&self) -> &[u8] {
        self.pixmap.data()
    }

    pub fn pixmap(&self) -> &Pixmap {
        &self.pixmap
    }

    /// Write the frame into `out` as **straight** (non-premultiplied) RGBA8,
    /// suitable for piping to `ffmpeg -pix_fmt rgba`.
    pub fn write_straight_rgba(&self, out: &mut Vec<u8>) {
        let pixels = self.pixmap.pixels();
        out.clear();
        out.reserve(pixels.len() * 4);
        for p in pixels {
            let c = p.demultiply();
            out.push(c.red());
            out.push(c.green());
            out.push(c.blue());
            out.push(c.alpha());
        }
    }

    /// Draw the given chunk's words onto the (assumed-cleared) frame at the
    /// current time. The word whose audio span contains `time_ms` is rendered
    /// in the highlight (active) color; the others use the fill color.
    ///
    /// If the chunk's natural width exceeds ~90 % of the frame width (long
    /// compound words, low-resolution outputs), the font size is auto-shrunk
    /// down to a minimum of 35 % of the configured size so nothing clips off
    /// the left or right edge.
    pub fn render_caption(&mut self, chunk: &Chunk, time_ms: u32) {
        if chunk.words.is_empty() {
            return;
        }
        let active = active_word_index(chunk, time_ms);

        let base_size = self.style.font_size_px;
        let base_line_h = self.style.line_height_px;
        let family = self.style.font_family.clone();
        let weight = if self.style.font_weight_bold {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };

        // Reserve ~5 % side margin so outline / shadow don't kiss the edge.
        let horizontal_margin = 8.0_f32.max(self.width as f32 * 0.05);
        let max_total_w = (self.width as f32 - 2.0 * horizontal_margin).max(1.0);

        // First pass at the configured size.
        let (mut buffers, mut space_w) =
            self.shape_chunk(chunk, &family, weight, base_size, base_line_h);
        let mut total_w = sum_widths(&buffers, space_w);
        let mut size = base_size;
        let mut line_h = base_line_h;

        if buffers.iter().all(|(_, w)| *w <= 0.0) {
            warn!("rendered word widths are zero — is the font available?");
        }

        // If too wide, shrink to fit and re-shape once. We floor at 35 % of
        // the base size so a single huge token still ends up readable.
        if total_w > max_total_w && total_w > 0.0 {
            let scale = (max_total_w / total_w).clamp(0.35, 1.0);
            size = base_size * scale;
            line_h = base_line_h * scale;
            let (b, sw) = self.shape_chunk(chunk, &family, weight, size, line_h);
            buffers = b;
            space_w = sw;
            total_w = sum_widths(&buffers, space_w);
            debug!(scale, size, total_w, "auto-shrunk long caption");
        }

        let scale = if base_size > 0.0 { size / base_size } else { 1.0 };
        let outline_w = (self.style.outline_width_px * scale).max(1.0);
        let shadow_dy = self.style.shadow_offset_y_px * scale;

        // Centre horizontally. If the chunk still overflows after the shrink
        // floor, left-align at the margin instead of letting it clip off-screen.
        let mut pen_x = if total_w > self.width as f32 {
            horizontal_margin
        } else {
            ((self.width as f32 - total_w) / 2.0).max(horizontal_margin)
        };
        let pen_y = self.height as f32 * self.style.vertical_position - line_h / 2.0;

        for (i, (buffer, w)) in buffers.iter_mut().enumerate() {
            let is_active = i == active;
            self.draw_word_with_effects(buffer, pen_x, pen_y, is_active, outline_w, shadow_dy);
            pen_x += *w + space_w;
        }
    }

    fn shape_chunk(
        &mut self,
        chunk: &Chunk,
        family: &str,
        weight: Weight,
        size: f32,
        line_h: f32,
    ) -> (Vec<(Buffer, f32)>, f32) {
        let metrics = Metrics::new(size, line_h);
        let attrs = Attrs::new().family(Family::Name(family)).weight(weight);

        let mut buffers: Vec<(Buffer, f32)> = Vec::with_capacity(chunk.words.len());
        for word in &chunk.words {
            let mut b = Buffer::new(&mut self.font_system, metrics);
            {
                let mut bw = b.borrow_with(&mut self.font_system);
                // Unbounded width: never wrap individual words — otherwise the
                // measured `line_w` is smaller than the true natural width and
                // we mis-compute the auto-shrink scale.
                bw.set_size(None, None);
                bw.set_text(&word.text, &attrs, Shaping::Advanced, None);
                bw.shape_until_scroll(true);
            }
            let w = measure_buffer_width(&b);
            buffers.push((b, w));
        }

        let space_w = self.measure_space_width(&attrs, metrics);
        (buffers, space_w)
    }

    fn measure_space_width(&mut self, attrs: &Attrs, metrics: Metrics) -> f32 {
        let triple = {
            let mut b = Buffer::new(&mut self.font_system, metrics);
            {
                let mut bw = b.borrow_with(&mut self.font_system);
                bw.set_size(None, None);
                bw.set_text("M M", attrs, Shaping::Advanced, None);
                bw.shape_until_scroll(true);
            }
            measure_buffer_width(&b)
        };
        let double = {
            let mut b = Buffer::new(&mut self.font_system, metrics);
            {
                let mut bw = b.borrow_with(&mut self.font_system);
                bw.set_size(None, None);
                bw.set_text("MM", attrs, Shaping::Advanced, None);
                bw.shape_until_scroll(true);
            }
            measure_buffer_width(&b)
        };
        (triple - double).max(metrics.font_size * 0.25)
    }

    fn draw_word_with_effects(
        &mut self,
        buffer: &mut Buffer,
        x: f32,
        y: f32,
        is_active: bool,
        outline_w: f32,
        shadow_dy: f32,
    ) {
        let style_fill = if is_active {
            self.style.active_color
        } else {
            self.style.fill_color
        };
        let shadow_color = self.style.shadow_color;
        let outline_color = self.style.outline_color;

        // 1. Drop shadow (slightly offset, single pass)
        self.draw_buffer_at(buffer, x, y + shadow_dy, shadow_color);

        // 2. Outline (8 directions around the glyph)
        const SAMPLES: usize = 8;
        for k in 0..SAMPLES {
            let theta = (k as f32) * std::f32::consts::TAU / SAMPLES as f32;
            let dx = theta.cos() * outline_w;
            let dy = theta.sin() * outline_w;
            self.draw_buffer_at(buffer, x + dx, y + dy, outline_color);
        }

        // 3. Fill on top
        self.draw_buffer_at(buffer, x, y, style_fill);
    }

    fn draw_buffer_at(&mut self, buffer: &mut Buffer, x: f32, y: f32, color: SkColor) {
        let ct_color = sk_to_ct(color);
        let pix_w = self.width as i32;
        let pix_h = self.height as i32;
        let off_x = x.round() as i32;
        let off_y = y.round() as i32;

        // Split borrows so the closure can hold a &mut on pixels while
        // buffer.draw holds &mut on font_system and swash_cache.
        let font_system = &mut self.font_system;
        let swash_cache = &mut self.swash_cache;
        let pixels = self.pixmap.pixels_mut();

        buffer.draw(font_system, swash_cache, ct_color, |px, py, w, h, gc| {
            // cosmic-text usually emits 1×1 tiles, but be defensive about larger w/h.
            for dy in 0..h as i32 {
                for dx in 0..w as i32 {
                    let tx = px + dx + off_x;
                    let ty = py + dy + off_y;
                    if tx < 0 || ty < 0 || tx >= pix_w || ty >= pix_h {
                        continue;
                    }
                    if gc.a() == 0 {
                        continue;
                    }
                    let idx = (ty as usize) * (pix_w as usize) + (tx as usize);
                    blend_pixel(&mut pixels[idx], gc.r(), gc.g(), gc.b(), gc.a());
                }
            }
        });
    }
}

fn sum_widths(buffers: &[(Buffer, f32)], space_w: f32) -> f32 {
    buffers.iter().map(|(_, w)| *w).sum::<f32>()
        + space_w * buffers.len().saturating_sub(1) as f32
}

fn active_word_index(chunk: &Chunk, time_ms: u32) -> usize {
    for (i, w) in chunk.words.iter().enumerate() {
        if time_ms < w.end_ms.saturating_add(100) {
            return i;
        }
    }
    chunk.words.len() - 1
}

fn measure_buffer_width(buffer: &Buffer) -> f32 {
    // `LayoutRun::line_w` is the laid-out width of the line — the cleanest
    // measurement for single-line word buffers.
    buffer
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0_f32, f32::max)
}

fn sk_to_ct(c: SkColor) -> CtColor {
    CtColor::rgba(
        (c.red() * 255.0) as u8,
        (c.green() * 255.0) as u8,
        (c.blue() * 255.0) as u8,
        (c.alpha() * 255.0) as u8,
    )
}

fn blend_pixel(p: &mut PremultipliedColorU8, r: u8, g: u8, b: u8, a: u8) {
    if a == 0 {
        return;
    }
    let src_a = a as u32;
    let inv_a = 255 - src_a;
    let src_r = (r as u32) * src_a / 255;
    let src_g = (g as u32) * src_a / 255;
    let src_b = (b as u32) * src_a / 255;
    let dst_r = p.red() as u32;
    let dst_g = p.green() as u32;
    let dst_b = p.blue() as u32;
    let dst_a = p.alpha() as u32;
    let out_r = (src_r + dst_r * inv_a / 255).min(255) as u8;
    let out_g = (src_g + dst_g * inv_a / 255).min(255) as u8;
    let out_b = (src_b + dst_b * inv_a / 255).min(255) as u8;
    let out_a = (src_a + dst_a * inv_a / 255).min(255) as u8;
    if let Some(new_p) = PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a) {
        *p = new_p;
    }
}
