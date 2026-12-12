use fontdue::Font;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use tiny_skia::{
    Color, FillRule, Paint, Path, PathBuilder, Pixmap, Shader, Stroke, Transform,
};

thread_local! {
    static UI_SCALE: Cell<f32> = const { Cell::new(1.0) };
    static GLYPH_CACHE: RefCell<HashMap<(usize, char, u32), CachedGlyph>> = RefCell::new(HashMap::with_capacity(512));
    static ADVANCE_CACHE: RefCell<HashMap<(usize, char, u32), f32>> = RefCell::new(HashMap::with_capacity(512));
}

struct CachedGlyph {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    advance_width: f32,
    bitmap: Vec<u8>,
}

#[allow(dead_code)]
pub fn copy_rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let px = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        let bgra = (px & 0xFF00_FF00) | ((px & 0x00FF_0000) >> 16) | ((px & 0x0000_00FF) << 16);
        d.copy_from_slice(&bgra.to_le_bytes());
    }
}

pub fn set_ui_scale(scale: f32) {
    UI_SCALE.with(|c| c.set(scale.clamp(1.0, 4.0)));
}

pub fn ui_scale() -> f32 {
    UI_SCALE.with(|c| c.get())
}

pub fn ui_transform() -> Transform {
    let s = ui_scale();
    Transform::from_scale(s, s)
}

#[derive(Clone, Copy, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[allow(dead_code)]
    pub fn padded(&self, pad: f32) -> Self {
        Self {
            x: self.x - pad,
            y: self.y - pad,
            w: self.w + pad * 2.0,
            h: self.h + pad * 2.0,
        }
    }
}

pub fn mix_white(rgb: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (rgb[0] as f32 + (255.0 - rgb[0] as f32) * t).round() as u8,
        (rgb[1] as f32 + (255.0 - rgb[1] as f32) * t).round() as u8,
        (rgb[2] as f32 + (255.0 - rgb[2] as f32) * t).round() as u8,
    ]
}

pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_rounded(pixmap: &mut Pixmap, rect: RectF, r: f32, color: Color) {
    if let Some(p) = rounded_rect(rect.x, rect.y, rect.w, rect.h, r) {
        let paint = Paint {
            shader: Shader::SolidColor(color),
            anti_alias: true,
            ..Default::default()
        };
        pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
    }
}

pub fn stroke_rounded(pixmap: &mut Pixmap, rect: RectF, r: f32, width: f32, color: Color) {
    if let Some(p) = rounded_rect(rect.x, rect.y, rect.w, rect.h, r) {
        let paint = Paint {
            shader: Shader::SolidColor(color),
            anti_alias: true,
            ..Default::default()
        };
        pixmap.stroke_path(
            &p,
            &paint,
            &Stroke { width, ..Default::default() },
            ui_transform(),
            None,
        );
    }
}

#[inline]
fn char_advance(font: &Font, ch: char, size: f32) -> f32 {
    let font_key = font as *const Font as usize;
    let size_key = (size * 16.0).round() as u32;
    ADVANCE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(&adv) = map.get(&(font_key, ch, size_key)) {
            return adv;
        }
        if map.len() >= 4096 {
            map.clear();
        }
        let adv = font.metrics(ch, size).advance_width;
        map.insert((font_key, ch, size_key), adv);
        adv
    })
}

pub fn measure_text_width(font: &Font, text: &str, size: f32) -> f32 {
    text.chars().map(|ch| char_advance(font, ch, size)).sum()
}

