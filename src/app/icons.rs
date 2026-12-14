//! Line icons, drawn in a 24 × 24 grid.

use std::f32::consts::PI;

use eframe::egui::{
    Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, epaint::EllipseShape,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Computer,
    Server,
    Database,
    Globe,
    Tunnel,
    Back,
    Down,
}

pub fn paint(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let scale = size / 24.0;
    let stroke = Stroke::new(1.6 * scale, color);
    let at = |x: f32, y: f32| center + Vec2::new(x - 12.0, y - 12.0) * scale;
    let lines = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(x, y)).collect();
        painter.add(Shape::line(points, stroke));
    };
    let frame = |x0, y0, x1, y1| {
        let area = Rect::from_min_max(at(x0, y0), at(x1, y1));
        painter.rect_stroke(area, 2.0 * scale, stroke, StrokeKind::Middle);
    };
    let ellipse = |x, y, rx, ry| {
        let radius = Vec2::new(rx, ry) * scale;
        painter.add(EllipseShape::stroke(at(x, y), radius, stroke));
    };
    let dot = |x, y| {
        painter.circle_filled(at(x, y), 1.2 * scale, color);
    };

    match icon {
        Icon::Computer => {
            frame(3.0, 4.0, 21.0, 16.0);
            lines(&[(12.0, 16.0), (12.0, 20.0)]);
            lines(&[(8.0, 20.0), (16.0, 20.0)]);
        }
        Icon::Server => {
            frame(4.0, 4.0, 20.0, 11.0);
            frame(4.0, 13.0, 20.0, 20.0);
            dot(8.0, 7.5);
            dot(8.0, 16.5);
        }
        Icon::Database => {
            ellipse(12.0, 6.0, 7.0, 3.0);
            lines(&[(5.0, 6.0), (5.0, 18.0)]);
            lines(&[(19.0, 6.0), (19.0, 18.0)]);
            lines(&arc((12.0, 12.0), 7.0, -3.0));
            lines(&arc((12.0, 18.0), 7.0, -3.0));
        }
        Icon::Globe => {
            ellipse(12.0, 12.0, 9.0, 9.0);
            ellipse(12.0, 12.0, 4.0, 9.0);
            lines(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Tunnel => {
            for radius in [9.0, 4.0] {
                let mut points = vec![(12.0 - radius, 19.0)];
                points.extend(arc((12.0, 13.0), radius, radius));
                points.push((12.0 + radius, 19.0));
                lines(&points);
            }
        }
        Icon::Back => {
            lines(&[(20.0, 12.0), (4.0, 12.0)]);
            lines(&[(11.0, 5.0), (4.0, 12.0), (11.0, 19.0)]);
        }
        Icon::Down => lines(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]),
    }
}

/// The upper half of an ellipse, or the lower one when `height` is negative.
fn arc((x, y): (f32, f32), width: f32, height: f32) -> Vec<(f32, f32)> {
    (0..=16)
        .map(|step| PI * step as f32 / 16.0)
        .map(|angle| (x - width * angle.cos(), y - height * angle.sin()))
        .collect()
}
