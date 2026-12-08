// where devices.json lives
use std::path::PathBuf;
// shared ownership and the channel to the input thread
use std::sync::{Arc, mpsc::Sender};
// timeout and "now"
use std::time::{Duration, Instant};

// web server pieces
use axum::{
    // maps addresses to functions
    Router,
    extract::{
        // hands shared data to a handler
        State,
        // websocket types
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    // status codes, addresses, headers
    http::{StatusCode, Uri, header},
    // things a handler can send back
    response::{IntoResponse, Response},
    // GET routes
    routing::get,
};
// bakes files into the exe
use rust_embed::RustEmbed;
// a lock that works with async code
use tokio::sync::Mutex;

// hello and command parsing
use crate::message::{self, Command, Hello};
// pairing window
use crate::pairing::Pairing;
// saved phones
use crate::devices;

// a silent connection gets this long to say hello
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

// The built phone page is compiled into the program, so Nudge stays a single file.
#[derive(RustEmbed)]
// folder that Vite builds into
#[folder = "web/dist"]
struct Page;

// everything a connection needs
pub struct App {
    // way into the input thread
    input: Sender<Command>,
    // path of devices.json
    devices: PathBuf,
    // pairing window, locked so two phones can't use the secret together
    pairing: Mutex<Pairing>,
    // whoever holds this is the one connected phone
    slot: Arc<Mutex<()>>,
}

impl App {
    // builds the shared state
    pub fn new(input: Sender<Command>, devices: PathBuf, pairing: Pairing) -> Self {
        // wrap the changing bits in locks
        App {
            input,
            devices,
            pairing: Mutex::new(pairing),
            slot: Arc::new(Mutex::new(())),
        }
    }
}

// sets up the routes
pub fn router(app: App) -> Router {
    // start empty
    Router::new()
        // live connection
        .route("/ws", get(ws_handler))
        // Any other address is looked up in the embedded page files.
        .fallback(static_file)
        // Arc lets every connection share one App
        .with_state(Arc::new(app))
}

// serves the phone page
async fn static_file(uri: Uri) -> Response {
    // drop the leading slash
    let path = uri.path().trim_start_matches('/');
    // The bare address opens the page itself.
    let path = if path.is_empty() { "index.html" } else { path };

    // look inside the exe
    match Page::get(path) {
        // found it
        Some(file) => {
            // The browser needs the right content type to run the script and apply the styles.
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            // header plus file bytes
            ([(header::CONTENT_TYPE, mime.to_string())], file.data).into_response()
        }
        // no such file
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// turns a normal request into a websocket
async fn ws_handler(State(app): State<Arc<App>>, socket: WebSocketUpgrade) -> Response {
    // once upgraded, hand it over
    socket.on_upgrade(move |socket| handle_socket(socket, app))
}

// sends a small {"type": ...} note to the phone
async fn tell(socket: &mut WebSocket, kind: &str) {
    // build the JSON
    let text = serde_json::json!({ "type": kind }).to_string();
    // if the phone already left, nothing to do
    let _ = socket.send(Message::text(text)).await;
}

// checks the hello, true means the phone may come in
async fn greet(socket: &mut WebSocket, app: &App, hello: Hello) -> bool {
    // new phone or returning one
    match hello {
        // new phone
        Hello::Pair { secret, name } => {
            // check the secret, the lock is dropped right after this line
            let good = app.pairing.lock().await.try_secret(&secret, Instant::now());
            // wrong, expired or already used
            if !good {
                // stay out
                return false;
            }
            // save the phone and get its token
            match devices::add(&app.devices, &name) {
                // saved
                Ok(token) => {
                    // the only time the token is ever sent out
                    let text = serde_json::json!({ "type": "paired", "token": token }).to_string();
                    // true only if it actually went through
                    socket.send(Message::text(text)).await.is_ok()
                }
                // disk trouble
                Err(error) => {
                    // show it on the PC
                    eprintln!("Could not save the phone: {error}");
                    // stay out
                    false
                }
            }
        }
        // returning phone
        Hello::Login { token } => {
            // look the token up
            match devices::check(&app.devices, &token) {
                // known
                Ok(true) => {
                    // say come in
                    tell(socket, "welcome").await;
                    // let it in
                    true
                }
                // unknown
                Ok(false) => false,
                // list can't be read
                Err(error) => {
                    // show it on the PC
                    eprintln!("Could not read the device list: {error}");
                    // stay out
                    false
                }
            }
        }
    }
}

// one connection from start to end
async fn handle_socket(mut socket: WebSocket, app: Arc<App>) {
    // wait for the first message, but not forever
    let first = tokio::time::timeout(HELLO_TIMEOUT, socket.recv()).await;
    // it has to be text, arriving in time
    let Ok(Some(Ok(Message::Text(text)))) = first else {
        return;
    };
    // and it has to be a hello, commands don't count here
    let Ok(hello) = message::parse_hello(text.as_str()) else {
        return;
    };

    // grab the one phone slot, held until this function ends
    let Ok(_slot) = app.slot.clone().try_lock_owned() else {
        // someone else is on, the pairing secret stays unused
        tell(&mut socket, "busy").await;
        // hang up
        return;
    };

    // check who this is
    if !greet(&mut socket, &app, hello).await {
        // tell the phone no
        tell(&mut socket, "denied").await;
        // note it on the PC
        println!("refused a phone");
        // hang up
        return;
    }

    // from here on the phone is trusted
    println!("phone connected");

    // Runs until the phone closes the connection or a read fails.
    while let Some(Ok(message)) = socket.recv().await {
        // sort by kind
        match message {
            // commands come as text
            Message::Text(text) => {
                // parse and carry out
                let reply = match message::parse(text.as_str()) {
                    // good command
                    Ok(command) => {
                        // Moves and scrolls arrive dozens of times a second, printing them would flood the terminal.
                        if !matches!(command, Command::Move { .. } | Command::Scroll { .. }) {
                            // print the rest
                            println!("{command:?}");
                        }
                        // A failed send means the input thread has stopped, so nothing can be carried out.
                        if app.input.send(command).is_ok() {
                            // all good
                            "ok"
                        } else {
                            // input thread is gone
                            "input unavailable"
                        }
                    }
                    // bad command
                    Err(error) => {
                        // The detail stays on the PC, the phone only learns that the command was refused.
                        println!("refused: {error}");
                        // short answer
                        "invalid command"
                    }
                };
                // A failed send means the phone is gone.
                if socket.send(Message::text(reply)).await.is_err() {
                    // stop listening
                    break;
                }
            }
            // phone said bye
            Message::Close(_) => break,
            // Binary data and pings are not part of the protocol.
            _ => {}
        }
    }

    // slot frees itself right after this
    println!("phone disconnected");
}