use serde::Deserialize;

// Every command the phone can send. The "type" field in the JSON picks the variant.
// Whole numbers only for dx and dy, so a fractional value is rejected instead of rounded.
// Move is relative: dx and dy are pixels to the right and down from the current cursor position.
// Scroll counts mouse wheel notches: a positive dy scrolls down, a positive dx scrolls right.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Move { dx: i32, dy: i32 },
    Click { button: Button },
    Scroll { dx: i32, dy: i32 },
    Volume { action: VolumeAction },
    Media { action: MediaAction },
    // holds or lets go of the left button, used for dragging
    Drag { action: DragAction },
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Left,
    Right,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum VolumeAction {
    Up,
    Down,
    Mute,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

// start presses the left button down, end lets it go
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum DragAction {
    Start,
    End,
}

// the very first thing a phone has to say, kept apart from commands so a stranger can't sneak one in
#[derive(Debug, Deserialize, PartialEq)]
// the "type" field picks which kind of hello it is
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Hello {
    // brand new phone, shows the secret from the QR and says its name
    Pair { secret: String, name: String },
    // phone that paired before, just shows its token
    Login { token: String },
}

// Things a phone can ask the PC to do about paired phones.
// The server handles these itself, they never reach the input thread.
#[derive(Debug, Deserialize, PartialEq)]
// same trick as the commands, the "type" field picks the variant
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Manage {
    // send back the list of paired phones
    Devices,
    // remove any paired phone by its id
    Revoke { id: String },
    // drop this connection, the phone stays paired
    Disconnect,
    // unpair this phone and drop the connection
    Logout,
    // open a pairing window and send back a QR for another phone
    Pair,
}

// Turns the text from the socket into a command, any unknown or malformed message is an error.
pub fn parse(text: &str) -> Result<Command, serde_json::Error> {
    serde_json::from_str(text)
}

// same thing for the manage messages
pub fn parse_manage(text: &str) -> Result<Manage, serde_json::Error> {
    serde_json::from_str(text)
}

// same thing but for the hello
pub fn parse_hello(text: &str) -> Result<Hello, serde_json::Error> {
    // serde does all the checking
    serde_json::from_str(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    // One example of every command, the TypeScript types in web/src/messages.ts mirror this list.
    const SAMPLES: &str = include_str!("../contract/samples.json");

    #[test]
    fn every_sample_parses() {
        let samples: Vec<serde_json::Value> = serde_json::from_str(SAMPLES).unwrap();
        assert_eq!(samples.len(), 13
    );
        for sample in samples {
            let text = sample.to_string();
            assert!(parse(&text).is_ok(), "sample did not parse: {text}");
        }
    }

    // only start and end are known, anything else is refused
    #[test]
    fn drag_needs_a_known_action() {
        assert!(parse(r#"{"type":"drag","action":"start"}"#).is_ok());
        assert!(parse(r#"{"type":"drag","action":"hold"}"#).is_err());
    }

    #[test]
    fn move_keeps_its_numbers() {
        let command = parse(r#"{"type":"move","dx":12,"dy":-5}"#).unwrap();
        assert_eq!(command, Command::Move { dx: 12, dy: -5 });
    }

    #[test]
    fn media_names_use_snake_case() {
        let command = parse(r#"{"type":"media","action":"play_pause"}"#).unwrap();
        assert_eq!(
            command,
            Command::Media {
                action: MediaAction::PlayPause
            }
        );
    }

    #[test]
    fn unknown_type_is_rejected() {
        assert!(parse(r#"{"type":"shutdown"}"#).is_err());
    }

    #[test]
    fn fractional_move_is_rejected() {
        assert!(parse(r#"{"type":"move","dx":1.5,"dy":0}"#).is_err());
    }

    #[test]
    fn missing_field_is_rejected() {
        assert!(parse(r#"{"type":"move","dx":1}"#).is_err());
    }

    #[test]
    fn unknown_button_is_rejected() {
        assert!(parse(r#"{"type":"click","button":"middle"}"#).is_err());
    }

    #[test]
    fn plain_text_is_rejected() {
        assert!(parse("hello").is_err());
    }

     // one example of every manage message, the TypeScript types in web/src/messages.ts mirror this list
    const MANAGE_SAMPLES: &str = include_str!("../contract/manage_samples.json");

    #[test]
    fn every_manage_sample_parses() {
        let samples: Vec<serde_json::Value> = serde_json::from_str(MANAGE_SAMPLES).unwrap();
        assert_eq!(samples.len(), 5);
        for sample in samples {
            let text = sample.to_string();
            assert!(parse_manage(&text).is_ok(), "sample did not parse: {text}");
        }
    }

    // a manage message must never pass as a command, and the other way round
    #[test]
    fn manage_and_command_stay_apart() {
        let revoke = r#"{"type":"revoke","id":"a1b2c3d4"}"#;
        assert_eq!(
            parse_manage(revoke).unwrap(),
            Manage::Revoke {
                id: "a1b2c3d4".to_string()
            }
        );
        assert!(parse(revoke).is_err());
        assert!(parse_manage(r#"{"type":"click","button":"left"}"#).is_err());
        assert!(parse_hello(r#"{"type":"logout"}"#).is_err());
    }

    // revoke without an id is no revoke
    #[test]
    fn revoke_needs_an_id() {
        assert!(parse_manage(r#"{"type":"revoke"}"#).is_err());
        assert!(parse_manage(r#"{"type":"quit"}"#).is_err());
    }

    // a command must never pass as a hello, and the other way round
    #[test]
    fn hello_and_command_stay_apart() {
        // a real login
        let hello = r#"{"type":"login","token":"abc"}"#;
        // reads fine as a hello
        assert!(parse_hello(hello).is_ok());
        // but not as a command
        assert!(parse(hello).is_err());
        // and a click is no hello
        assert!(parse_hello(r#"{"type":"click","button":"left"}"#).is_err());
    }
}
