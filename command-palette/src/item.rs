//! Rows of the palette, buttons of the Dock, and the commands behind them.
//!
//! A row and its command must be two objects. Across processes, Windows only
//! offers the interfaces that it can reach from the first one in `implement`,
//! and there is no way from a row to [`IInvokableCommand`].

use std::sync::{PoisonError, RwLock};

use ssh_tunnel_manager::{
    remote::{Command, TunnelInfo},
    supervisor::Light,
};
use windows_core::{
    Array, ComObject, Event, HSTRING, IInspectable, IUnknownImpl, Ref, Result, implement,
};

use crate::{
    app,
    bindings::{
        ICommand, ICommand_Impl, ICommandContextItem, ICommandContextItem_Impl, ICommandItem,
        ICommandItem_Impl, ICommandResult, IContextItem, IContextItem_Impl, IDetails,
        IDetails_Impl, IDetailsElement, IIconInfo, IInvokableCommand, IInvokableCommand_Impl,
        IListItem, IListItem_Impl, INotifyPropChanged, INotifyPropChanged_Impl, ITag, KeyChord,
    },
    parts::{self, Icon, Outcome, PropHandler},
};

/// The Dock has room for a few words only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Palette,
    Dock,
}

/// Turns a tunnel on or off.
#[implement(IInvokableCommand, ICommand, INotifyPropChanged)]
struct Switch {
    place: Place,
    tunnel: RwLock<TunnelInfo>,
    changed: Event<PropHandler>,
}

impl Switch {
    fn tunnel(&self) -> TunnelInfo {
        self.tunnel
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ICommand_Impl for Switch_Impl {
    fn Name(&self) -> Result<HSTRING> {
        let active = self.tunnel().active;
        Ok(if active { "Turn off" } else { "Turn on" }.into())
    }

    fn Id(&self) -> Result<HSTRING> {
        let place = match self.place {
            Place::Palette => "palette",
            Place::Dock => "dock",
        };
        Ok(format!("ssh-tunnel-manager.{place}.{}", self.tunnel().name).into())
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(Icon::light(self.tunnel().light))
    }
}

impl IInvokableCommand_Impl for Switch_Impl {
    fn Invoke(&self, _sender: Ref<IInspectable>) -> Result<ICommandResult> {
        let TunnelInfo { name, active, .. } = self.tunnel();
        let command = Command::Switch { name, on: !active };
        Ok(run(command, Outcome::stay()))
    }
}

impl INotifyPropChanged_Impl for Switch_Impl {
    fn PropChanged(&self, handler: Ref<PropHandler>) -> Result<i64> {
        self.changed.add(handler.ok()?)
    }

    fn RemovePropChanged(&self, token: i64) -> Result<()> {
        self.changed.remove(token);
        Ok(())
    }
}

/// A tunnel.
#[implement(IListItem, ICommandItem, INotifyPropChanged)]
pub struct TunnelItem {
    switch: ComObject<Switch>,
    changed: Event<PropHandler>,
}

impl TunnelItem {
    pub fn new(place: Place, tunnel: TunnelInfo) -> ComObject<Self> {
        ComObject::new(Self {
            switch: ComObject::new(Switch {
                place,
                tunnel: RwLock::new(tunnel),
                changed: Event::new(),
            }),
            changed: Event::new(),
        })
    }

    pub fn tunnel(&self) -> TunnelInfo {
        self.switch.tunnel()
    }
}

impl TunnelItem_Impl {
    pub fn update(&self, tunnel: &TunnelInfo) {
        if &self.tunnel() == tunnel {
            return;
        }
        let state = &self.switch.tunnel;
        // The lock is free again before the handlers read the new state.
        *state.write().unwrap_or_else(PoisonError::into_inner) = tunnel.clone();
        let switch: IInspectable = self.switch.to_interface();
        parts::raise_changed(&self.switch.changed, &switch, &["Name", "Icon"]);
        let row: IInspectable = self.to_interface();
        parts::raise_changed(&self.changed, &row, &["Subtitle", "Icon", "Details"]);
    }
}

impl ICommandItem_Impl for TunnelItem_Impl {
    fn Command(&self) -> Result<ICommand> {
        Ok(self.switch.to_interface())
    }

    fn MoreCommands(&self) -> Result<Array<IContextItem>> {
        Ok(parts::array(vec![
            MenuItem(Action::StopAll).into(),
            MenuItem(Action::OpenApp).into(),
        ]))
    }

    fn Icon(&self) -> Result<IIconInfo> {
        ICommand_Impl::Icon(&*self.switch)
    }

    fn Title(&self) -> Result<HSTRING> {
        Ok(self.tunnel().name.into())
    }

    fn Subtitle(&self) -> Result<HSTRING> {
        let tunnel = self.tunnel();
        let via = if tunnel.via.is_empty() {
            "direct".to_owned()
        } else {
            format!("via {}", tunnel.via.join(" → "))
        };
        Ok(match (self.switch.place, tunnel.light) {
            // There the dot says as much, and the room is for the way.
            (Place::Dock, Light::On | Light::Off) => via,
            (Place::Dock, _) => tunnel.status,
            (Place::Palette, _) => format!("{} · {via}", tunnel.status),
        }
        .into())
    }
}

impl IListItem_Impl for TunnelItem_Impl {
    fn Tags(&self) -> Result<Array<ITag>> {
        Ok(parts::array(vec![]))
    }

    fn Details(&self) -> Result<IDetails> {
        Ok(Route(self.tunnel()).into())
    }

    fn Section(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn TextToSuggest(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
}

impl INotifyPropChanged_Impl for TunnelItem_Impl {
    fn PropChanged(&self, handler: Ref<PropHandler>) -> Result<i64> {
        self.changed.add(handler.ok()?)
    }

    fn RemovePropChanged(&self, token: i64) -> Result<()> {
        self.changed.remove(token);
        Ok(())
    }
}

/// The whole way of a tunnel, next to the list.
#[implement(IDetails)]
struct Route(TunnelInfo);

impl IDetails_Impl for Route_Impl {
    fn HeroImage(&self) -> Result<IIconInfo> {
        parts::none()
    }

    fn Title(&self) -> Result<HSTRING> {
        Ok(self.0.name.as_str().into())
    }

    /// Markdown. Two spaces at the end of a line break it.
    fn Body(&self) -> Result<HSTRING> {
        let tunnel = &self.0;
        let mut stops = vec![format!(
            "`localhost:{}`  \nThis computer",
            tunnel.local_port
        )];
        stops.extend(tunnel.via.iter().map(|hop| format!("`{hop}`  \nJump host")));
        stops.push(format!("`{}`  \nDestination", tunnel.to));
        Ok(format!("{}\n\n{}", tunnel.status, stops.join("\n\n↓\n\n")).into())
    }

    fn Metadata(&self) -> Result<Array<IDetailsElement>> {
        Ok(parts::array(vec![]))
    }
}

/// Something that always looks the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    OpenApp,
    /// Open the window where the mouse is, which is at the button in the Dock.
    ToggleAppHere,
    StopAll,
}

impl Action {
    fn name(self) -> HSTRING {
        match self {
            Self::OpenApp => "Open SSH Tunnel Manager",
            Self::ToggleAppHere => "SSH Tunnels",
            Self::StopAll => "Turn all tunnels off",
        }
        .into()
    }

    fn icon(self) -> IIconInfo {
        match self {
            Self::OpenApp | Self::ToggleAppHere => Icon::app(),
            // PowerButton
            Self::StopAll => Icon::symbol("\u{E7E8}"),
        }
    }
}

#[implement(IInvokableCommand, ICommand, INotifyPropChanged)]
struct ActionCommand(Action);

impl ICommand_Impl for ActionCommand_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.0.name())
    }

