//! The "networkControllerStatus" widget: users and guests on Wi-Fi or wired, across network
//! controllers. Ported from Homarr's network-controller/network-status.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("networkControllerStatus", "Network status", "users")
            .describe("Devices connected to your Wi-Fi or wired network.")
            .integration_categories(&["networkController"])
            .size(2, 1)
            .min(1, 1)
            .refresh(60)
            .opt(Opt::select(
                "content",
                "Show",
                "wifi",
                &[("wifi", "Wi-Fi"), ("wired", "Wired")],
            )),
    );
    r.data.insert("networkControllerStatus", |c| {
        Box::pin(super::networkcontrollersummary::data(c))
    });
}