pub fn draw_text_clipped(
    pixmap: &mut Pixmap,
    font: &Font,
    text: &str,
    size: f32,
    draw_x: f32,
    baseline_y: f32,
    clip_min_x: f32,
    clip_max_x: f32,
    fade_edges: bool,
    rgb: [u8; 3],
) {
    let s = ui_scale();
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let mut cursor_x = draw_x * s;
    let base_y = baseline_y * s;
    let s_min_x = clip_min_x * s;
    let s_max_x = clip_max_x * s;
    let min_px = (s_min_x.floor() as i32).max(0);
    let max_px = (s_max_x.ceil() as i32).min(pw);
    let fade_w = 10.0f32 * s;
    let scaled_size = size * s;
    let font_key = font as *const Font as usize;
    let size_key = (scaled_size * 16.0).round() as u32;

    GLYPH_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= 4096 {
            map.clear();
        }
        for ch in text.chars() {
            let g = map.entry((font_key, ch, size_key)).or_insert_with(|| {
                let (metrics, bitmap) = font.rasterize(ch, scaled_size);
                CachedGlyph {
                    xmin: metrics.xmin,
                    ymin: metrics.ymin,
                    width: metrics.width,
                    height: metrics.height,
                    advance_width: metrics.advance_width,
                    bitmap,
                }
            });

            let gx = cursor_x.round() as i32 + g.xmin;
            let gy = base_y.round() as i32 - g.height as i32 - g.ymin;

            if gx < max_px && gx + g.width as i32 > min_px && gy < ph && gy + g.height as i32 > 0 && g.width > 0 && g.height > 0 {
                let row_start = (0 - gy).max(0) as usize;
                let row_end = ((ph - gy).max(0) as usize).min(g.height);
                let col_start = (min_px - gx).max(0) as usize;
                let col_end = ((max_px - gx).max(0) as usize).min(g.width);

                if !fade_edges {
                    let r = rgb[0] as u16;
                    let gr = rgb[1] as u16;
                    let b = rgb[2] as u16;
                    for row in row_start..row_end {
                        let py = gy + row as i32;
                        let bmp_row = &g.bitmap[row * g.width..row * g.width + g.width];
                        let dst_row_off = (py * pw) as usize;
                        for col in col_start..col_end {
                            let a = bmp_row[col];
                            if a <= 2 {
                                continue;
                            }
                            let idx = (dst_row_off + (gx + col as i32) as usize) * 4;
                            let a16 = a as u16;
                            if a == 255 {
                                data[idx] = rgb[0];
                                data[idx + 1] = rgb[1];
                                data[idx + 2] = rgb[2];
                                data[idx + 3] = 255;
                            } else {
                                let inv = 255 - a16;
                                data[idx] = ((r * a16 + data[idx] as u16 * inv) / 255) as u8;
                                data[idx + 1] = ((gr * a16 + data[idx + 1] as u16 * inv) / 255) as u8;
                                data[idx + 2] = ((b * a16 + data[idx + 2] as u16 * inv) / 255) as u8;
                                data[idx + 3] = ((255 * a16 + data[idx + 3] as u16 * inv) / 255).min(255) as u8;
                            }
                        }
                    }
                } else {
                    for row in row_start..row_end {
                        let py = gy + row as i32;
                        let bmp_row = &g.bitmap[row * g.width..row * g.width + g.width];
                        let dst_row_off = (py * pw) as usize;
                        for col in col_start..col_end {
                            let raw_a = bmp_row[col];
                            if raw_a <= 2 {
                                continue;
                            }
                            let px = gx + col as i32;
                            let fx = px as f32 + 0.5;
                            let left_f = ((fx - s_min_x) / fade_w).clamp(0.0, 1.0);
                            let right_f = ((s_max_x - fx) / fade_w).clamp(0.0, 1.0);
                            let cov = (raw_a as f32 / 255.0) * left_f.min(right_f);
                            if cov <= 0.01 {
                                continue;
                            }
                            let idx = (dst_row_off + px as usize) * 4;
                            let inv = 1.0 - cov;
                            data[idx] = (rgb[0] as f32 * cov + data[idx] as f32 * inv) as u8;
                            data[idx + 1] = (rgb[1] as f32 * cov + data[idx + 1] as f32 * inv) as u8;
                            data[idx + 2] = (rgb[2] as f32 * cov + data[idx + 2] as f32 * inv) as u8;
                            data[idx + 3] = (255.0 * cov + data[idx + 3] as f32 * inv).min(255.0) as u8;
                        }
                    }
                }
            }
            cursor_x += g.advance_width;
            if cursor_x >= s_max_x {
                break;
            }
        }
    });
}

pub fn draw_text(
    pixmap: &mut Pixmap,
    font: &Font,
    text: &str,
    size: f32,
    x: f32,
    baseline_y: f32,
    max_x: f32,
    rgb: [u8; 3],
) {
    let avail = max_x - x;
    if avail <= 2.0 || text.is_empty() {
        return;
    }
    if measure_text_width(font, text, size) <= avail {
        draw_text_clipped(pixmap, font, text, size, x, baseline_y, x, max_x, false, rgb);
        return;
    }

    let ellipsis = "\u{2026}";
    let ell_w = measure_text_width(font, ellipsis, size);
    let limit = (avail - ell_w).max(0.0);
    let mut used = 0.0f32;
    let mut end_byte = 0usize;
    for (idx, ch) in text.char_indices() {
        let w = char_advance(font, ch, size);
        if used + w > limit {
            break;
        }
        used += w;
        end_byte = idx + ch.len_utf8();
    }

    let prefix = &text[..end_byte];
    draw_text_clipped(pixmap, font, prefix, size, x, baseline_y, x, max_x, false, rgb);
    draw_text_clipped(pixmap, font, ellipsis, size, x + used, baseline_y, x, max_x, false, rgb);
}

#[allow(dead_code)]
pub fn draw_text_marquee(
    pixmap: &mut Pixmap,
    font: &Font,
    text: &str,
    size: f32,
    x: f32,
    baseline_y: f32,
    max_x: f32,
    elapsed: f32,
    speed: f32,
    rgb: [u8; 3],
) {
    let avail = max_x - x;
    if avail <= 2.0 || text.is_empty() {
        return;
    }
    let full_w = measure_text_width(font, text, size);
    if full_w <= avail {
        draw_text_clipped(pixmap, font, text, size, x, baseline_y, x, max_x, false, rgb);
        return;
    }

    let gap = 36.0;
    let span = full_w + gap;
    let pause = 1.4f32;
    let speed = speed.max(8.0);
    let cycle = pause + span / speed;
    let phase = elapsed % cycle;
    let offset = if phase < pause { 0.0 } else { (phase - pause) * speed };

    draw_text_clipped(pixmap, font, text, size, x - offset, baseline_y, x, max_x, true, rgb);
    if x - offset + span < max_x {
        draw_text_clipped(pixmap, font, text, size, x - offset + span, baseline_y, x, max_x, true, rgb);
    }
}
