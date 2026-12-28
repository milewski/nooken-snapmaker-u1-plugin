use nooken::{Event, Input, NoContribution, Plugin, Reply, contribution_ids, export_plugin};
use serde::Deserialize;

contribution_ids! {
    enum Command { OpenDashboard = "open-dashboard" }
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Reading {
    Unpaired,
    Connecting,
    Offline,
    Ready {
        printer_state: String,
        progress: Option<u8>,
        layer: Option<u32>,
        layers: Option<u32>,
        tool: Option<u8>,
        bed: Option<i16>,
    },
}

impl Reading {
    fn status(self) -> String {
        let Self::Ready {
            printer_state,
            progress,
            layer,
            layers,
            tool,
            bed,
        } = self
        else {
            return match self {
                Self::Unpaired => "Snapmaker U1 · Pair a printer",
                Self::Connecting => "Snapmaker U1 · Connecting",
                Self::Offline => "Snapmaker U1 · Printer offline",
                Self::Ready { .. } => unreachable!(),
            }
            .into();
        };
        let activity = match printer_state.as_str() {
            "printing" => "Printing",
            "paused" => "Paused",
            "complete" => "Print complete",
            "error" => "Print error",
            "cancelled" => "Print cancelled",
            "not ready" => "Printer starting",
            _ => "Ready",
        };
        let mut line = format!("Snapmaker U1 · {activity}");
        if matches!(printer_state.as_str(), "printing" | "paused") {
            if let Some(progress) = progress {
                line.push_str(&format!(" {progress}%"));
            }
            if let Some(layer) = layer {
                line.push_str(&format!(" · Layer {layer}"));
                if let Some(layers) = layers {
                    line.push_str(&format!("/{layers}"));
                }
            }
            if let Some(tool) = tool {
                line.push_str(&format!(" · T{tool}"));
            }
        } else if let Some(bed) = bed {
            line.push_str(&format!(" · Bed {bed} °C"));
        }
        line.chars().take(80).collect()
    }
}

struct Snapmaker;

impl Plugin for Snapmaker {
    type Command = Command;
    type Viewer = NoContribution;

    fn on_event(input: Input<'_, Command, NoContribution>) -> Option<Reply> {
        match input.event {
            Event::Command(Command::OpenDashboard) => Some(Reply::new().open_local_page()),
            Event::LocalResponse { body } => {
                let reading = body
                    .as_deref()
                    .and_then(|body| serde_json::from_str::<Reading>(body).ok());
                let status = reading.map_or_else(
                    || "Snapmaker U1 · Start the companion".into(),
                    Reading::status,
                );
                Some(Reply::new().status(status))
            }
            _ => None,
        }
    }
}

export_plugin!(Snapmaker);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply(event: Event<'_, Command, NoContribution>) -> serde_json::Value {
        let input = Input {
            event,
            locale: None,
            metrics: None,
        };
        serde_json::to_value(Snapmaker::on_event(input).unwrap()).unwrap()
    }

    #[test]
    fn active_print_and_missing_companion() {
        assert_eq!(reply(Event::LocalResponse {
            body: Some(r#"{"state":"ready","printer_state":"printing","layer":7,"layers":20,"progress":35,"tool":2}"#.into()),
        }), json!({"status":"Snapmaker U1 · Printing 35% · Layer 7/20 · T2"}));
        assert_eq!(
            reply(Event::LocalResponse { body: None }),
            json!({"status":"Snapmaker U1 · Start the companion"})
        );
    }

    #[test]
    fn command_opens_the_declared_page() {
        assert_eq!(
            reply(Event::Command(Command::OpenDashboard)),
            json!({"open_local_page":true})
        );
    }
}