    fn Id(&self) -> Result<HSTRING> {
        Ok(match self.0 {
            // One command that behaves differently once it is in the Dock.
            Action::OpenApp | Action::ToggleAppHere => "ssh-tunnel-manager.open",
            Action::StopAll => "ssh-tunnel-manager.stop-all",
        }
        .into())
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(self.0.icon())
    }
}

impl IInvokableCommand_Impl for ActionCommand_Impl {
    fn Invoke(&self, _sender: Ref<IInspectable>) -> Result<ICommandResult> {
        Ok(match self.0 {
            Action::OpenApp => run(Command::Show, Outcome::dismiss()),
            // Dismissing would give the focus to another window, which closes ours.
            Action::ToggleAppHere => run(Command::ToggleAtPointer, Outcome::stay()),
            Action::StopAll => run(Command::StopAll, Outcome::stay()),
        })
    }
}

/// An action as a row.
#[implement(IListItem, ICommandItem, INotifyPropChanged)]
pub struct ActionItem(pub Action);

impl IListItem_Impl for ActionItem_Impl {
    fn Tags(&self) -> Result<Array<ITag>> {
        Ok(parts::array(vec![]))
    }

    fn Details(&self) -> Result<IDetails> {
        parts::none()
    }

    fn Section(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn TextToSuggest(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
}

/// An action in the menu of a tunnel.
#[implement(ICommandContextItem, IContextItem, ICommandItem, INotifyPropChanged)]
struct MenuItem(Action);

impl IContextItem_Impl for MenuItem_Impl {}

impl ICommandContextItem_Impl for MenuItem_Impl {
    fn IsCritical(&self) -> Result<bool> {
        Ok(false)
    }

    fn RequestedShortcut(&self) -> Result<KeyChord> {
        Ok(KeyChord::default())
    }
}

macro_rules! show_action {
    ($($item:ident),*) => {$(
        impl ICommandItem_Impl for $item {
            fn Command(&self) -> Result<ICommand> {
                Ok(ActionCommand(self.0).into())
            }

            fn MoreCommands(&self) -> Result<Array<IContextItem>> {
                Ok(parts::array(vec![]))
            }

            fn Icon(&self) -> Result<IIconInfo> {
                Ok(self.0.icon())
            }

            fn Title(&self) -> Result<HSTRING> {
                Ok(self.0.name())
            }

            fn Subtitle(&self) -> Result<HSTRING> {
                Ok(HSTRING::new())
            }
        }
    )*};
}

show_action!(ActionItem_Impl, MenuItem_Impl);

macro_rules! never_changes {
    ($($item:ident),*) => {$(
        impl INotifyPropChanged_Impl for $item {
            fn PropChanged(&self, _handler: Ref<PropHandler>) -> Result<i64> {
                Ok(0)
            }

            fn RemovePropChanged(&self, _token: i64) -> Result<()> {
                Ok(())
            }
        }
    )*};
}

never_changes!(ActionCommand_Impl, ActionItem_Impl, MenuItem_Impl);

fn run(command: Command, outcome: ICommandResult) -> ICommandResult {
    match app::send(command) {
        Ok(()) => outcome,
        Err(e) => Outcome::message(&format!("{e:#}")),
    }
}
