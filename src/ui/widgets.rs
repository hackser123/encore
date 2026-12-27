//! The controls, drawn to match the look of the app.

use super::theme::*;
use egui::*;

pub fn text(ui: &mut Ui, s: impl Into<String>, font: FontId, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(s).font(font).color(color)).wrap())
}

pub fn label(ui: &mut Ui, s: &str) {
    text(ui, s, f(13.0), soft());
    ui.add_space(6.0);
}

/// The heading above a card.
pub fn section(ui: &mut Ui, s: &str) {
    ui.add_space(20.0);
    indent(ui, |ui| {
        text(ui, s, fb(13.0), soft());
    });
    ui.add_space(9.0);
}

/// The explanation under a card.
pub fn hint(ui: &mut Ui, s: &str) {
    ui.add_space(9.0);
    indent(ui, |ui| {
        text(ui, s, f(12.5), soft());
    });
}

fn indent(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_space(10.0);
        ui.vertical(add);
    });
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(panel(20))
        .stroke(Stroke::new(1.0_f32, glass(30)))
        .corner_radius(16)
        .inner_margin(Margin::symmetric(19, 17))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, glass(24)));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Orange text on glass.
    Accent,
    Plain,
    Danger,
}

pub fn button(ui: &mut Ui, s: &str, kind: Kind) -> Response {
    let color = match kind {
        Kind::Accent => accent_text(),
        Kind::Plain => ink(),
        Kind::Danger => danger(),
    };
    let g = ui.painter().layout_no_wrap(s.into(), fb(13.0), color);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 36.0), Sense::click());
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    let a = if resp.is_pointer_button_down_on() { 22.0 } else { 28.0 + 16.0 * t };
    ui.painter().rect_filled(r, 18.0, glass(a as u8));
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, s));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// The big Start / Stop button.
pub fn start_button(ui: &mut Ui, r: Rect, labels: (&str, &str), running: bool) -> Response {
    let resp = ui.interact(r, ui.id().with("start"), Sense::click());
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    let (label, fill, ink) =
        if running { (labels.1, Color32::from_rgb(0xE9, 0x6F, 0x5B), Color32::from_rgb(0x36, 0x12, 0x0C)) } else { (labels.0, accent(), on_accent()) };
    let fill = if resp.is_pointer_button_down_on() { fill.gamma_multiply(0.85) } else { fill.lerp_to_gamma(Color32::WHITE, 0.14 * t) };
    ui.painter().rect_filled(r, 14.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, fb(13.5), ink);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(vec2(29.0, 30.0), sense);
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, 8.0, glass(28));
    }
    let c = if enabled { soft() } else { dim().gamma_multiply(0.45) };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, fi(13.0), c);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tip));
    if enabled { resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(54.0, 32.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let off = glass(30);
    ui.painter().rect_filled(r, 16.0, off);
    ui.painter().rect_filled(r, 16.0, accent().gamma_multiply(t));
    let x = egui::lerp(r.left() + 16.0..=r.right() - 16.0, t);
    ui.painter().circle_filled(pos2(x, r.center().y), 12.5, Color32::WHITE);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, ""));
    let c = resp.clicked();
    resp.on_hover_cursor(CursorIcon::PointingHand);
    c
}

pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let gs: Vec<_> = options.iter().map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), f(13.0), ink())).collect();
    let widths: Vec<f32> = gs.iter().map(|g| (g.size().x + 28.0).max(74.0)).collect();
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), 36.0), Sense::hover());
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    ui.painter().rect_filled(r, 18.0, glass(20));
    let mut x = r.left();
    let mut changed = false;
    let mut chosen = None;
    let cells: Vec<Rect> = widths
        .iter()
        .map(|w| {
            let c = Rect::from_min_size(pos2(x, r.top()), vec2(*w, r.height()));
            x += w;
            c
        })
        .collect();
    for (i, (v, s)) in options.iter().enumerate() {
        let resp = ui.interact(cells[i], id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, *value == *v, *s));
        if resp.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        if *value == *v {
            chosen = Some(cells[i]);
        }
    }
    if let Some(c) = chosen {
        let left = ui.ctx().animate_value_with_time(id.with("x"), c.left() - r.left(), 0.14) + r.left();
        ui.painter().rect_filled(Rect::from_min_size(pos2(left, c.top()), c.size()), 18.0, glass(56));
    }
    for (i, g) in gs.into_iter().enumerate() {
        ui.painter().galley(cells[i].center() - g.size() / 2.0, g, ink());
    }
    changed
}

