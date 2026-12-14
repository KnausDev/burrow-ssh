//! The list of tunnels: a page in the palette, a strip of buttons in the Dock.

use std::sync::{PoisonError, RwLock};

use ssh_tunnel_manager::remote::Snapshot;
use windows_core::{
    Array, ComObject, Event, HSTRING, IInspectable, IUnknownImpl, Ref, Result, implement,
};

use crate::{
    bindings::{
        ICommand, ICommand_Impl, ICommandItem, IFilters, IGridProperties, IIconInfo, IListItem,
        IListPage, IListPage_Impl, INotifyItemsChanged, INotifyItemsChanged_Impl,
        INotifyPropChanged, INotifyPropChanged_Impl, IPage, IPage_Impl, OptionalColor,
    },
    item::{Action, ActionItem, Place, TunnelItem},
    parts::{self, Icon, ItemsHandler, PropHandler},
};

pub const TITLE: &str = "SSH Tunnels";

#[implement(IListPage, IPage, ICommand, INotifyPropChanged, INotifyItemsChanged)]
pub struct TunnelPage {
    place: Place,
    items: RwLock<Vec<ComObject<TunnelItem>>>,
    changed: Event<ItemsHandler>,
}

impl TunnelPage {
    pub fn new(place: Place) -> ComObject<Self> {
        ComObject::new(Self {
            place,
            items: RwLock::default(),
            changed: Event::new(),
        })
    }

    pub fn items(&self) -> Vec<ComObject<TunnelItem>> {
        self.items
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl TunnelPage_Impl {
    /// Returns whether tunnels were added, removed or moved.
    pub fn update(&self, snapshot: &Snapshot) -> bool {
        let old = self.items();
        // A tunnel that stays keeps its item, because the palette holds on to it.
        let new: Vec<_> = snapshot
            .tunnels
            .iter()
            .map(|tunnel| {
                let same = old.iter().find(|item| item.tunnel().name == tunnel.name);
                same.cloned()
                    .unwrap_or_else(|| TunnelItem::new(self.place, tunnel.clone()))
            })
            .collect();
        for (item, tunnel) in new.iter().zip(&snapshot.tunnels) {
            item.update(tunnel);
        }
        let names = |items: &[ComObject<TunnelItem>]| -> Vec<String> {
            items.iter().map(|item| item.tunnel().name).collect()
        };
        if names(&old) == names(&new) {
            return false;
        }
        *self.items.write().unwrap_or_else(PoisonError::into_inner) = new;
        let sender: IInspectable = self.to_interface();
        parts::raise_items_changed(&self.changed, &sender);
        true
    }
}

impl ICommand_Impl for TunnelPage_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(TITLE.into())
    }

    fn Id(&self) -> Result<HSTRING> {
        Ok(match self.place {
            Place::Palette => "ssh-tunnel-manager.palette",
            Place::Dock => "ssh-tunnel-manager.dock",
        }
        .into())
    }

    fn Icon(&self) -> Result<IIconInfo> {
        Ok(Icon::app())
    }
}

impl IPage_Impl for TunnelPage_Impl {
    fn Title(&self) -> Result<HSTRING> {
        self.Name()
    }

    fn IsLoading(&self) -> Result<bool> {
        Ok(false)
    }

    fn AccentColor(&self) -> Result<OptionalColor> {
        Ok(OptionalColor::default())
    }
}

impl IListPage_Impl for TunnelPage_Impl {
    fn SearchText(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn PlaceholderText(&self) -> Result<HSTRING> {
        Ok("Turn a tunnel on or off".into())
    }

    fn ShowDetails(&self) -> Result<bool> {
        Ok(self.place == Place::Palette)
    }

    fn Filters(&self) -> Result<IFilters> {
        parts::none()
    }

    fn GridProperties(&self) -> Result<IGridProperties> {
        parts::none()
    }

    fn HasMoreItems(&self) -> Result<bool> {
        Ok(false)
    }

    fn EmptyContent(&self) -> Result<ICommandItem> {
        parts::none()
    }

    fn GetItems(&self) -> Result<Array<IListItem>> {
        let mut items: Vec<IListItem> = self
            .items()
            .iter()
            .map(|item| item.to_interface())
            .collect();
        if self.place == Place::Palette {
            items.push(ActionItem(Action::StopAll).into());
            items.push(ActionItem(Action::OpenApp).into());
        }
        Ok(parts::array(items))
    }

    fn LoadMore(&self) -> Result<()> {
        Ok(())
    }
}

impl INotifyItemsChanged_Impl for TunnelPage_Impl {
    fn ItemsChanged(&self, handler: Ref<ItemsHandler>) -> Result<i64> {
        self.changed.add(handler.ok()?)
    }

    fn RemoveItemsChanged(&self, token: i64) -> Result<()> {
        self.changed.remove(token);
        Ok(())
    }
}

/// Only the items change.
impl INotifyPropChanged_Impl for TunnelPage_Impl {
    fn PropChanged(&self, _handler: Ref<PropHandler>) -> Result<i64> {
        Ok(0)
    }

    fn RemovePropChanged(&self, _token: i64) -> Result<()> {
        Ok(())
    }
}
