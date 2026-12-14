//! Draws the chain from this computer to the destination.

use eframe::egui::{Color32, Pos2, Rect, ScrollArea, Sense, Shape, Stroke, Ui, Vec2};
use ssh_tunnel_manager::route::{Kind, Stop};

use super::{
    icons::{self, Icon},
    theme,
};

const TILE: f32 = 38.0;
const LINK: f32 = 28.0;

/// `solid` links mean that the connection exists.
pub fn show(ui: &mut Ui, stops: &[Stop], color: Color32, solid: bool) {
    ScrollArea::vertical().id_salt("route").show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for stop in stops {
            if let Some(kind) = stop.link {
                link(ui, kind, color, solid);
            }
            show_stop(ui, stop);
        }
    });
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
    let icon = match stop.kind {
        Kind::Computer => Icon::Computer,
        Kind::Server => Icon::Server,
        Kind::Web => Icon::Globe,
        Kind::Database => Icon::Database,
    };
    icons::paint(painter, tile.center(), 20.0, icon, theme::TEXT);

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
