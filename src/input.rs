use std::sync::mpsc::{self, Sender};
use std::thread;

use enigo::{Axis, Coordinate, Direction, Enigo, InputError, Key, Keyboard, Mouse, Settings};

use crate::message::{Button, Command, MediaAction, VolumeAction};

// Starts the thread that owns the connection to the keyboard and mouse.
// Commands go in through the returned sender and are carried out one at a time, in order.
pub fn start() -> Result<Sender<Command>, String> {
    let (sender, receiver) = mpsc::channel::<Command>();
    // Reports whether the input connection could be opened, before start returns.
    let (ready_sender, ready_receiver) = mpsc::channel::<Result<(), String>>();

    thread::spawn(move || {
        // The connection is created inside the thread, so it never has to move between threads.
        let mut enigo = match Enigo::new(&Settings::default()) {
            Ok(enigo) => {
                let _ = ready_sender.send(Ok(()));
                enigo
            }
            Err(error) => {
                let _ = ready_sender.send(Err(error.to_string()));
                return;
            }
        };

        // Ends when every sender is dropped, which happens when the program shuts down.
        while let Ok(command) = receiver.recv() {
            if let Err(error) = apply(&mut enigo, command) {
                // One failed command must not stop the ones after it.
                eprintln!("input failed: {error}");
            }
        }
    });

    ready_receiver
        .recv()
        .map_err(|_| "input thread stopped before it was ready".to_string())??;
    Ok(sender)
}

// Carries out one command on the real mouse or keyboard.
fn apply(enigo: &mut Enigo, command: Command) -> Result<(), InputError> {
    match command {
        // Relative means the numbers are added to the current cursor position.
        Command::Move { dx, dy } => enigo.move_mouse(dx, dy, Coordinate::Rel),
        Command::Click { button } => enigo.button(mouse_button(&button), Direction::Click),
        Command::Scroll { dx, dy } => {
            // A zero scroll is skipped, so a purely vertical gesture sends nothing sideways.
            if dy != 0 {
                enigo.scroll(dy, Axis::Vertical)?;
            }
            if dx != 0 {
                enigo.scroll(dx, Axis::Horizontal)?;
            }
            Ok(())
        }
        Command::Volume { action } => enigo.key(volume_key(&action), Direction::Click),
        Command::Media { action } => enigo.key(media_key(&action), Direction::Click),
    }
}

fn mouse_button(button: &Button) -> enigo::Button {
    match button {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
    }
}

fn volume_key(action: &VolumeAction) -> Key {
    match action {
        VolumeAction::Up => Key::VolumeUp,
        VolumeAction::Down => Key::VolumeDown,
        VolumeAction::Mute => Key::VolumeMute,
    }
}

fn media_key(action: &MediaAction) -> Key {
    match action {
        MediaAction::PlayPause => Key::MediaPlayPause,
        MediaAction::Next => Key::MediaNextTrack,
        MediaAction::Previous => Key::MediaPrevTrack,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_map_to_the_matching_mouse_button() {
        assert_eq!(mouse_button(&Button::Left), enigo::Button::Left);
        assert_eq!(mouse_button(&Button::Right), enigo::Button::Right);
    }

    #[test]
    fn volume_actions_map_to_the_volume_keys() {
        assert_eq!(volume_key(&VolumeAction::Up), Key::VolumeUp);
        assert_eq!(volume_key(&VolumeAction::Down), Key::VolumeDown);
        assert_eq!(volume_key(&VolumeAction::Mute), Key::VolumeMute);
    }

    #[test]
    fn media_actions_map_to_the_media_keys() {
        assert_eq!(media_key(&MediaAction::PlayPause), Key::MediaPlayPause);
        assert_eq!(media_key(&MediaAction::Next), Key::MediaNextTrack);
        assert_eq!(media_key(&MediaAction::Previous), Key::MediaPrevTrack);
    }
}
