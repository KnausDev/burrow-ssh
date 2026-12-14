//! The first page: all tunnels with their switches.

use std::mem;

use eframe::egui::{
    Align, Align2, Color32, Frame, Id, Key, Label, Layout, Pos2, Rect, RichText, Role, ScrollArea,
    Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo,
};
use ssh_tunnel_manager::{config::Tunnel, manager::Manager, ssh_config::Host, supervisor::Status};

use super::{
    Action,
    icons::{self, Icon},
    route, theme,
};

const ROW: f32 = 60.0;

#[derive(Default)]
pub struct List {
    query: String,
    selected: Option<String>,
    wants_focus: bool,
}

/// Is the switch on? A failed tunnel counts as off, so a click tries again.
pub fn is_active(status: &Status) -> bool {
    !matches!(status, Status::Off | Status::Failed(_))
}

fn color(status: &Status) -> Color32 {
    match status {
        Status::Off => theme::GRAY,
        Status::On { warning: None } => theme::GREEN,
        Status::Connecting | Status::Reconnecting { .. } | Status::On { warning: Some(_) } => {
            theme::YELLOW
        }
        Status::Failed(_) => theme::RED,
    }
}

fn describe(status: &Status) -> String {
    match status {
        Status::Off => "Off".to_owned(),
        Status::Connecting => "Connecting".to_owned(),
        Status::On { warning: None } => "On".to_owned(),
        Status::On {
            warning: Some(reason),
        } => format!("On, destination: {reason}"),
        Status::Reconnecting { reason, .. } => format!("{reason}, retrying"),
        Status::Failed(reason) => reason.to_string(),
    }
}

fn search_id() -> Id {
    Id::unique("search tunnels")
}

impl List {
    pub fn focus_search(&mut self) {
        self.wants_focus = true;
    }

