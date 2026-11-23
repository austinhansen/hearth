//! The "systemDisks" widget: disk usage of the machine Hearth runs on.

use std::sync::Arc;

use serde_json::Value;

use crate::widgets::{Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("systemDisks", "System disks", "disk")
            .describe("How full each disk is on the machine Hearth runs on. In Docker, mount a drive to see it.")
            .size(2, 2)
            .refresh(60),
    );
    r.data.insert("systemDisks", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(c.st.machine.disks())
}
