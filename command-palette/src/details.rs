//! The pane next to the list. It shows the same route as the app, as an
//! adaptive card, which is how Command Palette lets us lay things out.

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use ssh_tunnel_manager::{
    config::{Hop, Tunnel},
    folders,
    remote::TunnelInfo,
    route::{self, Kind, Stop},
    ssh_config,
    supervisor::Light,
};
use windows_core::{Array, HSTRING, Ref, Result, implement};

use crate::{
    bindings::{
        ICommandResult, IContent, IContent_Impl, IDetails, IDetails_Impl, IDetails2,
        IDetails2_Impl, IDetailsElement, IFormContent, IFormContent_Impl, IIconInfo,
        INotifyPropChanged, INotifyPropChanged_Impl,
    },
    parts::{self, Outcome, PropHandler},
};

/// The width of the column with the icons, in pixels.
const TILE: &str = "38px";

#[implement(IDetails2, IDetails)]
pub struct Details(pub TunnelInfo);

impl IDetails_Impl for Details_Impl {
    fn HeroImage(&self) -> Result<IIconInfo> {
        parts::none()
    }

    fn Title(&self) -> Result<HSTRING> {
        Ok(self.0.name.as_str().into())
    }

    fn Body(&self) -> Result<HSTRING> {
        Ok(self.0.status.as_str().into())
    }

    fn Metadata(&self) -> Result<Array<IDetailsElement>> {
        Ok(parts::array(vec![]))
    }
}

impl IDetails2_Impl for Details_Impl {
    fn GetContent(&self) -> Result<Array<IContent>> {
        let card = card(&stops(&self.0), self.0.light);
        Ok(parts::array(vec![Card(card.to_string().into()).into()]))
    }
}

fn stops(tunnel: &TunnelInfo) -> Vec<Stop> {
    let hosts = folders::ssh_config()
        .map(|path| ssh_config::load(&path))
        .unwrap_or_default();
    // The app has checked both, so nothing gets lost here.
    let Ok(to) = tunnel.to.parse() else {
        return Vec::new();
    };
    let via = tunnel.via.iter().filter_map(|hop| hop.parse::<Hop>().ok());
    let tunnel = Tunnel {
        name: tunnel.name.clone(),
        local_port: tunnel.local_port,
        via: via.collect(),
        to,
    };
    route::of(&tunnel, &hosts)
}

fn card(stops: &[Stop], light: Light) -> Value {
    let mut rows = Vec::new();
    for stop in stops {
        if let Some(link) = stop.link {
            rows.push(row(line(light), vec![text(link, true)]));
        }
        let texts = vec![text(&stop.label, false), text(&stop.address, true)];
        rows.push(row(picture(stop.kind), texts));
    }
    json!({
        "type": "AdaptiveCard",
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "version": "1.5",
        "body": rows,
    })
}

fn row(image: &[u8], texts: Vec<Value>) -> Value {
    let image = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(image));
    json!({
        "type": "ColumnSet",
        "spacing": "None",
        "columns": [
            {
                "type": "Column",
                "width": TILE,
                "verticalContentAlignment": "Center",
                "items": [{ "type": "Image", "url": image, "width": TILE, "altText": "" }],
            },
            {
                "type": "Column",
                "width": "stretch",
                "verticalContentAlignment": "Center",
                "items": texts,
            },
        ],
    })
}

/// Long addresses continue on the next line.
fn text(text: &str, quiet: bool) -> Value {
    json!({
        "type": "TextBlock",
        "text": escape(text),
        "wrap": true,
        "spacing": "None",
        "isSubtle": quiet,
        "size": if quiet { "Small" } else { "Default" },
    })
}

/// Cards read text as markdown.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\`*_[]()#".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

fn picture(kind: Kind) -> &'static [u8] {
    match kind {
        Kind::Computer => include_bytes!("../route/computer.png"),
        Kind::Server => include_bytes!("../route/server.png"),
        Kind::Web => include_bytes!("../route/web.png"),
        Kind::Database => include_bytes!("../route/database.png"),
    }
}

/// A whole line means that the connection exists.
fn line(light: Light) -> &'static [u8] {
    match light {
        Light::Off => include_bytes!("../route/line-off.png"),
        Light::Waiting => include_bytes!("../route/line-waiting.png"),
        Light::On => include_bytes!("../route/line-on.png"),
        Light::Warning => include_bytes!("../route/line-warning.png"),
        Light::Failed => include_bytes!("../route/line-failed.png"),
    }
}

/// A form without any fields.
#[implement(IFormContent, IContent, INotifyPropChanged)]
struct Card(HSTRING);

impl IContent_Impl for Card_Impl {}

impl IFormContent_Impl for Card_Impl {
    fn TemplateJson(&self) -> Result<HSTRING> {
        Ok(self.0.clone())
    }

    fn DataJson(&self) -> Result<HSTRING> {
        Ok("{}".into())
    }

    fn StateJson(&self) -> Result<HSTRING> {
        Ok("{}".into())
    }

    fn SubmitForm(&self, _inputs: &HSTRING, _data: &HSTRING) -> Result<ICommandResult> {
        Ok(Outcome::stay())
    }
}

impl INotifyPropChanged_Impl for Card_Impl {
    fn PropChanged(&self, _handler: Ref<PropHandler>) -> Result<i64> {
        Ok(0)
    }

    fn RemovePropChanged(&self, _token: i64) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_shows_every_stop_and_link() {
        let stops = route::stops("5432", &["a_b"], "db", "5432", &[]);
        let card = card(&stops, Light::On);
        assert_eq!(card["body"].as_array().unwrap().len(), 5);
        let texts = &card["body"][2]["columns"][1]["items"];
        assert_eq!(texts[0]["text"], "Jump host");
        assert_eq!(texts[1]["text"], r"a\_b");
    }
}
