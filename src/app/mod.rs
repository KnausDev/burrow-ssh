//! The window that opens from the tray icon.

mod form;
mod icons;
mod list;
mod route;
mod settings;
mod theme;
mod tray;

use std::{
    env, fs, io,
    path::PathBuf,
    process,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow};
use eframe::egui::{self, Key, Pos2, Vec2, ViewportBuilder, ViewportCommand};
use ssh_tunnel_manager::{
    folders,
    manager::{Change, Manager},
    remote::{Command, Server, Snapshot},
    ssh_config::{self, Host},
    supervisor::{Paths, Status},
};

use self::{form::Form, list::List, tray::Tray};
use crate::system::{self, Point, instance::Instance, notification};

const SIZE: Vec2 = Vec2::new(780.0, 520.0);
/// Distance from the taskbar, the Dock and the edge of the screen.
const MARGIN: f32 = 12.0;
const OUT_OF_SIGHT: Pos2 = Pos2::new(-20_000.0, -20_000.0);
/// How long to undo that eframe shows the window at the start.
const STARTING_FRAMES: u64 = 3;

/// Requests that come from outside the window.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    /// Open the window, or close it.
    Toggle,
    ToggleAtPointer,
    Show,
    Switch {
        name: String,
        on: bool,
    },
    StopAll,
    Quit,
}

/// Sends a request and makes sure that the app wakes up to read it.
#[derive(Clone)]
struct Requests {
    sender: Sender<Request>,
    ctx: egui::Context,
}

impl Requests {
    fn send(&self, request: Request) {
        // Fails only while the app is shutting down.
        let _ = self.sender.send(request);
        self.ctx.request_repaint();
    }
}

enum Page {
    List,
    Form(Box<Form>),
    Settings,
}

/// What a page wants done. Pages only read the manager.
enum Action {
    Toggle(String),
    StopAll,
    /// Edit the tunnel with this name, or add a new one.
    OpenForm(Option<String>),
    Save(form::Saved),
    Delete(String),
    OpenSettings,
    OpenFolder(PathBuf),
    SetAutostart(bool),
    Quit,
    Back,
    Hide,
}

struct App {
    dir: PathBuf,
    manager: Manager,
    hosts: Vec<Host>,
    page: Page,
    list: List,
    /// A problem that belongs to no tunnel.
    error: Option<String>,
    autostart: bool,
    tray: Tray,
    /// Missing only if the pipe could not be created.
    remote: Option<Server>,
    requests: Requests,
    inbox: Receiver<Request>,
    visible: bool,
    /// The window has had the focus since it was shown.
    had_focus: bool,
    hidden_at: Option<Instant>,
    quitting: bool,
}

