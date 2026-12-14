use std::sync::Arc;

use anyhow::Context;
use ssh_tunnel_manager::{manager::Manager, supervisor::Status};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use super::{Request, Requests, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Light {
    Off,
    On,
    Waiting,
    Failed,
}

pub struct Tray {
    icon: TrayIcon,
    shown: (Light, String),
}

impl Tray {
    pub fn new(requests: &Requests) -> anyhow::Result<Self> {
        let open = MenuItem::new("Open", true, None);
        let stop = MenuItem::new("Stop all tunnels", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[&open, &stop, &PredefinedMenuItem::separator(), &quit])?;

        let commands = [
            (open.id().clone(), Request::Show),
            (stop.id().clone(), Request::StopAll),
            (quit.id().clone(), Request::Quit),
        ];
        let to_app = requests.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some((_, request)) = commands.iter().find(|(id, _)| *id == event.id) {
                to_app.send(*request);
            }
        })));
        let to_app = requests.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                to_app.send(Request::Toggle);
            }
        }));

        let shown = (Light::Off, "SSH Tunnel Manager".to_owned());
        let icon = TrayIconBuilder::new()
            .with_icon(draw(shown.0)?)
            .with_tooltip(&shown.1)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .context("can't add the tray icon")?;
        Ok(Self { icon, shown })
    }

    pub fn show_state(&mut self, manager: &Manager) {
        let (mut on, mut waiting, mut failed) = (0, 0, 0);
        for tunnel in manager.tunnels() {
            match manager.status(&tunnel.name) {
                Status::Off => {}
                Status::On { .. } => on += 1,
                Status::Connecting | Status::Reconnecting { .. } => waiting += 1,
                Status::Failed(_) => failed += 1,
            }
        }
        let light = match (on, waiting, failed) {
            (_, _, 1..) => Light::Failed,
            (_, 1.., _) => Light::Waiting,
            (1.., _, _) => Light::On,
            _ => Light::Off,
        };
        let text = format!("SSH tunnels: {on} of {} on", manager.tunnels().len());
        let state = (light, text);
        if state == self.shown {
            return;
        }
        if let Err(e) = self.update(&state) {
            tracing::warn!("can't update the tray icon: {e:#}");
        }
        self.shown = state;
    }

    fn update(&self, (light, text): &(Light, String)) -> anyhow::Result<()> {
        self.icon.set_icon(Some(draw(*light)?))?;
        self.icon.set_tooltip(Some(text))?;
        Ok(())
    }
}

const SIZE: u32 = 32;
/// Samples along each side of a pixel, for smooth edges.
const SAMPLES: u32 = 4;

/// Two arches like a tunnel mouth, with a light in the corner unless all is off.
fn draw(light: Light) -> anyhow::Result<Icon> {
    let light = match light {
        Light::Off => None,
        Light::On => Some(theme::GREEN),
        Light::Waiting => Some(theme::YELLOW),
        Light::Failed => Some(theme::RED),
    };
    let color_at = |point| {
        let from_light = distance(point, (24.5, 24.5));
        match light {
            Some(color) if from_light < 7.0 => Some(color),
            // A gap keeps the light apart from the arches.
            Some(_) if from_light < 9.0 => None,
            _ => on_arch(point).then_some(theme::TEXT),
        }
    };

    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum = [0_u32; 3];
            let mut covered = 0;
            for sample in 0..SAMPLES * SAMPLES {
                let at =
                    |pixel: u32, step: u32| pixel as f32 + (step as f32 + 0.5) / SAMPLES as f32;
                let point = (at(x, sample % SAMPLES), at(y, sample / SAMPLES));
                if let Some(color) = color_at(point) {
                    covered += 1;
                    for (sum, part) in sum.iter_mut().zip(color.to_array()) {
                        *sum += u32::from(part);
                    }
                }
            }
            pixels.extend(sum.map(|sum| (sum / covered.max(1)) as u8));
            pixels.push((covered * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    Ok(Icon::from_rgba(pixels, SIZE, SIZE)?)
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn on_arch((x, y): (f32, f32)) -> bool {
    const TOP: f32 = 16.0;
    // Above TOP an arch is a half circle, below it are straight walls.
    let from_middle = if y < TOP {
        distance((x, y), (16.0, TOP))
    } else {
        (x - 16.0).abs()
    };
    y < 28.0 && ((11.0..14.0).contains(&from_middle) || (4.0..7.0).contains(&from_middle))
}
