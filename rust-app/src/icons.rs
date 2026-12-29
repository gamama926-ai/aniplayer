use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

pub fn draw_play(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34_f32;
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x - r * 0.70_f32, c.y - r),
            Pos2::new(c.x + r * 0.95_f32, c.y),
            Pos2::new(c.x - r * 0.70_f32, c.y + r),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_pause(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let h = rect.height() * 0.62_f32;
    let w = (rect.width() * 0.17_f32).max(2.5_f32);
    let gap = w * 1.45_f32;
    let left = Rect::from_center_size(Pos2::new(c.x - gap * 0.5_f32 - w * 0.3_f32, c.y), Vec2::new(w, h));
    let right = Rect::from_center_size(Pos2::new(c.x + gap * 0.5_f32 + w * 0.3_f32, c.y), Vec2::new(w, h));
    painter.rect_filled(left, CornerRadius::same(1), color);
    painter.rect_filled(right, CornerRadius::same(1), color);
}

pub fn draw_prev(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.28_f32;
    let bar = Rect::from_center_size(Pos2::new(c.x - r * 0.95_f32, c.y), Vec2::new(2.2_f32, r * 2.0_f32));
    painter.rect_filled(bar, CornerRadius::same(1), color);
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x + r * 0.95_f32, c.y - r),
            Pos2::new(c.x - r * 0.55_f32, c.y),
            Pos2::new(c.x + r * 0.95_f32, c.y + r),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_next(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.28_f32;
    let bar = Rect::from_center_size(Pos2::new(c.x + r * 0.95_f32, c.y), Vec2::new(2.2_f32, r * 2.0_f32));
    painter.rect_filled(bar, CornerRadius::same(1), color);
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x - r * 0.95_f32, c.y - r),
            Pos2::new(c.x + r * 0.55_f32, c.y),
            Pos2::new(c.x - r * 0.95_f32, c.y + r),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_volume(painter: &Painter, rect: Rect, color: Color32, muted: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.34_f32;
    // Speaker body + cone
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(c.x - s * 0.65_f32, c.y), Vec2::new(s * 0.55_f32, s * 0.72_f32)),
        CornerRadius::same(1),
        color,
    );
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x - s * 0.45_f32, c.y - s * 0.36_f32),
            Pos2::new(c.x + s * 0.12_f32, c.y - s * 0.92_f32),
            Pos2::new(c.x + s * 0.12_f32, c.y + s * 0.92_f32),
            Pos2::new(c.x - s * 0.45_f32, c.y + s * 0.36_f32),
        ],
        color,
        Stroke::NONE,
    ));

    let st = Stroke::new(1.6_f32, color);
    if muted {
        let x0 = c.x + s * 0.42_f32;
        let x1 = c.x + s * 1.05_f32;
        let dy = s * 0.38_f32;
        painter.line_segment([Pos2::new(x0, c.y - dy), Pos2::new(x1, c.y + dy)], st);
        painter.line_segment([Pos2::new(x1, c.y - dy), Pos2::new(x0, c.y + dy)], st);
    } else {
        painter.line_segment(
            [Pos2::new(c.x + s * 0.45_f32, c.y - s * 0.34_f32), Pos2::new(c.x + s * 0.60_f32, c.y)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + s * 0.60_f32, c.y), Pos2::new(c.x + s * 0.45_f32, c.y + s * 0.34_f32)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + s * 0.78_f32, c.y - s * 0.62_f32), Pos2::new(c.x + s * 1.02_f32, c.y)],
            st,
        );
        painter.line_segment(
            [Pos2::new(c.x + s * 1.02_f32, c.y), Pos2::new(c.x + s * 0.78_f32, c.y + s * 0.62_f32)],
            st,
        );
    }
}

