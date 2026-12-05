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

// Turns the text from the socket into a command, any unknown or malformed message is an error.
pub fn parse(text: &str) -> Result<Command, serde_json::Error> {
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
        assert_eq!(samples.len(), 10);
        for sample in samples {
            let text = sample.to_string();
            assert!(parse(&text).is_ok(), "sample did not parse: {text}");
        }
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
}
