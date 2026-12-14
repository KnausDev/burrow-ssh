//! The chain from this computer to the destination.

use eframe::egui::{Color32, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, Ui, Vec2};
use ssh_tunnel_manager::{
    config::{Hop, Tunnel},
    ssh_config::Host,
};

use super::{
    icons::{self, Icon},
    theme,
};

const TILE: f32 = 38.0;
const LINK: f32 = 28.0;

struct Stop {
    label: String,
    address: String,
    icon: Icon,
}

/// Where a tunnel leads. Plain text, so that a half-filled form has one too.
pub struct Route<'a> {
    pub local_port: &'a str,
    pub via: Vec<&'a str>,
    pub host: &'a str,
    pub port: &'a str,
}

pub fn show_tunnel(ui: &mut Ui, tunnel: &Tunnel, hosts: &[Host], color: Color32, solid: bool) {
    let route = Route {
        local_port: &tunnel.local_port.to_string(),
        via: tunnel.via.iter().map(Hop::as_str).collect(),
        host: &tunnel.to.host,
        port: &tunnel.to.port.to_string(),
    };
    route.show(ui, hosts, color, solid);
}

impl Route<'_> {
    fn stops(&self, hosts: &[Host]) -> Vec<Stop> {
        let mut stops = vec![Stop {
            label: "My PC".to_owned(),
            address: match self.local_port {
                "" => "localhost".to_owned(),
                port => format!("localhost:{port}"),
            },
            icon: Icon::Computer,
        }];
        stops.extend(self.via.iter().map(|&hop| {
            let known = hosts.iter().find(|host| host.alias == hop);
            let (label, address) = match known.and_then(|host| host.address.as_deref()) {
                Some(address) => (hop, address),
                None => ("Jump host", hop),
            };
            Stop {
                label: label.to_owned(),
                address: address.to_owned(),
                icon: Icon::Server,
            }
        }));
        let known = hosts
            .iter()
            .find(|host| host.alias == self.host || host.address.as_deref() == Some(self.host));
        let host = known
            .and_then(|host| host.address.as_deref())
            .unwrap_or(self.host);
        stops.push(Stop {
            label: known.map_or("Destination", |host| &host.alias).to_owned(),
            address: match (host, self.port) {
                ("", "") => "Not set".to_owned(),
                (host, port) => format!("{host}:{port}"),
            },
            icon: match self.port {
                "80" | "443" | "3000" | "8000" | "8080" | "8443" => Icon::Globe,
                "3306" | "5432" | "6379" | "27017" => Icon::Database,
                _ => Icon::Server,
            },
        });
        stops
    }

    /// `solid` links mean that the connection exists.
    pub fn show(&self, ui: &mut Ui, hosts: &[Host], color: Color32, solid: bool) {
        let stops = self.stops(hosts);
        let last = stops.len() - 1;
        ScrollArea::vertical().id_salt("route").show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (index, stop) in stops.iter().enumerate() {
                if index > 0 {
                    // After jump hosts the last part is not inside SSH: the
                    // last of them opens it.
                    let is_forward = index == last && !self.via.is_empty();
                    let kind = if is_forward { "forward" } else { "SSH" };
                    link(ui, kind, color, solid);
                }
                show_stop(ui, stop);
            }
        });
    }
}

fn link(ui: &mut Ui, kind: &str, color: Color32, solid: bool) {
    let size = Vec2::new(ui.available_width(), LINK);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let x = rect.left() + TILE / 2.0;
    let ends = [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())];
    let stroke = Stroke::new(2.0, color);
    let painter = ui.painter();
    if solid {
        painter.line_segment(ends, stroke);
    } else {
        painter.extend(Shape::dashed_line(&ends, stroke, 4.0, 4.0));
    }
    let start = Pos2::new(rect.left() + TILE + 12.0, rect.center().y);
    let width = rect.right() - start.x;
    theme::line(
        painter,
        start,
        width,
        kind,
        theme::regular(13.0),
        theme::QUIET,
    );
}

fn show_stop(ui: &mut Ui, stop: &Stop) {
    let size = Vec2::new(ui.available_width(), TILE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let tile = Rect::from_min_size(rect.min, Vec2::splat(TILE));
    let painter = ui.painter();
    painter.rect_filled(tile, 6.0, theme::white(26));
    icons::paint(painter, tile.center(), 20.0, stop.icon, theme::TEXT);

    let x = tile.right() + 12.0;
    let width = rect.right() - x;
    let label = Pos2::new(x, rect.top() + 10.0);
    let address = Pos2::new(x, rect.bottom() - 9.0);
    theme::line(
        painter,
        label,
        width,
        &stop.label,
        theme::regular(14.0),
        theme::TEXT,
    );
    theme::line(
        painter,
        address,
        width,
        &stop.address,
        theme::mono(13.0),
        theme::QUIET,
    );
    response.on_hover_text(&stop.address);
}