/// Minus, a value that can be typed over, plus. Holding a button speeds up.
pub fn stepper(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, step: u32, show: impl Fn(u32) -> String) -> bool {
    let before = *value;
    let (r, _) = ui.allocate_exact_size(vec2(160.0, 36.0), Sense::hover());
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    ui.painter().rect_filled(r, 11.0, glass(20));
    let (lo, hi) = (*range.start(), *range.end());
    let left = Rect::from_min_size(r.min, vec2(38.0, 36.0));
    let right = Rect::from_min_size(pos2(r.right() - 38.0, r.top()), vec2(38.0, 36.0));
    let mid = Rect::from_min_max(left.right_top(), right.left_bottom());
    for (rect, plus) in [(left, false), (right, true)] {
        let resp = ui.interact(rect, id.with(plus), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, if plus { "More" } else { "Less" }));
        if resp.hovered() {
            ui.painter().rect_filled(rect.shrink(3.0), 8.0, glass(24));
        }
        let held = id.with("held");
        let mut n = resp.clicked() as u32;
        if resp.is_pointer_button_down_on() {
            let now = ui.input(|i| i.time);
            let (start, last) = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(held, || (now, now)));
            if now - start > 0.4 && now - last > 0.05 {
                n = if now - start > 2.0 { 10 } else { 1 };
                ui.data_mut(|d| d.insert_temp(held, (start, now)));
            }
            ui.ctx().request_repaint();
        } else if resp.drag_stopped() || resp.clicked() || resp.hovered() {
            ui.data_mut(|d| d.remove::<(f64, f64)>(held));
        }
        if n > 0 {
            let d = step * n;
            // Snap to whole steps, so 1 goes to 10 and not to 11.
            *value = if plus { (*value / step * step).saturating_add(d) } else { value.div_ceil(step).saturating_mul(step).saturating_sub(d) };
            *value = (*value).clamp(lo, hi);
        }
        let c = rect.center();
        let s = Stroke::new(1.2_f32, soft());
        ui.painter().hline(c.x - 5.5..=c.x + 5.5, c.y, s);
        if plus {
            ui.painter().vline(c.x, c.y - 5.5..=c.y + 5.5, s);
        }
    }
    let edit = id.with("edit");
    let typing: Option<String> = ui.data(|d| d.get_temp(edit));
    if let Some(mut s) = typing {
        let te = TextEdit::singleline(&mut s).frame(false).font(fb(13.0)).horizontal_align(Align::Center).vertical_align(Align::Center);
        let resp = ui.new_child(UiBuilder::new().max_rect(mid)).add_sized(mid.size(), te);
        if resp.lost_focus() {
            if let Ok(v) = s.trim().parse::<u32>() {
                *value = v.clamp(lo, hi);
            }
            ui.data_mut(|d| d.remove::<String>(edit));
        } else {
            s.retain(|c| c.is_ascii_digit());
            if !resp.has_focus() {
                resp.request_focus();
            }
            ui.data_mut(|d| d.insert_temp(edit, s));
        }
    } else {
        let resp = ui.interact(mid, id.with("mid"), Sense::click()).on_hover_cursor(CursorIcon::Text);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, show(*value)));
        if resp.clicked() {
            ui.data_mut(|d| d.insert_temp(edit, value.to_string()));
        }
        ui.painter().text(mid.center(), Align2::CENTER_CENTER, show(*value), fb(13.0), ink());
    }
    *value != before
}

pub fn slider(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, width: f32) -> bool {
    let before = *value;
    let (r, resp) = ui.allocate_exact_size(vec2(width + 46.0, 36.0), Sense::hover());
    let track = Rect::from_min_size(r.min, vec2(width, 36.0));
    let resp = ui.interact(track, resp.id.with("s"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let (lo, hi) = (*range.start() as f32, *range.end() as f32);
    let (a, b) = (track.left() + 12.0, track.right() - 12.0);
    if let Some(p) = resp.interact_pointer_pos() {
        *value = remap_clamp(p.x, a..=b, lo..=hi).round() as u32;
    }
    let x = remap_clamp(*value as f32, lo..=hi, a..=b);
    let y = r.center().y;
    let bar = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0, y - 2.5), pos2(x1, y + 2.5));
    ui.painter().rect_filled(bar(track.left(), track.right()), 2.5, glass(34));
    ui.painter().rect_filled(bar(track.left(), x), 2.5, accent());
    ui.painter().circle_filled(pos2(x, y), 12.5, Color32::WHITE);
    ui.painter().text(pos2(track.right() + 14.0, y), Align2::LEFT_CENTER, value.to_string(), fb(13.0), ink());
    *value != before
}