    pub fn select(&mut self, name: String) {
        self.query.clear();
        self.selected = Some(name);
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        manager: &Manager,
        hosts: &[Host],
        error: Option<&str>,
    ) -> Option<Action> {
        let areas = theme::divide(ui);
        self.search(ui, areas.header, manager);

        let query = self.query.trim().to_lowercase();
        let found: Vec<&Tunnel> = manager
            .tunnels()
            .iter()
            .filter(|tunnel| tunnel.name.to_lowercase().contains(&query))
            .collect();
        let (selected, moved) = self.move_selection(ui, &found);

        let mut action = None;
        ui.scope_builder(UiBuilder::new().max_rect(areas.left), |ui| {
            if found.is_empty() {
                let text = if manager.tunnels().is_empty() {
                    "No tunnels yet. Use Add tunnel below."
                } else {
                    "No tunnel with that name."
                };
                let start = areas.left.min + Vec2::new(14.0, 28.0);
                let width = areas.left.width() - 28.0;
                theme::line(
                    ui.painter(),
                    start,
                    width,
                    text,
                    theme::regular(14.0),
                    theme::QUIET,
                );
            }
            ScrollArea::vertical().id_salt("tunnels").show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (index, tunnel) in found.iter().enumerate() {
                    let status = manager.status(&tunnel.name);
                    let is_selected = Some(index) == selected;
                    if self.row(ui, tunnel, status, is_selected, is_selected && moved) {
                        action = Some(Action::Toggle(tunnel.name.clone()));
                    }
                }
            });
        });

        let selected = selected.and_then(|index| found.get(index).copied());
        theme::card(ui, areas.right);
        if let Some(tunnel) = selected {
            let inner = areas.right.shrink2(Vec2::new(18.0, 16.0));
            ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                details(ui, tunnel, manager.status(&tunnel.name), hosts);
            });
        }

        // Enter in the search box switches the selected tunnel. Enter on a
        // focused row or button belongs to that one.
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        if enter && action.is_none() && search_has_focus(ui) {
            action = selected.map(|tunnel| Action::Toggle(tunnel.name.clone()));
        }
        footer(ui, areas.footer, selected, error).or(action)
    }

    fn search(&mut self, ui: &mut Ui, area: Rect, manager: &Manager) {
        let middle = area.center().y;
        let icon = Pos2::new(area.left() + 30.0, middle);
        icons::paint(ui.painter(), icon, 20.0, Icon::Tunnel, theme::TEXT);

        let tunnels = manager.tunnels();
        let on = tunnels
            .iter()
            .filter(|tunnel| matches!(manager.status(&tunnel.name), Status::On { .. }))
            .count();
        let summary = ui.painter().text(
            Pos2::new(area.right() - 20.0, middle),
            Align2::RIGHT_CENTER,
            format!("{on} of {} on", tunnels.len()),
            theme::regular(13.0),
            theme::QUIET,
        );

        let input = Rect::from_min_max(
            Pos2::new(area.left() + 54.0, middle - 18.0),
            Pos2::new(summary.left() - 12.0, middle + 18.0),
        );
        let response = ui.put(
            input,
            TextEdit::singleline(&mut self.query)
                .id(search_id())
                .font(theme::regular(15.0))
                .hint_text(RichText::new("Search tunnels...").color(theme::HINT))
                .align(Align2::LEFT_CENTER)
                .frame(Frame::NONE),
        );
        if mem::take(&mut self.wants_focus) {
            response.request_focus();
        }
    }

    /// The selected row among `found`, and whether the arrow keys changed it.
    fn move_selection(&mut self, ui: &Ui, found: &[&Tunnel]) -> (Option<usize>, bool) {
        let Some(last) = found.len().checked_sub(1) else {
            return (None, false);
        };
        let current = self
            .selected
            .as_ref()
            .and_then(|name| found.iter().position(|tunnel| &tunnel.name == name))
            .unwrap_or(0);
        let next = ui.input(|i| {
            if i.key_pressed(Key::ArrowUp) {
                current.saturating_sub(1)
            } else if i.key_pressed(Key::ArrowDown) {
                (current + 1).min(last)
            } else {
                current
            }
        });
        if next != current {
            self.selected = Some(found[next].name.clone());
        }
        (Some(next), next != current)
    }

    /// Returns whether the row was clicked.
    fn row(
        &mut self,
        ui: &mut Ui,
        tunnel: &Tunnel,
        status: &Status,
        selected: bool,
        scroll_here: bool,
    ) -> bool {
        let size = Vec2::new(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(Role::Switch, true, is_active(status), &tunnel.name)
        });
        if scroll_here {
            response.scroll_to_me(None);
        }
        // Only real movement selects, or a resting mouse would fight the keys.
        let mouse_moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        if (response.hovered() && mouse_moved) || response.gained_focus() || response.clicked() {
            self.selected = Some(tunnel.name.clone());
        }

        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 5.0, theme::white(26));
        }
        let y = rect.center().y;
        let dot = Pos2::new(rect.left() + 19.0, y);
        if matches!(status, Status::Off) {
            painter.circle_stroke(dot, 4.0, Stroke::new(2.0, color(status)));
        } else {
            painter.circle_filled(dot, 5.0, color(status));
        }
        let x = rect.left() + 38.0;
        let width = rect.right() - 68.0 - x;
        let name = Pos2::new(x, y - 10.0);
        let state = Pos2::new(x, y + 11.0);
        theme::line(
            painter,
            name,
            width,
            &tunnel.name,
            theme::regular(15.0),
            theme::TEXT,
        );
        let text = format!("localhost:{}  ·  {}", tunnel.local_port, describe(status));
        theme::line(
            painter,
            state,
            width,
            &text,
            theme::regular(13.0),
            theme::QUIET,
        );
        theme::switch(
            painter,
            Pos2::new(rect.right() - 34.0, y),
            is_active(status),
        );
        theme::focus_ring(ui, &response);
        response.clicked()
    }
}

fn search_has_focus(ui: &Ui) -> bool {
    // Enter makes a single-line input give up the focus in the same frame.
    ui.memory(|m| m.has_focus(search_id()) || m.had_focus_last_frame(search_id()))
}

fn details(ui: &mut Ui, tunnel: &Tunnel, status: &Status, hosts: &[Host]) {
    let name = RichText::new(&tunnel.name).font(theme::bold(18.0));
    ui.add(Label::new(name).truncate());
    ui.label(
        RichText::new(describe(status))
            .font(theme::regular(13.0))
            .color(color(status)),
    );
    ui.add_space(12.0);
    let is_on = matches!(status, Status::On { .. });
    route::show_tunnel(ui, tunnel, hosts, color(status), is_on);
}

fn footer(
    ui: &mut Ui,
    area: Rect,
    selected: Option<&Tunnel>,
    error: Option<&str>,
) -> Option<Action> {
    let mut action = None;
    let layout = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(area).layout(layout), |ui| {
        if theme::command(ui, "Add tunnel").clicked() {
            action = Some(Action::OpenForm(None));
        }
        if let Some(tunnel) = selected {
            if theme::command(ui, "Edit").clicked() {
                action = Some(Action::OpenForm(Some(tunnel.name.clone())));
            }
            if theme::command(ui, "Stop all").clicked() {
                action = Some(Action::StopAll);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::command(ui, "Settings").clicked() {
                action = Some(Action::OpenSettings);
            }
            if let Some(error) = error {
                let text = RichText::new(error)
                    .font(theme::regular(13.0))
                    .color(theme::RED);
                ui.add(Label::new(text).truncate());
            }
        });
    });
    action
}
