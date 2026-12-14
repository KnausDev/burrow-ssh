//! The page that adds or changes one tunnel.

use std::mem;

use eframe::egui::{
    Align, Color32, Label, Layout, Popup, Pos2, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder,
    Vec2,
};
use ssh_tunnel_manager::{
    config::{Destination, Hop, Tunnel},
    ssh_config::Host,
};

use super::{
    Action,
    icons::{self, Icon},
    route::Route,
    theme,
};

const PORT_WIDTH: f32 = 100.0;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Fields {
    name: String,
    local_port: String,
    via: Vec<String>,
    host: String,
    port: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    Nothing,
    Discard,
    Delete,
}

pub struct Form {
    /// The tunnel being edited, by the name it had. `None` adds a new one.
    original: Option<String>,
    unchanged: Fields,
    fields: Fields,
    asking: Asking,
    error: Option<String>,
    wants_focus: bool,
}

pub struct Saved {
    pub original: Option<String>,
    pub tunnel: Tunnel,
}

impl Fields {
    fn of(tunnel: &Tunnel) -> Self {
        Self {
            name: tunnel.name.clone(),
            local_port: tunnel.local_port.to_string(),
            via: tunnel
                .via
                .iter()
                .map(|hop| hop.as_str().to_owned())
                .collect(),
            host: tunnel.to.host.clone(),
            port: tunnel.to.port.to_string(),
        }
    }

    /// Jump hosts without the rows that were left empty.
    fn hops(&self) -> impl Iterator<Item = &str> {
        self.via
            .iter()
            .map(|hop| hop.trim())
            .filter(|hop| !hop.is_empty())
    }

    /// The error is a sentence for the person filling in the form.
    fn parse(&self) -> Result<Tunnel, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Enter a name".to_owned());
        }
        let local_port = port(&self.local_port).ok_or("Enter a local port from 1 to 65535")?;
        let via = self
            .hops()
            .map(|hop| hop.parse::<Hop>().map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        if via.is_empty() {
            return Err("Add at least one jump host".to_owned());
        }
        let host = self.host.trim();
        if host.is_empty() {
            return Err("Enter a destination".to_owned());
        }
        let to_port = port(&self.port).ok_or("Enter a destination port from 1 to 65535")?;
        // Goes through the parser, which rejects characters ssh could misread.
        let to: Destination = format!("{host}:{to_port}")
            .parse()
            .map_err(|_| format!("\"{host}\" is not a valid destination"))?;
        Ok(Tunnel {
            name: name.to_owned(),
            local_port,
            via,
            to,
        })
    }
}

fn port(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|&port| port != 0)
}

impl Form {
    pub fn add() -> Self {
        Self::new(
            None,
            Fields {
                via: vec![String::new()],
                ..Fields::default()
            },
        )
    }

    pub fn edit(tunnel: &Tunnel) -> Self {
        Self::new(Some(tunnel.name.clone()), Fields::of(tunnel))
    }

    fn new(original: Option<String>, fields: Fields) -> Self {
        Self {
            original,
            unchanged: fields.clone(),
            fields,
            asking: Asking::Nothing,
            error: None,
            wants_focus: true,
        }
    }

    pub fn refuse(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn show(&mut self, ui: &mut Ui, hosts: &[Host], escape: bool) -> Option<Action> {
        // Escape first closes an open list of hosts.
        let escape = escape && !Popup::is_any_open(ui.ctx());
        let before = self.fields.clone();
        let areas = theme::divide(ui);
        let title = match self.original {
            Some(_) => "Edit tunnel",
            None => "Add tunnel",
        };
        let mut leave = header(ui, areas.header, title);

        let left = areas.left.shrink2(Vec2::new(12.0, 10.0));
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            ScrollArea::vertical()
                .id_salt("form")
                .show(ui, |ui| self.inputs(ui, hosts));
        });

