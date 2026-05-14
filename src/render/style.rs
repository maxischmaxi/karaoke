use tiny_skia::Color;

#[derive(Debug, Clone)]
pub struct CaptionStyle {
    pub font_family: String,
    pub font_weight_bold: bool,
    pub font_size_px: f32,
    pub line_height_px: f32,

    pub fill_color: Color,
    pub active_color: Color,
    pub outline_color: Color,
    pub outline_width_px: f32,

    pub shadow_color: Color,
    pub shadow_offset_y_px: f32,

    /// Vertical position of the caption center, as a fraction of the frame height.
    pub vertical_position: f32,
}

impl CaptionStyle {
    /// Sensible default tuned for vertical (TikTok/Reels) and horizontal layouts.
    pub fn tiktok(_width: u32, height: u32) -> Self {
        let size = (height as f32 * 0.06).clamp(28.0, 160.0);
        let outline = (size * 0.10).max(2.0);
        Self {
            font_family: "Inter".into(),
            font_weight_bold: true,
            font_size_px: size,
            line_height_px: size * 1.2,
            fill_color: Color::WHITE,
            active_color: Color::from_rgba8(255, 220, 0, 255),
            outline_color: Color::BLACK,
            outline_width_px: outline,
            shadow_color: Color::from_rgba8(0, 0, 0, 180),
            shadow_offset_y_px: size * 0.08,
            vertical_position: 0.75,
        }
    }
}
