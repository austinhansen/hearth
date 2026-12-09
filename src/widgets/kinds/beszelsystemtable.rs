//! The "beszelSystemTable" widget: every Beszel system in a sortable table.
//! Ported from Homarr's widgets/src/beszel-system-table. Rows open the system's charts.

use crate::widgets::{Opt, Registry, WidgetDef};

use super::beszelsystemgrid::{METRIC_OPTIONS, status_filter, systems_data};

pub fn register(r: &mut Registry) {
    let columns: Vec<&str> = METRIC_OPTIONS.iter().map(|(k, _)| *k).collect();
    r.add(
        WidgetDef::new("beszelSystemTable", "Beszel systems (table)", "server")
            .describe("Every system Beszel monitors in a sortable table, with status at a glance.")
            .integrations(&["beszel"])
            .size(1, 1)
            .refresh(30)
            .opt(Opt::multi_select(
                "columns",
                "Columns",
                &columns,
                &[
                    ("showCpu", "CPU"),
                    ("showMemory", "Memory"),
                    ("showDisk", "Disk"),
                    ("showGpu", "GPU"),
                    ("showLoadAvg", "Load average"),
                    ("showNet", "Network"),
                    ("showTemp", "Temperature"),
                    ("showBattery", "Battery"),
                    ("showServices", "Services"),
                    ("showUptime", "Uptime"),
                    ("showAgent", "Agent version"),
                ],
            ))
            .opt(status_filter())
            .opt(Opt::switch(
                "fahrenheit",
                "Temperature in Fahrenheit",
                false,
            ))
            .opt(Opt::select(
                "sortBy",
                "Sort by",
                "name",
                &[
                    ("name", "System"),
                    ("cpu", "CPU"),
                    ("memory", "Memory"),
                    ("disk", "Disk"),
                    ("gpu", "GPU"),
                    ("loadAvg", "Load average"),
                    ("netBytes", "Network"),
                    ("temp", "Temperature"),
                    ("services", "Services"),
                    ("uptime", "Uptime"),
                    ("agentVersion", "Agent version"),
                ],
            ))
            .opt(Opt::select(
                "sortDirection",
                "Sort direction",
                "asc",
                &[("asc", "Ascending"), ("desc", "Descending")],
            ))
            .opts(Opt::table_layout()),
    );
    r.data
        .insert("beszelSystemTable", |c| Box::pin(systems_data(c)));
    r.actions.insert("beszelSystemTable", |c, p| {
        Box::pin(super::beszelsystemstats::chart_action(c, p))
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn defaults_show_every_column() {
        let d = crate::widgets::REGISTRY.def("beszelSystemTable").unwrap();
        let o = d.resolve_options(&serde_json::json!({}));
        assert_eq!(o["columns"].as_array().unwrap().len(), 11);
        assert_eq!(o["sortBy"], "name");
    }
}