        theme::card(ui, areas.right);
        let right = areas.right.shrink2(Vec2::new(18.0, 16.0));
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            ui.label(RichText::new("Route").font(theme::bold(18.0)));
            ui.add_space(12.0);
            let route = Route {
                local_port: &self.fields.local_port,
                via: self.fields.hops().collect(),
                host: &self.fields.host,
                port: &self.fields.port,
            };
            route.show(ui, hosts, theme::GRAY, true);
        });

        if self.fields != before {
            self.error = None;
            self.asking = Asking::Nothing;
        }
        if escape {
            // With a question open, Escape answers it with no.
            leave |= self.asking == Asking::Nothing;
            self.asking = Asking::Nothing;
        }
        self.footer(ui, areas.footer, leave)
    }

    fn inputs(&mut self, ui: &mut Ui, hosts: &[Host]) {
        let fields = &mut self.fields;
        let name = with_port(ui, ("Local port", &mut fields.local_port), |ui| {
            let label = theme::label(ui, "Name");
            let width = ui.available_width();
            theme::input(ui, &mut fields.name, width, "").labelled_by(label.id)
        });
        if mem::take(&mut self.wants_focus) {
            name.request_focus();
        }
        ui.add_space(8.0);

        theme::label(ui, "Jump hosts, in order");
        let mut removed = None;
        for (index, hop) in fields.via.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                // Right to left, so that the input takes what the buttons leave.
                let row = Vec2::new(ui.available_width(), 36.0);
                let layout = Layout::right_to_left(Align::Center);
                ui.allocate_ui_with_layout(row, layout, |ui| {
                    if theme::bordered(ui, "Remove").clicked() {
                        removed = Some(index);
                    }
                    if let Some(host) = pick_host(ui, hosts) {
                        hop.clone_from(&host.alias);
                    }
                    let width = ui.available_width();
                    theme::input(ui, hop, width, "SSH config host or user@host:port");
                });
            });
        }
        if let Some(index) = removed {
            fields.via.remove(index);
        }
        if theme::bordered(ui, "Add jump host").clicked() {
            fields.via.push(String::new());
        }
        ui.add_space(8.0);

        with_port(ui, ("Port", &mut fields.port), |ui| {
            let label = theme::label(ui, "Destination, as the last jump sees it");
            let row = Vec2::new(ui.available_width(), 36.0);
            let layout = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                // The address, because the last jump doesn't know our aliases.
                if let Some(host) = pick_host(ui, hosts) {
                    fields
                        .host
                        .clone_from(host.address.as_ref().unwrap_or(&host.alias));
                }
                let width = ui.available_width();
                theme::input(ui, &mut fields.host, width, "Known host or any address")
                    .labelled_by(label.id)
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui, area: Rect, mut leave: bool) -> Option<Action> {
        let mut action = None;
        let layout = Layout::right_to_left(Align::Center);
        ui.scope_builder(UiBuilder::new().max_rect(area).layout(layout), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (question, confirm) = match self.asking {
                Asking::Nothing => {
                    if theme::primary(ui, "Save").clicked() {
                        action = self.save();
                    }
                    leave |= theme::bordered(ui, "Cancel").clicked();
                    if self.original.is_some() && theme::command(ui, "Delete").clicked() {
                        self.asking = Asking::Delete;
                    }
                    if let Some(error) = &self.error {
                        message(ui, error, theme::RED);
                    }
                    return;
                }
                Asking::Discard => ("Discard your changes?", "Discard"),
                Asking::Delete => ("Delete this tunnel?", "Delete"),
            };
            if theme::primary(ui, confirm).clicked() {
                action = match (self.asking, &self.original) {
                    (Asking::Delete, Some(name)) => Some(Action::Delete(name.clone())),
                    _ => Some(Action::Back),
                };
            }
            if theme::bordered(ui, "Keep editing").clicked() {
                self.asking = Asking::Nothing;
            }
            message(ui, question, theme::TEXT);
        });
        if leave && action.is_none() {
            if self.fields == self.unchanged {
                return Some(Action::Back);
            }
            self.asking = Asking::Discard;
        }
        action
    }

    fn save(&mut self) -> Option<Action> {
        match self.fields.parse() {
            Ok(tunnel) => Some(Action::Save(Saved {
                original: self.original.clone(),
                tunnel,
            })),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }
}

