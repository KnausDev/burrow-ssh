//! What Command Palette sees of us first.

use ssh_tunnel_manager::remote::Snapshot;
use windows::Foundation::{IClosable, IClosable_Impl};
use windows_core::{
    Array, ComObject, Event, HSTRING, IInspectable, IUnknownImpl, Ref, Result, implement,
};

use crate::{
    bindings::{
        ICommand, ICommandItem, ICommandItem_Impl, ICommandProvider, ICommandProvider_Impl,
        ICommandProvider2, ICommandProvider2_Impl, ICommandProvider3, ICommandProvider3_Impl,
        ICommandProvider4, ICommandProvider4_Impl, ICommandSettings, IContextItem, IExtensionHost,
        IFallbackCommandItem, IIconInfo, INotifyItemsChanged, INotifyItemsChanged_Impl,
        INotifyPropChanged, INotifyPropChanged_Impl,
    },
    item::{Action, ActionCommand, ActionItem, Place},
    page::{self, TunnelPage},
    parts::{self, Icon, ItemsHandler, PropHandler},
};

const NAME: &str = "SSH Tunnel Manager";

#[implement(
    ICommandProvider4,
    ICommandProvider3,
    ICommandProvider2,
    ICommandProvider,
    INotifyItemsChanged,
    IClosable
)]
pub struct Provider {
    palette: ComObject<TunnelPage>,
    dock: ComObject<TunnelPage>,
    changed: Event<ItemsHandler>,
}

impl Provider {
    pub fn new() -> Self {
        Self {
            palette: TunnelPage::new(Place::Palette),
            dock: TunnelPage::new(Place::Dock),
            changed: Event::new(),
        }
    }

    fn top_level(&self) -> Vec<ICommandItem> {
        vec![Shortcut::item(self.palette.to_interface(), NAME)]
    }

    /// All tunnels together, and each one for those who want only some.
    fn bands(&self) -> Vec<ICommandItem> {
        let mut bands = vec![Shortcut::item(self.dock.to_interface(), NAME)];
        bands.extend(self.dock.items().iter().map(|item| item.to_interface()));
        bands
    }

    /// Everything that can be pinned, which Command Palette remembers by id.
    fn find(&self, id: &HSTRING) -> Option<ICommandItem> {
        let mut items = self.top_level();
        items.extend(self.bands());
        items.extend(self.palette.items().iter().map(|item| item.to_interface()));
        // "Open SSH Tunnel Manager" is too long for a button of the Dock.
        items.push(Shortcut::item(ActionCommand(Action::OpenApp).into(), ""));
        items.push(ActionItem(Action::StopAll).into());
        items.into_iter().find(|item| {
            let own = item.Command().and_then(|command| command.Id());
            own.is_ok_and(|own| &own == id)
        })
    }
}

impl Provider_Impl {
    pub fn update(&self, snapshot: &Snapshot) {
        self.palette.update(snapshot);
        if self.dock.update(snapshot) {
            // There is a band for every tunnel.
            let sender: IInspectable = self.to_interface();
            parts::raise_items_changed(&self.changed, &sender);
        }
    }
}

impl ICommandProvider_Impl for Provider_Impl {
    fn Id(&self) -> Result<HSTRING> {
        Ok("KnausDev.SshTunnelManager".into())
    }

    fn DisplayName(&self) -> Result<HSTRING> {
        Ok(NAME.into())
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(Icon::app())
    }

    fn Settings(&self) -> Result<ICommandSettings> {
        parts::none()
    }

    /// Our commands change, so Command Palette must not cache them.
    fn Frozen(&self) -> Result<bool> {
        Ok(false)
    }

    fn TopLevelCommands(&self) -> Result<Array<ICommandItem>> {
        Ok(parts::array(self.top_level()))
    }

    fn FallbackCommands(&self) -> Result<Array<IFallbackCommandItem>> {
        Ok(parts::array(vec![]))
    }

    fn GetCommand(&self, id: &HSTRING) -> Result<ICommand> {
        self.find(id)
            .map_or_else(parts::none, |item| item.Command())
    }

    fn InitializeWithHost(&self, _host: Ref<IExtensionHost>) -> Result<()> {
        Ok(())
    }
}

impl ICommandProvider2_Impl for Provider_Impl {
    fn GetApiExtensionStubs(&self) -> Result<Array<IInspectable>> {
        Ok(parts::array(vec![]))
    }
}

impl ICommandProvider3_Impl for Provider_Impl {
    fn GetDockBands(&self) -> Result<Array<ICommandItem>> {
        Ok(parts::array(self.bands()))
    }
}

impl ICommandProvider4_Impl for Provider_Impl {
    fn GetCommandItem(&self, id: &HSTRING) -> Result<ICommandItem> {
        self.find(id).map_or_else(parts::none, Ok)
    }
}

impl INotifyItemsChanged_Impl for Provider_Impl {
    fn ItemsChanged(&self, handler: Ref<ItemsHandler>) -> Result<i64> {
        self.changed.add(handler.ok()?)
    }