pub fn run(dir: PathBuf, instance: Instance, hidden: bool) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("SSH Tunnel Manager")
            .with_inner_size(SIZE)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_always_on_top()
            // eframe always shows the window once, after its first frame. That
            // happens out of sight and without taking the focus. `show` then
            // puts the window where it belongs.
            .with_position(OUT_OF_SIGHT)
            .with_active(false),
        ..Default::default()
    };
    eframe::run_native(
        "ssh-tunnel-manager",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, dir, instance, hidden)?))),
    )
    .map_err(|e| anyhow!("{e}"))
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        dir: PathBuf,
        instance: Instance,
        hidden: bool,
    ) -> anyhow::Result<Self> {
        theme::apply(&cc.egui_ctx);
        theme::make_translucent(cc);
        if let Err(e) = notification::register() {
            tracing::warn!("notifications will not be shown: {e}");
        }

        let (sender, inbox) = mpsc::channel();
        let requests = Requests {
            sender,
            ctx: cc.egui_ctx.clone(),
        };
        let paths = Paths {
            ssh: folders::ssh(),
            askpass: env::current_exe().context("can't find our own program")?,
            ssh_config: folders::ssh_config()?,
        };
        let wake = {
            let ctx = cc.egui_ctx.clone();
            move || ctx.request_repaint()
        };
        let mut manager = Manager::open(&dir, paths, wake)?;
        manager.restore();

        let tray = Tray::new(&requests)?;
        instance.on_second_start({
            let requests = requests.clone();
            move || requests.send(Request::Show)
        });
        let remote = serve_others(&requests)
            .inspect_err(|e| tracing::warn!("Command Palette can't connect: {e}"))
            .ok();
        if let Ok(exe) = env::current_exe()
            && let Err(e) = fs::write(folders::app_path(&dir), exe.to_string_lossy().as_bytes())
        {
            tracing::warn!("Command Palette can't start the app: {e}");
        }
        if !hidden {
            requests.send(Request::Show);
        }
        Ok(Self {
            dir,
            manager,
            hosts: Vec::new(),
            page: Page::List,
            list: List::default(),
            error: None,
            autostart: system::autostart::is_on(),
            tray,
            remote,
            requests,
            inbox,
            visible: false,
            had_focus: false,
            hidden_at: None,
            quitting: false,
        })
    }

    /// Opens the window next to the tray, or around the given point.
    fn show(&mut self, ctx: &egui::Context, around: Option<Point>) {
        // The file may have changed since the window was last open.
        self.hosts = folders::ssh_config()
            .map(|path| ssh_config::load(&path))
            .unwrap_or_default();
        if let Some((x, y)) = system::place(SIZE.into(), MARGIN, around) {
            let position = Pos2::new(x as f32, y as f32) / ctx.pixels_per_point();
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position));
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.visible = true;
        self.had_focus = false;
        self.list.focus_search();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        self.visible = false;
        self.hidden_at = Some(Instant::now());
    }

    fn handle_request(&mut self, ctx: &egui::Context, request: Request) {
        // Clicking the tray icon or the Dock takes the focus, which hides the window before
        // the click arrives. That click meant "close".
        let just_hidden = self
            .hidden_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(400));
        match request {
            Request::Toggle | Request::ToggleAtPointer if self.visible => self.hide(ctx),
            Request::Toggle | Request::ToggleAtPointer if just_hidden => {}
            Request::Toggle | Request::Show => self.show(ctx, None),
            Request::ToggleAtPointer => self.show(ctx, system::pointer()),
            Request::Switch { name, on } => self.switch(&name, on),
            Request::StopAll => self.manager.turn_all_off(),
            Request::Quit => self.quit(ctx),
        }
    }

    fn switch(&mut self, name: &str, on: bool) {
        match (self.manager.status(name).is_active(), on) {
            (false, true) => self.manager.turn_on(name),
            (true, false) => self.manager.turn_off(name),
            _ => {}
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn notify(&self, change: &Change) {
        if let Status::Failed(reason) = &change.status {
            let requests = self.requests.clone();
            notification::show(&change.tunnel, &reason.to_string(), move || {
                requests.send(Request::Show);
            });
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Toggle(name) => {
                system::let_dialogs_come_forward();
                let on = !self.manager.status(&name).is_active();
                self.switch(&name, on);
            }
            Action::StopAll => self.manager.turn_all_off(),
            Action::OpenForm(name) => {
                let tunnels = self.manager.tunnels();
                let tunnel = name.and_then(|name| tunnels.iter().find(|t| t.name == name));
                let form = tunnel.map_or_else(Form::add, Form::edit);
                self.page = Page::Form(Box::new(form));
            }
            Action::Save(saved) => self.save(saved),
            Action::Delete(name) => {
                let result = self.manager.remove(&name);
                self.error = result.err().map(|e| theme::describe(&e));
                self.back();
            }
            Action::OpenSettings => {
                self.error = None;
                self.page = Page::Settings;
            }
            Action::OpenFolder(path) => {
                if let Err(e) = process::Command::new("explorer.exe").arg(path).spawn() {
                    self.error = Some(format!("Can't open the folder: {e}"));
                }
            }
            Action::SetAutostart(on) => {
                let result = system::autostart::set(on);
                self.error = result.err().map(|e| format!("Can't change this: {e}"));
                self.autostart = system::autostart::is_on();
            }
            Action::Quit => self.quit(ctx),
            Action::Back => self.back(),
            Action::Hide => self.hide(ctx),
        }
    }

    fn save(&mut self, form::Saved { original, tunnel }: form::Saved) {
        let name = tunnel.name.clone();
        let result = match original {
            Some(original) => self.manager.replace(&original, tunnel),
            None => self.manager.add(tunnel),
        };
        match (result, &mut self.page) {
            (Ok(()), _) => {
                self.list.select(name);
                self.back();
            }
            // The form stays open, with everything that was typed into it.
            (Err(e), Page::Form(form)) => form.refuse(theme::describe(&e)),
            (Err(e), _) => self.error = Some(theme::describe(&e)),
        }
    }

    fn back(&mut self) {
        self.page = Page::List;
        self.list.focus_search();
    }
}

/// Takes commands from the Command Palette extension.
fn serve_others(requests: &Requests) -> io::Result<Server> {
    let requests = requests.clone();
    Server::start(move |command| {
        let request = match command {
            Command::Switch { name, on } => Request::Switch { name, on },
            Command::StopAll => Request::StopAll,
            Command::Show => Request::Show,
            Command::ToggleAtPointer => Request::ToggleAtPointer,
            Command::Watch => return,
        };
        requests.send(request);
    })
}

impl eframe::App for App {
    /// Also runs while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(request) = self.inbox.try_recv() {
            self.handle_request(ctx, request);
        }
        for change in self.manager.poll() {
            // With the window open the list already shows it.
            if !self.visible {
                self.notify(&change);
            }
        }
        self.tray.show_state(&self.manager);
        if let Some(remote) = &self.remote {
            remote.publish(Snapshot::of(&self.manager));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (focused, close_requested, escape) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                viewport.focused,
                viewport.close_requested(),
                i.key_pressed(Key::Escape),
            )
        });
        if close_requested && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide(&ctx);
        }
        if !self.visible {
            // This also runs while the window is hidden, and a command asks for
            // another frame. Sent every time, it would never let the app sleep.
            if ctx.cumulative_frame_nr() < STARTING_FRAMES {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        } else {
            match focused {
                Some(true) => self.had_focus = true,
                Some(false) if self.had_focus => self.hide(&ctx),
                _ => {}
            }
        }

        theme::paint_background(ui);
        let error = self.error.as_deref();
        let action = match &mut self.page {
            Page::List => self
                .list
                .show(ui, &self.manager, &self.hosts, error)
                .or(escape.then_some(Action::Hide)),
            Page::Form(form) => form.show(ui, &self.hosts, escape),
            Page::Settings => settings::show(ui, &self.dir, self.autostart, error)
                .or(escape.then_some(Action::Back)),
        };
        if let Some(action) = action {
            self.act(&ctx, action);
            ctx.request_repaint();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}
