use std::path::Path;

use eframe::egui::{Pos2, RichText, Role, Sense, Ui, UiBuilder, Vec2, WidgetInfo};

use ssh_tunnel_manager::folders;

use super::{Action, form::header, theme};

pub fn show(ui: &mut Ui, dir: &Path, autostart: bool, error: Option<&str>) -> Option<Action> {
    let areas = theme::divide(ui);
    let mut action = header(ui, areas.header, "Settings").then_some(Action::Back);

    let body = areas.body.shrink2(Vec2::new(12.0, 10.0));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        if switch_row(ui, "Start with Windows", autostart) {
            action = Some(Action::SetAutostart(!autostart));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if theme::bordered(ui, "Open configuration folder").clicked() {
                action = Some(Action::OpenFolder(dir.to_owned()));
            }
            if theme::bordered(ui, "Open log folder").clicked() {
                action = Some(Action::OpenFolder(folders::log(dir)));
            }
            if theme::bordered(ui, "Quit and close all tunnels").clicked() {
                action = Some(Action::Quit);
            }
        });
        if let Some(error) = error {
            let text = RichText::new(error).font(theme::regular(13.0));
            ui.label(text.color(theme::RED));
        }
    });
    action
}

/// Returns whether the row was clicked.
fn switch_row(ui: &mut Ui, text: &str, on: bool) -> bool {
    let size = Vec2::new(ui.available_width(), 48.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, on, text));
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 5.0, theme::white(14));
    }
    let y = rect.center().y;
    let start = Pos2::new(rect.left() + 14.0, y);
    let width = rect.width() - 80.0;
    theme::line(
        painter,
        start,
        width,
        text,
        theme::regular(15.0),
        theme::TEXT,
    );
    theme::switch(painter, Pos2::new(rect.right() - 34.0, y), on);
    theme::focus_ring(ui, &response);
    response.clicked()
}