fn message(ui: &mut Ui, text: &str, color: Color32) {
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        let text = RichText::new(text).font(theme::regular(13.0)).color(color);
        ui.add(Label::new(text).truncate());
    });
}

/// The arrow and title at the top of a page. Returns whether to go back.
pub fn header(ui: &mut Ui, area: Rect, title: &str) -> bool {
    let middle = area.center().y;
    let button = Rect::from_center_size(Pos2::new(area.left() + 32.0, middle), Vec2::splat(40.0));
    let response = ui
        .interact(button, ui.scope_id().with("back"), Sense::click())
        .on_hover_text("Back (Esc)");
    if response.hovered() {
        ui.painter().rect_filled(button, 4.0, theme::white(26));
    }
    theme::focus_ring(ui, &response);
    icons::paint(ui.painter(), button.center(), 20.0, Icon::Back, theme::TEXT);
    let start = Pos2::new(button.right() + 10.0, middle);
    let width = area.right() - start.x;
    theme::line(
        ui.painter(),
        start,
        width,
        title,
        theme::bold(16.0),
        theme::TEXT,
    );
    response.clicked()
}

/// A wide column with a port next to it.
fn with_port<R>(
    ui: &mut Ui,
    (text, port): (&str, &mut String),
    wide: impl FnOnce(&mut Ui) -> R,
) -> R {
    let width = ui.available_width() - PORT_WIDTH - 12.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let result = column(ui, width, wide);
        column(ui, PORT_WIDTH, |ui| {
            let label = theme::label(ui, text);
            theme::input(ui, port, PORT_WIDTH, "").labelled_by(label.id);
        });
        result
    })
    .inner
}

fn column<R>(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.set_width(width);
        content(ui)
    })
    .inner
}

/// A small button that offers the hosts from `~/.ssh/config`.
fn pick_host<'a>(ui: &mut Ui, hosts: &'a [Host]) -> Option<&'a Host> {
    let response = theme::bordered(ui, "  ").on_hover_text("Hosts from SSH config");
    let center = response.rect.center();
    icons::paint(ui.painter(), center, 18.0, Icon::Down, theme::TEXT);
    let mut picked = None;
    Popup::menu(&response).show(|ui| {
        ui.set_min_width(220.0);
        if hosts.is_empty() {
            theme::label(ui, "No hosts in SSH config");
        }
        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for host in hosts {
                let text = match &host.address {
                    Some(address) => format!("{}   {address}", host.alias),
                    None => host.alias.clone(),
                };
                if theme::command(ui, &text).clicked() {
                    picked = Some(host);
                }
            }
        });
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> Fields {
        Fields {
            name: " staging ".into(),
            local_port: "18080".into(),
            via: vec![
                "bastion".into(),
                " ".into(),
                "me@inner.example.com:2222".into(),
            ],
            host: "app.example.com".into(),
            port: "80".into(),
        }
    }

    #[test]
    fn trims_and_skips_empty_hosts() {
        let tunnel = fields().parse().unwrap();
        assert_eq!(tunnel.name, "staging");
        assert_eq!(tunnel.via.len(), 2);
        assert_eq!(tunnel.to.to_string(), "app.example.com:80");
    }

    #[test]
    fn explains_what_is_missing() {
        let error = |change: fn(&mut Fields)| {
            let mut fields = fields();
            change(&mut fields);
            fields.parse().unwrap_err()
        };
        assert_eq!(error(|f| f.name.clear()), "Enter a name");
        assert!(error(|f| f.local_port = "0".into()).contains("local port"));
        assert!(error(|f| f.via.clear()).contains("jump host"));
        assert!(error(|f| f.via[0] = "-oProxyCommand=x".into()).contains("not an SSH host"));
        assert!(error(|f| f.host = "a b".into()).contains("not a valid destination"));
        assert!(error(|f| f.port = "99999".into()).contains("destination port"));
    }
}
