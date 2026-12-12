use crate::ui_draw::ui_transform;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Shader, Stroke};

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5);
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

fn circle_path(cx: f32, cy: f32, r: f32) -> Option<Path> {
    PathBuilder::from_circle(cx, cy, r)
}

fn solid_paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(Color::from_rgba8(r, g, b, a)),
        anti_alias: true,
        ..Default::default()
    }
}

fn fill_circle(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, paint: &Paint) {
    if let Some(p) = circle_path(cx, cy, r) {
        pixmap.fill_path(&p, paint, FillRule::Winding, ui_transform(), None);
    }
}

fn draw_spotify(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    fill_circle(pixmap, cx, cy, r, &solid_paint(29, 185, 84, 255));
    let wave_paint = solid_paint(14, 14, 18, 255);
    let stroke = Stroke {
        width: (r * 0.16).max(1.2),
        line_cap: tiny_skia::LineCap::Round,
        ..Default::default()
    };

    for (dy, span, arch) in [(-0.26, 0.58, 0.18), (0.02, 0.48, 0.14), (0.28, 0.38, 0.10)] {
        let mut pb = PathBuilder::new();
        let y = cy + r * dy;
        pb.move_to(cx - r * span, y);
        pb.quad_to(cx + r * 0.04, y - r * arch, cx + r * span, y + r * 0.08);
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &wave_paint, &stroke, ui_transform(), None);
        }
    }
}

fn draw_chrome(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    // Base green, top red, right-bottom yellow segments
    fill_circle(pixmap, cx, cy, r, &solid_paint(52, 168, 83, 255));

    let mut red_pb = PathBuilder::new();
    red_pb.move_to(cx, cy);
    red_pb.line_to(cx - r * 0.86, cy - r * 0.5);
    red_pb.quad_to(cx, cy - r * 1.25, cx + r * 0.96, cy - r * 0.28);
    red_pb.close();
    if let Some(p) = red_pb.finish() {
        pixmap.fill_path(&p, &solid_paint(234, 67, 53, 255), FillRule::Winding, ui_transform(), None);
    }

    let mut yel_pb = PathBuilder::new();
    yel_pb.move_to(cx, cy);
    yel_pb.line_to(cx + r * 0.96, cy - r * 0.28);
    yel_pb.quad_to(cx + r * 0.9, cy + r * 1.05, cx - r * 0.1, cy + r);
    yel_pb.close();
    if let Some(p) = yel_pb.finish() {
        pixmap.fill_path(&p, &solid_paint(251, 188, 5, 255), FillRule::Winding, ui_transform(), None);
    }

    fill_circle(pixmap, cx, cy, r * 0.48, &solid_paint(245, 245, 250, 255));
    fill_circle(pixmap, cx, cy, r * 0.36, &solid_paint(66, 133, 244, 255));
}

fn draw_brave(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(cx - r * 0.72, cy - r * 0.78);
    pb.line_to(cx + r * 0.72, cy - r * 0.78);
    pb.line_to(cx + r * 0.88, cy - r * 0.12);
    pb.line_to(cx, cy + r * 0.95);
    pb.line_to(cx - r * 0.88, cy - r * 0.12);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.fill_path(&p, &solid_paint(251, 84, 43, 255), FillRule::Winding, ui_transform(), None);
    }

    let mut inner = PathBuilder::new();
    inner.move_to(cx - r * 0.42, cy - r * 0.38);
    inner.line_to(cx + r * 0.42, cy - r * 0.38);
    inner.line_to(cx, cy + r * 0.48);
    inner.close();
    if let Some(p) = inner.finish() {
        pixmap.fill_path(&p, &solid_paint(255, 240, 232, 240), FillRule::Winding, ui_transform(), None);
    }
}

fn draw_edge(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    fill_circle(pixmap, cx, cy, r, &solid_paint(0, 120, 212, 255));
    fill_circle(pixmap, cx + r * 0.14, cy - r * 0.14, r * 0.62, &solid_paint(56, 189, 248, 255));
    fill_circle(pixmap, cx + r * 0.18, cy + r * 0.16, r * 0.34, &solid_paint(14, 14, 18, 255));
}

fn draw_firefox(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    fill_circle(pixmap, cx, cy, r, &solid_paint(255, 113, 57, 255));
    fill_circle(pixmap, cx + r * 0.08, cy + r * 0.08, r * 0.56, &solid_paint(91, 91, 214, 255));
    let mut ear = PathBuilder::new();
    ear.move_to(cx - r * 0.6, cy - r * 0.75);
    ear.line_to(cx - r * 0.1, cy - r * 0.45);
    ear.line_to(cx - r * 0.55, cy - r * 0.15);
    ear.close();
    if let Some(p) = ear.finish() {
        pixmap.fill_path(&p, &solid_paint(255, 184, 77, 255), FillRule::Winding, ui_transform(), None);
    }
}