    fn RemoveItemsChanged(&self, token: i64) -> Result<()> {
        self.changed.remove(token);
        Ok(())
    }
}

impl IClosable_Impl for Provider_Impl {
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

/// Opens a page or the app under our short name. Always looks the same.
#[implement(ICommandItem, INotifyPropChanged)]
struct Shortcut {
    command: ICommand,
    subtitle: &'static str,
}

impl Shortcut {
    fn item(command: ICommand, subtitle: &'static str) -> ICommandItem {
        Self { command, subtitle }.into()
    }
}

impl ICommandItem_Impl for Shortcut_Impl {
    fn Command(&self) -> Result<ICommand> {
        Ok(self.command.clone())
    }

    fn MoreCommands(&self) -> Result<Array<IContextItem>> {
        Ok(parts::array(vec![]))
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(Icon::app())
    }

    fn Title(&self) -> Result<HSTRING> {
        Ok(page::TITLE.into())
    }

    fn Subtitle(&self) -> Result<HSTRING> {
        Ok(self.subtitle.into())
    }
}

impl INotifyPropChanged_Impl for Shortcut_Impl {
    fn PropChanged(&self, _handler: Ref<PropHandler>) -> Result<i64> {
        Ok(0)
    }

    fn RemovePropChanged(&self, _token: i64) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use ssh_tunnel_manager::{remote::TunnelInfo, supervisor::Light};
    use windows_core::Interface;

    use super::*;
    use crate::bindings::{IInvokableCommand, IListPage};

    fn tunnel(name: &str, active: bool) -> TunnelInfo {
        TunnelInfo {
            name: name.into(),
            local_port: 5432,
            via: vec!["bastion".into()],
            to: "db:5432".into(),
            light: if active { Light::On } else { Light::Off },
            active,
            status: if active { "On" } else { "Off" }.into(),
        }
    }

    fn titles(items: &Array<ICommandItem>) -> Vec<String> {
        let items = items.iter().flatten();
        items.map(|i| i.Title().unwrap().to_string()).collect()
    }

    #[test]
    fn command_palette_sees_the_tunnels() {
        let provider = ComObject::new(Provider::new());
        let palette: ICommandProvider4 = provider.to_interface();
        provider.update(&Snapshot {
            tunnels: vec![tunnel("Postgres", false), tunnel("Web", true)],
        });

        let top = palette.TopLevelCommands().unwrap();
        assert_eq!(titles(&top), ["SSH Tunnels"]);
        let bands = palette.GetDockBands().unwrap();
        assert_eq!(titles(&bands), ["SSH Tunnels", "Postgres", "Web"]);

        let page = top[0].as_ref().unwrap().Command().unwrap();
        let rows = page.cast::<IListPage>().unwrap().GetItems().unwrap();
        let first = rows[0].as_ref().unwrap();
        assert_eq!(first.Subtitle().unwrap(), "Off · via bastion");
        let route = first.Details().unwrap().Body().unwrap().to_string();
        let position = |stop| route.find(stop).unwrap();
        assert!(position("localhost:5432") < position("bastion"));
        assert!(position("bastion") < position("db:5432"));
        assert_eq!(rows.len(), 4);

        let strip = bands[0].as_ref().unwrap().Command().unwrap();
        let strip = strip.cast::<IListPage>().unwrap().GetItems().unwrap();
        assert_eq!(strip.len(), 2);
    }

    #[test]
    fn a_pinned_tunnel_follows_the_app() {
        let provider = ComObject::new(Provider::new());
        let palette: ICommandProvider4 = provider.to_interface();
        provider.update(&Snapshot {
            tunnels: vec![tunnel("Postgres", false)],
        });
        let id = "ssh-tunnel-manager.dock.Postgres".into();
        let pinned = palette.GetCommandItem(&id).unwrap();
        let command = pinned.Command().unwrap();
        assert!(command.cast::<IInvokableCommand>().is_ok());
        assert_eq!(command.Name().unwrap(), "Turn on");
        // Windows goes by this name when Command Palette asks for more.
        let class = command.cast::<IInspectable>().unwrap();
        let class = class.GetRuntimeClassName().unwrap().to_string();
        assert!(class.ends_with(".IInvokableCommand"));

        let (sender, changes) = mpsc::channel();
        let handler = PropHandler::new(move |_, args| {
            sender.send(args.ok()?.PropertyName()?.to_string()).unwrap();
            Ok(())
        });
        pinned.PropChanged(&handler).unwrap();
        provider.update(&Snapshot {
            tunnels: vec![tunnel("Postgres", true), tunnel("New", false)],
        });
        assert_eq!(
            changes.try_iter().collect::<Vec<_>>(),
            ["Subtitle", "Icon", "Details"]
        );
        assert_eq!(pinned.Subtitle().unwrap(), "via bastion");
        assert_eq!(command.Name().unwrap(), "Turn off");
        let app = palette.GetCommandItem(&"ssh-tunnel-manager.open".into());
        assert_eq!(app.unwrap().Title().unwrap(), "SSH Tunnels");
        assert!(palette.GetCommandItem(&"unknown".into()).is_err());
    }
}
