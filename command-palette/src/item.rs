//! Rows of the palette and buttons of the Dock. Each one is its own command.

use std::sync::{PoisonError, RwLock};

use ssh_tunnel_manager::remote::{Command, TunnelInfo};
use windows_core::{
    Array, ComObject, Event, HSTRING, IInspectable, IUnknownImpl, Ref, Result, implement,
};

use crate::{
    app,
    bindings::{
        ICommand, ICommand_Impl, ICommandContextItem, ICommandContextItem_Impl, ICommandItem,
        ICommandItem_Impl, ICommandResult, IContextItem, IContextItem_Impl, IDetails, IIconInfo,
        IInvokableCommand, IInvokableCommand_Impl, IListItem, IListItem_Impl, INotifyPropChanged,
        INotifyPropChanged_Impl, ITag, KeyChord,
    },
    parts::{self, Icon, Outcome, PropHandler},
};

/// The Dock has room for a few words, a row of the palette for the whole route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Palette,
    Dock,
}

/// A tunnel. Choosing it turns it on or off.
#[implement(
    IListItem,
    ICommandItem,
    IInvokableCommand,
    ICommand,
    INotifyPropChanged
)]
pub struct TunnelItem {
    place: Place,
    tunnel: RwLock<TunnelInfo>,
    changed: Event<PropHandler>,
}

impl TunnelItem {
    pub fn new(place: Place, tunnel: TunnelInfo) -> ComObject<Self> {
        ComObject::new(Self {
            place,
            tunnel: RwLock::new(tunnel),
            changed: Event::new(),
        })
    }

    pub fn tunnel(&self) -> TunnelInfo {
        self.tunnel
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl TunnelItem_Impl {
    pub fn update(&self, tunnel: &TunnelInfo) {
        if &self.tunnel() == tunnel {
            return;
        }
        // The lock is free again before the handlers read the new state.
        *self.tunnel.write().unwrap_or_else(PoisonError::into_inner) = tunnel.clone();
        let sender: IInspectable = self.to_interface();
        parts::raise_changed(&self.changed, &sender, &["Subtitle", "Icon", "Name"]);
    }
}

impl ICommand_Impl for TunnelItem_Impl {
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

impl IInvokableCommand_Impl for TunnelItem_Impl {
    fn Invoke(&self, _sender: Ref<IInspectable>) -> Result<ICommandResult> {
        let TunnelInfo { name, active, .. } = self.tunnel();
        let command = Command::Switch { name, on: !active };
        Ok(run(command, Outcome::stay()))
    }
}

impl ICommandItem_Impl for TunnelItem_Impl {
    fn Command(&self) -> Result<ICommand> {
        Ok(self.to_interface())
    }

    fn MoreCommands(&self) -> Result<Array<IContextItem>> {
        Ok(parts::array(vec![
            ActionItem::new(Action::StopAll).to_interface(),
            ActionItem::new(Action::OpenApp).to_interface(),
        ]))
    }

    fn Icon(&self) -> Result<IIconInfo> {
        ICommand_Impl::Icon(self)
    }

    fn Title(&self) -> Result<HSTRING> {
        Ok(self.tunnel().name.into())
    }

    fn Subtitle(&self) -> Result<HSTRING> {
        let tunnel = self.tunnel();
        Ok(match self.place {
            Place::Dock => tunnel.status.into(),
            Place::Palette => {
                let mut route = vec![format!("localhost:{}", tunnel.local_port)];
                route.extend(tunnel.via);
                route.push(tunnel.to);
                format!("{} · {}", tunnel.status, route.join(" → ")).into()
            }
        })
    }
}

impl IListItem_Impl for TunnelItem_Impl {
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

impl INotifyPropChanged_Impl for TunnelItem_Impl {
    fn PropChanged(&self, handler: Ref<PropHandler>) -> Result<i64> {
        self.changed.add(handler.ok()?)
    }

    fn RemovePropChanged(&self, token: i64) -> Result<()> {
        self.changed.remove(token);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    OpenApp,
    StopAll,
}

/// Something that always looks the same, as a row or in a context menu.
#[implement(
    IListItem,
    ICommandContextItem,
    IContextItem,
    ICommandItem,
    IInvokableCommand,
    ICommand,
    INotifyPropChanged
)]
pub struct ActionItem(Action);

impl ActionItem {
    pub fn new(action: Action) -> ComObject<Self> {
        ComObject::new(Self(action))
    }
}

impl ICommand_Impl for ActionItem_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(match self.0 {
            Action::OpenApp => "Open SSH Tunnel Manager",
            Action::StopAll => "Turn all tunnels off",
        }
        .into())
    }

    fn Id(&self) -> Result<HSTRING> {
        Ok(match self.0 {
            Action::OpenApp => "ssh-tunnel-manager.open",
            Action::StopAll => "ssh-tunnel-manager.stop-all",
        }
        .into())
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(match self.0 {
            Action::OpenApp => Icon::app(),
            // PowerButton
            Action::StopAll => Icon::symbol("\u{E7E8}"),
        })
    }
}

impl IInvokableCommand_Impl for ActionItem_Impl {
    fn Invoke(&self, _sender: Ref<IInspectable>) -> Result<ICommandResult> {
        Ok(match self.0 {
            Action::OpenApp => run(Command::Show, Outcome::dismiss()),
            Action::StopAll => run(Command::StopAll, Outcome::stay()),
        })
    }
}

impl ICommandItem_Impl for ActionItem_Impl {
    fn Command(&self) -> Result<ICommand> {
        Ok(self.to_interface())
    }

    fn MoreCommands(&self) -> Result<Array<IContextItem>> {
        Ok(parts::array(vec![]))
    }

    fn Icon(&self) -> Result<IIconInfo> {
        ICommand_Impl::Icon(self)
    }

    fn Title(&self) -> Result<HSTRING> {
        self.Name()
    }

    fn Subtitle(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
}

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

impl IContextItem_Impl for ActionItem_Impl {}

impl ICommandContextItem_Impl for ActionItem_Impl {
    fn IsCritical(&self) -> Result<bool> {
        Ok(false)
    }

    fn RequestedShortcut(&self) -> Result<KeyChord> {
        Ok(KeyChord::default())
    }
}

impl INotifyPropChanged_Impl for ActionItem_Impl {
    fn PropChanged(&self, _handler: Ref<PropHandler>) -> Result<i64> {
        Ok(0)
    }

    fn RemovePropChanged(&self, _token: i64) -> Result<()> {
        Ok(())
    }
}

fn run(command: Command, outcome: ICommandResult) -> ICommandResult {
    match app::send(command) {
        Ok(()) => outcome,
        Err(e) => Outcome::message(&format!("{e:#}")),
    }
}