fn draw_vlc(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    // Traffic cone
    let mut cone = PathBuilder::new();
    cone.move_to(cx - r * 0.22, cy - r * 0.9);
    cone.line_to(cx + r * 0.22, cy - r * 0.9);
    cone.line_to(cx + r * 0.78, cy + r * 0.72);
    cone.line_to(cx - r * 0.78, cy + r * 0.72);
    cone.close();
    if let Some(p) = cone.finish() {
        pixmap.fill_path(&p, &solid_paint(255, 136, 0, 255), FillRule::Winding, ui_transform(), None);
    }

    let mut stripe = PathBuilder::new();
    stripe.move_to(cx - r * 0.44, cy - r * 0.2);
    stripe.line_to(cx + r * 0.44, cy - r * 0.2);
    stripe.line_to(cx + r * 0.58, cy + r * 0.22);
    stripe.line_to(cx - r * 0.58, cy + r * 0.22);
    stripe.close();
    if let Some(p) = stripe.finish() {
        pixmap.fill_path(&p, &solid_paint(245, 245, 250, 255), FillRule::Winding, ui_transform(), None);
    }

    if let Some(base) = rounded_rect_path(cx - r * 0.88, cy + r * 0.62, r * 1.76, r * 0.28, r * 0.1) {
        pixmap.fill_path(&base, &solid_paint(230, 110, 0, 255), FillRule::Winding, ui_transform(), None);
    }
}

fn draw_music_note(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, bg: Option<(u8, u8, u8)>) {
    if let Some((br, bg_c, bb)) = bg {
        if let Some(box_p) = rounded_rect_path(cx - r, cy - r, r * 2.0, r * 2.0, r * 0.45) {
            pixmap.fill_path(&box_p, &solid_paint(br, bg_c, bb, 255), FillRule::Winding, ui_transform(), None);
        }
    }
    let note_paint = if bg.is_some() {
        solid_paint(255, 255, 255, 255)
    } else {
        solid_paint(147, 197, 253, 255)
    };
    let s = if bg.is_some() { r * 0.65 } else { r * 0.85 };
    fill_circle(pixmap, cx - s * 0.36, cy + s * 0.46, s * 0.26, &note_paint);
    fill_circle(pixmap, cx + s * 0.38, cy + s * 0.32, s * 0.26, &note_paint);

    if let Some(stem1) = rounded_rect_path(cx - s * 0.2, cy - s * 0.56, s * 0.16, s * 1.02, s * 0.06) {
        pixmap.fill_path(&stem1, &note_paint, FillRule::Winding, ui_transform(), None);
    }
    if let Some(stem2) = rounded_rect_path(cx + s * 0.52, cy - s * 0.70, s * 0.16, s * 1.02, s * 0.06) {
        pixmap.fill_path(&stem2, &note_paint, FillRule::Winding, ui_transform(), None);
    }
    let mut beam = PathBuilder::new();
    beam.move_to(cx - s * 0.2, cy - s * 0.56);
    beam.line_to(cx + s * 0.68, cy - s * 0.72);
    beam.line_to(cx + s * 0.68, cy - s * 0.48);
    beam.line_to(cx - s * 0.2, cy - s * 0.32);
    beam.close();
    if let Some(p) = beam.finish() {
        pixmap.fill_path(&p, &note_paint, FillRule::Winding, ui_transform(), None);
    }
}

fn draw_tidal(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    let d = r * 0.32;
    let paint = solid_paint(245, 245, 250, 255);
    for (dx, dy) in [(-d * 1.35, -d * 0.45), (0.0, -d * 0.45), (d * 1.35, -d * 0.45), (0.0, d * 0.9)] {
        let mut pb = PathBuilder::new();
        let px = cx + dx;
        let py = cy + dy;
        pb.move_to(px, py - d * 0.62);
        pb.line_to(px + d * 0.62, py);
        pb.line_to(px, py + d * 0.62);
        pb.line_to(px - d * 0.62, py);
        pb.close();
        if let Some(p) = pb.finish() {
            pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
        }
    }
}

