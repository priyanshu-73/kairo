//! AT-SPI over D-Bus (Linux): the real [`Source`] behind the element list.
//!
//! AT-SPI is the "accessibility bus": a separate D-Bus where apps publish
//! their buttons and fields for screen readers. This module asks it
//! questions; the rules about *what* to ask live in [`crate::walk`].
//!
//! Adapted from freefall's `atspi_dbus.rs`
//! (<https://github.com/walidboulanouar/freefall>, MIT License,
//! Copyright (c) 2026 Freefall contributors), made async so many calls can be
//! in flight at once.

use std::time::Duration;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use zbus::zvariant::{DynamicType, Type};
use zbus::Connection;
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use crate::walk::{Node, ObjRef, Source};

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ACTION: &str = "org.a11y.atspi.Action";
/// Action names that mean "press it", best first.
const PRESS: &[&str] = &[
    "click",
    "press",
    "activate",
    "jump",
    "open",
    "toggle",
    "select",
    "expand or contract",
];
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// `ATSPI_COORD_TYPE_SCREEN`.
const COORD_SCREEN: u32 = 0;
/// A busy app must not stall Kairo.
const CALL_TIMEOUT: Duration = Duration::from_millis(800);

fn e<E: std::fmt::Display>(err: E) -> String {
    format!("at-spi: {err}")
}

/// A connection to the accessibility bus.
pub struct Dbus {
    conn: Connection,
}

impl Dbus {
    /// Connect to the accessibility bus (its address comes from the session bus).
    ///
    /// With `announce`, first tell the desktop that an assistive technology
    /// is running (`org.a11y.Status.IsEnabled`). Chrome, Electron apps and
    /// GTK 4 only publish their buttons after that. On GNOME this is the
    /// "toolkit-accessibility" setting, so it stays on after Kairo quits;
    /// that's why it's a choice in Settings.
    pub async fn connect(announce: bool) -> Result<Self, String> {
        let session = Connection::session().await.map_err(e)?;
        if announce {
            let _ = session
                .call_method(
                    Some("org.a11y.Bus"),
                    "/org/a11y/bus",
                    Some(PROPERTIES),
                    "Set",
                    &("org.a11y.Status", "IsEnabled", Variant::from(true)),
                )
                .await;
        }
        let address: String = session
            .call_method(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                Some("org.a11y.Bus"),
                "GetAddress",
                &(),
            )
            .await
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;
        let conn = zbus::connection::Builder::address(address.as_str())
            .method_timeout(CALL_TIMEOUT)
            .build()
            .await
            .map_err(e)?;
        Ok(Self { conn })
    }

    async fn call<B, R>(&self, o: &ObjRef, iface: &str, method: &str, body: &B) -> Result<R, String>
    where
        B: Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        self.conn
            .call_method(
                Some(o.bus.as_str()),
                o.path.as_str(),
                Some(iface),
                method,
                body,
            )
            .await
            .map_err(e)?
            .body()
            .deserialize::<R>()
            .map_err(e)
    }

    async fn children_of(&self, o: &ObjRef) -> Result<Vec<ObjRef>, String> {
        let kids: Vec<(String, OwnedObjectPath)> =
            self.call(o, ACCESSIBLE, "GetChildren", &()).await?;
        Ok(kids
            .into_iter()
            .map(|(bus, path)| ObjRef {
                bus,
                path: path.as_str().to_string(),
            })
            .collect())
    }
}

#[async_trait]
impl Source for Dbus {
    async fn apps(&self) -> Result<Vec<ObjRef>, String> {
        self.children_of(&ObjRef {
            bus: REGISTRY.into(),
            path: ROOT.into(),
        })
        .await
    }

    async fn node(&self, o: &ObjRef) -> Result<Node, String> {
        let (role, name, states, children) = futures_util::join!(
            self.call::<_, u32>(o, ACCESSIBLE, "GetRole", &()),
            self.call::<_, OwnedVariant>(o, PROPERTIES, "Get", &(ACCESSIBLE, "Name")),
            self.call::<_, Vec<u32>>(o, ACCESSIBLE, "GetState", &()),
            self.children_of(o),
        );
        Ok(Node {
            role: role?,
            name: name
                .ok()
                .and_then(|v| String::try_from(v).ok())
                .unwrap_or_default(),
            states: states?,
            children: children.unwrap_or_default(),
        })
    }

    async fn extents(&self, o: &ObjRef) -> Option<[i32; 4]> {
        self.call::<_, (i32, i32, i32, i32)>(o, COMPONENT, "GetExtents", &(COORD_SCREEN,))
            .await
            .ok()
            .map(|(x, y, w, h)| [x, y, w, h])
    }

    async fn activate(&self, o: &ObjRef) -> Result<(), String> {
        let count: i32 = self
            .call::<_, OwnedVariant>(o, PROPERTIES, "Get", &(ACTION, "NActions"))
            .await
            .ok()
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0);
        if count > 0 {
            let mut names = Vec::new();
            for i in 0..count.min(16) {
                let n: String = self
                    .call(o, ACTION, "GetName", &(i,))
                    .await
                    .unwrap_or_default();
                names.push(n.to_ascii_lowercase());
            }
            let pick = PRESS
                .iter()
                .find_map(|want| names.iter().position(|n| n == want))
                .unwrap_or(0) as i32;
            let ok: bool = self.call(o, ACTION, "DoAction", &(pick,)).await?;
            if ok {
                return Ok(());
            }
        }
        // No action (a text field): give it the keyboard focus instead.
        let focused: bool = self.call(o, COMPONENT, "GrabFocus", &()).await?;
        if focused {
            Ok(())
        } else {
            Err("the app refused to press it".into())
        }
    }
}