/// A button that opens a list of things to do. Returns the one chosen.
pub fn menu(ui: &mut Ui, s: &str, items: &[(&str, &str)]) -> Option<usize> {
    let resp = button(ui, s, Kind::Accent);
    let mut chosen = None;
    Popup::menu(&resp).width(210.0).gap(5.0).show(|ui| chosen = menu_lines(ui, items));
    chosen
}

/// The same list on a right click.
pub fn right_click(resp: &Response, items: &[(&str, &str)]) -> Option<usize> {
    let mut chosen = None;
    resp.context_menu(|ui| chosen = menu_lines(ui, items));
    chosen
}

/// Lines with an empty name are dividers.
fn menu_lines(ui: &mut Ui, items: &[(&str, &str)]) -> Option<usize> {
    let mut chosen = None;
    ui.set_width(198.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    for (i, (ic, name)) in items.iter().enumerate() {
        if name.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(198.0, 9.0), Sense::hover());
            ui.painter().hline(r.x_range().shrink(8.0), r.center().y, Stroke::new(1.0_f32, glass(30)));
            continue;
        }
        let (r, o) = ui.allocate_exact_size(vec2(198.0, 30.0), Sense::click());
        o.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, *name));
        if o.hovered() {
            ui.painter().rect_filled(r, 8.0, glass(32));
        }
        ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::CENTER_CENTER, ic, fi(14.0), accent_text());
        ui.painter().text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, name, f(13.5), ink());
        if o.clicked() {
            chosen = Some(i);
            ui.close();
        }
    }
    chosen
}

/// A whole number that can be dragged or typed over; may be negative.
pub fn number(ui: &mut Ui, value: &mut i32) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(84.0, 36.0), Sense::hover());
    let mut ui = ui.new_child(UiBuilder::new().max_rect(r));
    let v = ui.visuals_mut();
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = 11.into();
        w.expansion = 0.0;
        w.bg_stroke = Stroke::NONE;
        w.weak_bg_fill = glass(24);
    }
    v.widgets.hovered.weak_bg_fill = glass(38);
    ui.add_sized(r.size(), DragValue::new(value).range(-20_000..=20_000)).changed()
}

pub fn dropdown<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, String)], width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(r, 11.0, glass(if resp.hovered() { 30 } else { 22 }));
    let now = options.iter().find(|(v, _)| v == value).map(|(_, s)| s.as_str()).unwrap_or("Choose");
    ui.painter().with_clip_rect(r.shrink2(vec2(30.0, 0.0)).translate(vec2(-18.0, 0.0))).text(
        pos2(r.left() + 14.0, r.center().y),
        Align2::LEFT_CENTER,
        now,
        f(13.5),
        ink(),
    );
    ui.painter().text(pos2(r.right() - 19.0, r.center().y), Align2::CENTER_CENTER, icon::DOWN, fi(9.5), soft());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, now));
    let mut changed = false;
    Popup::menu(&resp).width(width).gap(5.0).show(|ui| {
        ui.set_width(width - 12.0);
        for (v, s) in options {
            let (r, o) = ui.allocate_exact_size(vec2(ui.available_width(), 33.0), Sense::click());
            o.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, s.as_str()));
            if o.hovered() || v == value {
                ui.painter().rect_filled(r, 8.0, glass(if o.hovered() { 32 } else { 18 }));
            }
            ui.painter().text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, s, f(13.5), ink());
            if v == value {
                ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::CENTER_CENTER, icon::CHECK, fi(11.0), accent_text());
            }
            if o.clicked() {
                changed = v != value;
                *value = *v;
                ui.close();
            }
        }
    });
    changed
}

pub fn field(ui: &mut Ui, s: &mut String, width: f32) -> bool {
    text_box(ui, s, width, 60)
}

pub fn long_field(ui: &mut Ui, s: &mut String, width: f32) -> bool {
    text_box(ui, s, width, 2000)
}

fn text_box(ui: &mut Ui, s: &mut String, width: f32, limit: usize) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    ui.painter().rect_filled(r, 9.0, glass(22));
    let te = TextEdit::singleline(s).frame(false).font(f(13.5)).vertical_align(Align::Center).char_limit(limit);
    // In a child, so the text box does not move the row's own position.
    let inner = r.shrink2(vec2(12.0, 2.0));
    ui.new_child(UiBuilder::new().max_rect(inner)).add_sized(inner.size(), te).changed()
}