pub fn draw_fullscreen(painter: &Painter, rect: Rect, color: Color32, is_fs: bool) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.32_f32;
    let l = r * 0.56_f32;
    let st = Stroke::new(1.7_f32, color);

    if !is_fs {
        let corners = [(-1.0_f32, -1.0_f32), (1.0_f32, -1.0_f32), (-1.0_f32, 1.0_f32), (1.0_f32, 1.0_f32)];
        for (sx, sy) in corners {
            let p = Pos2::new(c.x + sx * r, c.y + sy * r);
            painter.line_segment([p, Pos2::new(p.x - sx * l, p.y)], st);
            painter.line_segment([p, Pos2::new(p.x, p.y - sy * l)], st);
        }
    } else {
        let corners = [(-1.0_f32, -1.0_f32), (1.0_f32, -1.0_f32), (-1.0_f32, 1.0_f32), (1.0_f32, 1.0_f32)];
        for (sx, sy) in corners {
            let p = Pos2::new(c.x + sx * (r * 0.42_f32), c.y + sy * (r * 0.42_f32));
            painter.line_segment([p, Pos2::new(p.x + sx * l, p.y)], st);
            painter.line_segment([p, Pos2::new(p.x, p.y + sy * l)], st);
        }
    }
}

pub fn draw_search(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center() + Vec2::new(-1.5_f32, -1.5_f32);
    let r = rect.width().min(rect.height()) * 0.25_f32;
    let st = Stroke::new(1.7_f32, color);
    painter.circle_stroke(c, r, st);
    painter.line_segment(
        [
            Pos2::new(c.x + r * 0.72_f32, c.y + r * 0.72_f32),
            Pos2::new(c.x + r * 1.65_f32, c.y + r * 1.65_f32),
        ],
        st,
    );
}

pub fn draw_settings(painter: &Painter, rect: Rect, color: Color32) {
    // Minimalist 3-slider icon
    let c = rect.center();
    let half = rect.width().min(rect.height()) * 0.34_f32;
    let st = Stroke::new(1.5_f32, color);
    let rows = [(-0.60_f32, -0.35_f32), (0.0_f32, 0.38_f32), (0.60_f32, -0.10_f32)];
    for (ry, kx) in rows {
        let y = c.y + ry * half;
        painter.line_segment([Pos2::new(c.x - half, y), Pos2::new(c.x + half, y)], st);
        painter.circle_filled(Pos2::new(c.x + kx * half, y), 2.5_f32, color);
    }
}

pub fn draw_back(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.24_f32;
    let st = Stroke::new(1.8_f32, color);
    painter.line_segment([Pos2::new(c.x + r * 0.5_f32, c.y - r), Pos2::new(c.x - r * 0.55_f32, c.y)], st);
    painter.line_segment([Pos2::new(c.x - r * 0.55_f32, c.y), Pos2::new(c.x + r * 0.5_f32, c.y + r)], st);
}

pub fn draw_pin(painter: &Painter, rect: Rect, color: Color32, active: bool) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.30_f32;
    let st = Stroke::new(1.6_f32, color);
    let head = [
        Pos2::new(c.x - s * 0.65_f32, c.y - s * 0.9_f32),
        Pos2::new(c.x + s * 0.65_f32, c.y - s * 0.9_f32),
        Pos2::new(c.x + s * 0.45_f32, c.y + s * 0.05_f32),
        Pos2::new(c.x - s * 0.45_f32, c.y + s * 0.05_f32),
    ];
    if active {
        painter.add(Shape::convex_polygon(head.to_vec(), color, Stroke::NONE));
    } else {
        painter.add(Shape::closed_line(head.to_vec(), st));
    }
    painter.line_segment(
        [Pos2::new(c.x, c.y + s * 0.05_f32), Pos2::new(c.x, c.y + s * 1.0_f32)],
        st,
    );
}

pub fn draw_camera(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.56_f32;
    let h = rect.height() * 0.40_f32;
    let st = Stroke::new(1.5_f32, color);
    let body = Rect::from_center_size(Pos2::new(c.x, c.y + 1.0_f32), Vec2::new(w, h));
    painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(c.x, body.top() - 1.5_f32), Vec2::new(w * 0.36_f32, 3.0_f32)),
        CornerRadius::same(1),
        color,
    );
    painter.circle_stroke(body.center(), h * 0.28_f32, st);
}