fn draw_discord(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32) {
    fill_circle(pixmap, cx, cy, r, &solid_paint(88, 101, 242, 255));
    if let Some(body) = rounded_rect_path(cx - r * 0.58, cy - r * 0.36, r * 1.16, r * 0.72, r * 0.28) {
        pixmap.fill_path(&body, &solid_paint(255, 255, 255, 255), FillRule::Winding, ui_transform(), None);
    }
    let eye = solid_paint(88, 101, 242, 255);
    fill_circle(pixmap, cx - r * 0.24, cy, r * 0.14, &eye);
    fill_circle(pixmap, cx + r * 0.24, cy, r * 0.14, &eye);
}

pub fn draw_source_icon(pixmap: &mut Pixmap, source_app: &str, cx: f32, cy: f32, size: f32) {
    let r = size * 0.5;
    match source_app {
        "Spotify" => draw_spotify(pixmap, cx, cy, r),
        "Chrome" => draw_chrome(pixmap, cx, cy, r),
        "Brave" => draw_brave(pixmap, cx, cy, r),
        "Edge" => draw_edge(pixmap, cx, cy, r),
        "Firefox" => draw_firefox(pixmap, cx, cy, r),
        "VLC" => draw_vlc(pixmap, cx, cy, r),
        "Apple Music" => draw_music_note(pixmap, cx, cy, r, Some((250, 45, 72))),
        "Tidal" => draw_tidal(pixmap, cx, cy, r),
        "Discord" => draw_discord(pixmap, cx, cy, r),
        _ => draw_music_note(pixmap, cx, cy, r, None),
    }
}

pub fn is_headphone_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("earbud")
        || lower.contains("buds")
        || lower.contains("airpods")
}

pub fn draw_speaker_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.5;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);

    // Speaker body + cone
    let mut cone = PathBuilder::new();
    cone.move_to(cx - r * 0.78, cy - r * 0.28);
    cone.line_to(cx - r * 0.40, cy - r * 0.28);
    cone.line_to(cx + r * 0.04, cy - r * 0.66);
    cone.line_to(cx + r * 0.04, cy + r * 0.66);
    cone.line_to(cx - r * 0.40, cy + r * 0.28);
    cone.line_to(cx - r * 0.78, cy + r * 0.28);
    cone.close();
    if let Some(p) = cone.finish() {
        pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
    }

    let stroke = Stroke {
        width: (r * 0.19).max(1.2),
        line_cap: tiny_skia::LineCap::Round,
        ..Default::default()
    };

    let mut wave1 = PathBuilder::new();
    wave1.move_to(cx + r * 0.30, cy - r * 0.32);
    wave1.quad_to(cx + r * 0.56, cy, cx + r * 0.30, cy + r * 0.32);
    if let Some(p) = wave1.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }

    let mut wave2 = PathBuilder::new();
    wave2.move_to(cx + r * 0.56, cy - r * 0.56);
    wave2.quad_to(cx + r * 0.96, cy, cx + r * 0.56, cy + r * 0.56);
    if let Some(p) = wave2.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }
}

pub fn draw_muted_speaker_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.5;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);

    let mut cone = PathBuilder::new();
    cone.move_to(cx - r * 0.78, cy - r * 0.28);
    cone.line_to(cx - r * 0.40, cy - r * 0.28);
    cone.line_to(cx + r * 0.04, cy - r * 0.66);
    cone.line_to(cx + r * 0.04, cy + r * 0.66);
    cone.line_to(cx - r * 0.40, cy + r * 0.28);
    cone.line_to(cx - r * 0.78, cy + r * 0.28);
    cone.close();
    if let Some(p) = cone.finish() {
        pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
    }

    let stroke = Stroke {
        width: (r * 0.2).max(1.2),
        line_cap: tiny_skia::LineCap::Round,
        ..Default::default()
    };
    let mut x1 = PathBuilder::new();
    x1.move_to(cx + r * 0.28, cy - r * 0.28);
    x1.line_to(cx + r * 0.76, cy + r * 0.28);
    if let Some(p) = x1.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }
    let mut x2 = PathBuilder::new();
    x2.move_to(cx + r * 0.76, cy - r * 0.28);
    x2.line_to(cx + r * 0.28, cy + r * 0.28);
    if let Some(p) = x2.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }
}

pub fn draw_headphone_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.5;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);
    let stroke = Stroke {
        width: (r * 0.22).max(1.4),
        line_cap: tiny_skia::LineCap::Round,
        ..Default::default()
    };

    let mut arch = PathBuilder::new();
    arch.move_to(cx - r * 0.66, cy + r * 0.14);
    arch.quad_to(cx - r * 0.68, cy - r * 0.86, cx, cy - r * 0.86);
    arch.quad_to(cx + r * 0.68, cy - r * 0.86, cx + r * 0.66, cy + r * 0.14);
    if let Some(p) = arch.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }

    if let Some(left_cup) = rounded_rect_path(cx - r * 0.82, cy - r * 0.02, r * 0.36, r * 0.68, r * 0.16) {
        pixmap.fill_path(&left_cup, &paint, FillRule::Winding, ui_transform(), None);
    }
    if let Some(right_cup) = rounded_rect_path(cx + r * 0.46, cy - r * 0.02, r * 0.36, r * 0.68, r * 0.16) {
        pixmap.fill_path(&right_cup, &paint, FillRule::Winding, ui_transform(), None);
    }
}