/// A button showing a key; press it, then press the new key.
pub fn key_button(ui: &mut Ui, name: &str, waiting: bool) -> Response {
    let s = if waiting { "Press a key" } else { name };
    let g = ui.painter().layout_no_wrap(s.into(), fb(13.0), if waiting { accent_text() } else { ink() });
    let (r, resp) = ui.allocate_exact_size(vec2((g.size().x + 30.0).max(76.0), 36.0), Sense::click());
    ui.painter().rect_filled(r, 11.0, glass(if resp.hovered() { 40 } else { 26 }));
    if waiting {
        ui.painter().rect_stroke(r, 11.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
    }
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, s));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Title and explanation on the left, a control on the right.
pub fn row(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        let w = ui.available_width();
        ui.allocate_ui_with_layout(vec2(w * 0.6, 38.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w * 0.6);
            if about.is_empty() {
                ui.add_space(9.0);
            }
            text(ui, title, f(13.5), ink());
            if !about.is_empty() {
                ui.add_space(2.0);
                text(ui, about, f(12.0), dim());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// Rows in a card, with a line between them.
pub fn gap(ui: &mut Ui) {
    ui.add_space(12.0);
    divider(ui);
    ui.add_space(12.0);
}

/// A swatch that opens a colour picker.
pub fn color(ui: &mut Ui, value: &mut [u8; 3]) -> bool {
    let before = *value;
    let hex = format!("#{:02X}{:02X}{:02X}", value[0], value[1], value[2]);
    let (r, resp) = ui.allocate_exact_size(vec2(116.0, 36.0), Sense::click());
    ui.painter().rect_filled(r, 11.0, glass(if resp.hovered() { 40 } else { 26 }));
    let s = Rect::from_center_size(r.left_center() + vec2(20.0, 0.0), vec2(22.0, 22.0));
    ui.painter().rect(s, 7.0, Color32::from_rgb(value[0], value[1], value[2]), Stroke::new(1.0_f32, glass(90)), StrokeKind::Inside);
    ui.painter().text(pos2(s.right() + 9.0, r.center().y), Align2::LEFT_CENTER, &hex, fb(13.0), ink());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::ColorButton, true, hex.as_str()));
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    Popup::menu(&resp).gap(5.0).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().slider_width = 210.0;
        ui.spacing_mut().item_spacing.y = 5.0;
        // Kept as hue and saturation while open, or greys would forget their hue.
        let id = resp.id.with("hsv");
        let mut c: ecolor::Hsva = ui
            .data(|d| d.get_temp(id))
            .filter(|h: &ecolor::Hsva| h.to_srgb() == *value)
            .unwrap_or_else(|| ecolor::Hsva::from_srgb(*value));
        if color_picker::color_picker_hsva_2d(ui, &mut c, color_picker::Alpha::Opaque) {
            *value = c.to_srgb();
        }
        ui.data_mut(|d| d.insert_temp(id, c));
        // Typing or pasting a code works as well.
        let tid = resp.id.with("hex");
        let mut t: String = ui.data(|d| d.get_temp(tid)).unwrap_or_else(|| hex.clone());
        let te = ui.add(TextEdit::singleline(&mut t).desired_width(90.0).font(fb(13.0)).char_limit(7).background_color(glass(24)));
        if te.changed() {
            let h = t.trim().trim_start_matches('#');
            if let (6, Ok(n)) = (h.len(), u32::from_str_radix(h, 16)) {
                *value = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            }
        }
        if te.has_focus() {
            ui.data_mut(|d| d.insert_temp(tid, t));
        } else {
            ui.data_mut(|d| d.remove::<String>(tid));
        }
    });
    *value != before
}

/// A ready-made pair of colours.
pub fn preset(ui: &mut Ui, name: &str, back: [u8; 3], front: [u8; 3], on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(74.0, 62.0), Sense::click());
    let c = |v: [u8; 3]| Color32::from_rgb(v[0], v[1], v[2]);
    let tile = Rect::from_min_size(r.min, vec2(74.0, 40.0));
    let edge = if on { Stroke::new(2.0_f32, accent_text()) } else { Stroke::new(1.0_f32, glass(if resp.hovered() { 110 } else { 60 })) };
    ui.painter().rect(tile, 11.0, c(back), edge, StrokeKind::Inside);
    ui.painter().rect_filled(Rect::from_center_size(tile.center(), vec2(30.0, 12.0)), 6.0, c(front));
    ui.painter().text(pos2(r.center().x, r.bottom() - 8.0), Align2::CENTER_CENTER, name, f(12.0), soft());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, name));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