pub fn draw_download(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.30_f32;
    let st = Stroke::new(1.6_f32, color);
    painter.line_segment([Pos2::new(c.x, c.y - s * 0.9_f32), Pos2::new(c.x, c.y + s * 0.45_f32)], st);
    painter.line_segment(
        [Pos2::new(c.x - s * 0.55_f32, c.y - s * 0.05_f32), Pos2::new(c.x, c.y + s * 0.50_f32)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x + s * 0.55_f32, c.y - s * 0.05_f32), Pos2::new(c.x, c.y + s * 0.50_f32)],
        st,
    );
    painter.line_segment(
        [Pos2::new(c.x - s * 0.85_f32, c.y + s * 0.95_f32), Pos2::new(c.x + s * 0.85_f32, c.y + s * 0.95_f32)],
        st,
    );
}

pub fn draw_grid(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let d = rect.width().min(rect.height()) * 0.16_f32;
    let sz = Vec2::new(d * 1.45_f32, d * 1.45_f32);
    for (sx, sy) in [(-1.0_f32, -1.0_f32), (1.0_f32, -1.0_f32), (-1.0_f32, 1.0_f32), (1.0_f32, 1.0_f32)] {
        painter.rect_filled(
            Rect::from_center_size(Pos2::new(c.x + sx * d * 1.1_f32, c.y + sy * d * 1.1_f32), sz),
            CornerRadius::same(1),
            color,
        );
    }
}

pub fn draw_list(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let hw = rect.width() * 0.28_f32;
    let st = Stroke::new(1.7_f32, color);
    for dy in [-5.0_f32, 0.0_f32, 5.0_f32] {
        painter.line_segment([Pos2::new(c.x - hw, c.y + dy), Pos2::new(c.x + hw, c.y + dy)], st);
    }
}

pub fn draw_pip(painter: &Painter, rect: Rect, color: Color32, active: bool) {
    let outer = Rect::from_center_size(
        rect.center(),
        Vec2::new(rect.width() * 0.58_f32, rect.height() * 0.44_f32),
    );
    painter.rect_stroke(outer, CornerRadius::same(2), Stroke::new(1.5_f32, color), StrokeKind::Inside);
    let inner = Rect::from_min_max(
        Pos2::new(outer.right() - outer.width() * 0.48_f32, outer.bottom() - outer.height() * 0.50_f32),
        Pos2::new(outer.right() - 2.2_f32, outer.bottom() - 2.2_f32),
    );
    if active {
        painter.rect_filled(inner, CornerRadius::same(1), color);
    } else {
        painter.rect_stroke(inner, CornerRadius::same(1), Stroke::new(1.3_f32, color), StrokeKind::Inside);
    }
}

pub fn draw_dice(painter: &Painter, rect: Rect, color: Color32) {
    let box_r = Rect::from_center_size(
        rect.center(),
        Vec2::new(rect.width() * 0.56_f32, rect.height() * 0.56_f32),
    );
    painter.rect_stroke(box_r, CornerRadius::same(3), Stroke::new(1.5_f32, color), StrokeKind::Inside);
    let d = box_r.width() * 0.24_f32;
    let c = box_r.center();
    for (ox, oy) in [(-d, -d), (d, -d), (0.0_f32, 0.0_f32), (-d, d), (d, d)] {
        painter.circle_filled(Pos2::new(c.x + ox, c.y + oy), 1.5_f32, color);
    }
}

pub fn draw_home(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.36_f32;
    let st = Stroke::new(1.6_f32, color);
    // Roof
    painter.line_segment([Pos2::new(c.x - s, c.y - s * 0.05), Pos2::new(c.x, c.y - s * 0.92)], st);
    painter.line_segment([Pos2::new(c.x, c.y - s * 0.92), Pos2::new(c.x + s, c.y - s * 0.05)], st);
    // Walls & floor
    let x0 = c.x - s * 0.72;
    let x1 = c.x + s * 0.72;
    let yt = c.y - s * 0.18;
    let yb = c.y + s * 0.88;
    painter.line_segment([Pos2::new(x0, yt), Pos2::new(x0, yb)], st);
    painter.line_segment([Pos2::new(x1, yt), Pos2::new(x1, yb)], st);
    painter.line_segment([Pos2::new(x0, yb), Pos2::new(x1, yb)], st);
}

