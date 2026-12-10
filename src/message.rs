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

// Turns the text from the socket into a command, any unknown or malformed message is an error.
pub fn parse(text: &str) -> Result<Command, serde_json::Error> {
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
        assert_eq!(samples.len(), 12);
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