pub fn draw_output_device_icon(
    pixmap: &mut Pixmap,
    device_name: &str,
    cx: f32,
    cy: f32,
    size: f32,
    rgba: [u8; 4],
) {
    if is_headphone_name(device_name) {
        draw_headphone_icon(pixmap, cx, cy, size, rgba);
    } else {
        draw_speaker_icon(pixmap, cx, cy, size, rgba);
    }
}

pub fn draw_check_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.5;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);
    let stroke = Stroke {
        width: (r * 0.3).max(1.5),
        line_cap: tiny_skia::LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    let mut pb = PathBuilder::new();
    pb.move_to(cx - r * 0.62, cy + r * 0.04);
    pb.line_to(cx - r * 0.14, cy + r * 0.52);
    pb.line_to(cx + r * 0.66, cy - r * 0.44);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }
}

pub fn draw_bell_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.5;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);

    // Bell dome + flared skirt
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - r * 0.88);
    pb.quad_to(cx + r * 0.62, cy - r * 0.82, cx + r * 0.62, cy - r * 0.10);
    pb.line_to(cx + r * 0.84, cy + r * 0.46);
    pb.line_to(cx - r * 0.84, cy + r * 0.46);
    pb.line_to(cx - r * 0.62, cy - r * 0.10);
    pb.quad_to(cx - r * 0.62, cy - r * 0.82, cx, cy - r * 0.88);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
    }

    // Clapper at bottom
    fill_circle(pixmap, cx, cy + r * 0.68, (r * 0.22).max(1.2), &paint);
}

pub fn draw_close_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, rgba: [u8; 4]) {
    let r = size * 0.42;
    let paint = solid_paint(rgba[0], rgba[1], rgba[2], rgba[3]);
    let stroke = Stroke {
        width: (size * 0.18).max(1.3),
        line_cap: tiny_skia::LineCap::Round,
        ..Default::default()
    };

    let mut pb1 = PathBuilder::new();
    pb1.move_to(cx - r, cy - r);
    pb1.line_to(cx + r, cy + r);
    if let Some(p) = pb1.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }

    let mut pb2 = PathBuilder::new();
    pb2.move_to(cx + r, cy - r);
    pb2.line_to(cx - r, cy + r);
    if let Some(p) = pb2.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, ui_transform(), None);
    }
}

pub fn draw_notif_app_icon(pixmap: &mut Pixmap, app_name: &str, cx: f32, cy: f32, size: f32) {
    let lower = app_name.to_lowercase();
    if lower.contains("discord") {
        draw_discord(pixmap, cx, cy, size * 0.5);
        return;
    }
    if lower.contains("spotify") {
        draw_spotify(pixmap, cx, cy, size * 0.5);
        return;
    }
    if lower.contains("chrome") {
        draw_chrome(pixmap, cx, cy, size * 0.5);
        return;
    }
    if lower.contains("brave") {
        draw_brave(pixmap, cx, cy, size * 0.5);
        return;
    }
    if lower.contains("edge") {
        draw_edge(pixmap, cx, cy, size * 0.5);
        return;
    }
    if lower.contains("firefox") {
        draw_firefox(pixmap, cx, cy, size * 0.5);
        return;
    }

    let (r, g, b) = if lower.contains("whatsapp") {
        (37, 211, 102)
    } else if lower.contains("telegram") {
        (42, 171, 238)
    } else if lower.contains("mail") || lower.contains("outlook") {
        (37, 137, 245)
    } else if lower.contains("slack") {
        (139, 92, 246)
    } else if lower.contains("teams") {
        (98, 100, 167)
    } else if lower.contains("clock") || lower.contains("alarm") || lower.contains("timer") {
        (245, 158, 11)
    } else {
        (251, 146, 60)
    };

    let half = size * 0.5;
    if let Some(box_p) = rounded_rect_path(cx - half, cy - half, size, size, size * 0.3) {
        pixmap.fill_path(&box_p, &solid_paint(r, g, b, 235), FillRule::Winding, ui_transform(), None);
    }
    draw_bell_icon(pixmap, cx, cy, size * 0.58, [255, 255, 255, 245]);
}