pub fn draw_compass(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36_f32;
    let st = Stroke::new(1.5_f32, color);
    painter.circle_stroke(c, r, st);
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x + r * 0.48, c.y - r * 0.48),
            Pos2::new(c.x + r * 0.14, c.y + r * 0.14),
            Pos2::new(c.x - r * 0.48, c.y + r * 0.48),
            Pos2::new(c.x - r * 0.14, c.y - r * 0.14),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_bookmark(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let w = rect.width().min(rect.height()) * 0.27_f32;
    let h = rect.width().min(rect.height()) * 0.38_f32;
    let st = Stroke::new(1.6_f32, color);
    let pts = vec![
        Pos2::new(c.x - w, c.y - h),
        Pos2::new(c.x + w, c.y - h),
        Pos2::new(c.x + w, c.y + h),
        Pos2::new(c.x, c.y + h * 0.42),
        Pos2::new(c.x - w, c.y + h),
    ];
    painter.add(Shape::closed_line(pts, st));
}

pub fn draw_clock(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36_f32;
    let st = Stroke::new(1.5_f32, color);
    painter.circle_stroke(c, r, st);
    painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.56)], st);
    painter.line_segment([c, Pos2::new(c.x + r * 0.46, c.y + r * 0.18)], st);
}

pub fn draw_book(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let w = rect.width().min(rect.height()) * 0.38_f32;
    let h = rect.width().min(rect.height()) * 0.28_f32;
    let st = Stroke::new(1.5_f32, color);
    // Open book two pages
    painter.line_segment([Pos2::new(c.x, c.y - h * 0.8), Pos2::new(c.x, c.y + h)], st);
    painter.line_segment([Pos2::new(c.x, c.y - h * 0.8), Pos2::new(c.x - w, c.y - h)], st);
    painter.line_segment([Pos2::new(c.x - w, c.y - h), Pos2::new(c.x - w, c.y + h * 0.78)], st);
    painter.line_segment([Pos2::new(c.x - w, c.y + h * 0.78), Pos2::new(c.x, c.y + h)], st);
    painter.line_segment([Pos2::new(c.x, c.y - h * 0.8), Pos2::new(c.x + w, c.y - h)], st);
    painter.line_segment([Pos2::new(c.x + w, c.y - h), Pos2::new(c.x + w, c.y + h * 0.78)], st);
    painter.line_segment([Pos2::new(c.x + w, c.y + h * 0.78), Pos2::new(c.x, c.y + h)], st);
}

pub fn draw_sidebar_panel(painter: &Painter, rect: Rect, color: Color32, active: bool) {
    let outer = Rect::from_center_size(
        rect.center(),
        Vec2::new(rect.width() * 0.58_f32, rect.height() * 0.48_f32),
    );
    let st = Stroke::new(1.5_f32, color);
    painter.rect_stroke(outer, CornerRadius::same(2), st, StrokeKind::Inside);
    let split_x = outer.right() - outer.width() * 0.34_f32;
    if active {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(split_x, outer.top()), outer.max),
            CornerRadius::same(1),
            color,
        );
    } else {
        painter.line_segment(
            [Pos2::new(split_x, outer.top()), Pos2::new(split_x, outer.bottom())],
            st,
        );
    }
}

pub fn icon_button(
    ui: &mut Ui,
    size: Vec2,
    enabled: bool,
    tooltip: &str,
    draw_fn: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let pal = crate::theme::palette(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hovered, 0.12_f32);
    let active = enabled && resp.is_pointer_button_down_on();
    let bg = if active {
        pal.accent
    } else {
        crate::theme::blend_color(pal.surface_2, pal.surface_3, h_t)
    };
    let border = if active {
        pal.accent
    } else {
        crate::theme::blend_color(pal.border, pal.border_strong, h_t)
    };
    let fg = if !enabled {
        pal.muted_dim
    } else if active {
        pal.accent_fg
    } else {
        pal.text
    };

    ui.painter().rect(rect, CornerRadius::same(4), bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    draw_fn(ui.painter(), rect, fg);
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}
