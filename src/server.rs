use std::sync::mpsc::Sender;

use axum::{
    Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::RustEmbed;

use crate::message::{self, Command};

// The built phone page is compiled into the program, so Nudge stays a single file.
#[derive(RustEmbed)]
#[folder = "web/dist"]
struct Page;

// The sender is the way into the input thread, every connection gets its own copy.
pub fn router(input: Sender<Command>) -> Router {
    Router::new()
        .route("/ws", get(ws_handler))
        // Any other address is looked up in the embedded page files.
        .fallback(static_file)
        .with_state(input)
}

async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    // The bare address opens the page itself.
    let path = if path.is_empty() { "index.html" } else { path };

    match Page::get(path) {
        Some(file) => {
            // The browser needs the right content type to run the script and apply the styles.
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.to_string())], file.data).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ws_handler(State(input): State<Sender<Command>>, socket: WebSocketUpgrade) -> Response {
    socket.on_upgrade(move |socket| handle_socket(socket, input))
}

async fn handle_socket(mut socket: WebSocket, input: Sender<Command>) {
    println!("phone connected");

    // Runs until the phone closes the connection or a read fails.
    while let Some(Ok(message)) = socket.recv().await {
        match message {
            Message::Text(text) => {
                let reply = match message::parse(text.as_str()) {
                    Ok(command) => {
                        // Moves and scrolls arrive dozens of times a second, printing them would flood the terminal.
                        if !matches!(command, Command::Move { .. } | Command::Scroll { .. }) {
                            println!("{command:?}");
                        }
                        // A failed send means the input thread has stopped, so nothing can be carried out.
                        if input.send(command).is_ok() {
                            "ok"
                        } else {
                            "input unavailable"
                        }
                    }
                    Err(error) => {
                        // The detail stays on the PC, the phone only learns that the command was refused.
                        println!("refused: {error}");
                        "invalid command"
                    }
                };
                // A failed send means the phone is gone.
                if socket.send(Message::text(reply)).await.is_err() {
                    break;
                }
            }
            Message::Close(_) => break,
            // Binary data and pings are not part of the protocol.
            _ => {}
        }
    }

    println!("phone disconnected");
}
