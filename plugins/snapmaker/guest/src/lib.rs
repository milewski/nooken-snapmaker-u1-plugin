use nooken::{Event, Input, NoContribution, Plugin, Reply, contribution_ids, export_plugin};

contribution_ids! {
    enum Command { OpenDashboard = "open-dashboard" }
}

struct Snapmaker;

impl Plugin for Snapmaker {
    type Command = Command;
    type Viewer = NoContribution;

    fn on_event(input: Input<'_, Command, NoContribution>) -> Option<Reply> {
        match input.event {
            Event::Command(Command::OpenDashboard) => Some(Reply::new().open_local_page()),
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
    fn command_opens_the_declared_page() {
        assert_eq!(
            reply(Event::Command(Command::OpenDashboard)),
            json!({"open_local_page":true})
        );
    }
}
