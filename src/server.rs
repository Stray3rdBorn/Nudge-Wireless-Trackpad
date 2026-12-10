// socket address types for the caller id
use std::net::SocketAddr;
// where devices.json lives
use std::path::PathBuf;
// shared ownership and the channel to the input thread
use std::sync::{Arc, mpsc::Sender};
// timeouts and clocks
use std::time::{Duration, Instant};

// web server pieces
use axum::{
    // maps addresses to functions
    Router,
    // raw bytes, needed for the ping
    body::Bytes,
    extract::{
        // who is calling, address wise
        ConnectInfo,
        // the incoming request, used by the gate
        Request,
        // hands shared data to a handler
        State,
        // websocket types
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    // status codes, addresses, headers
    http::{HeaderMap, StatusCode, Uri, header},
    // the gate every request walks through
    middleware::{self, Next},
    // things a handler can send back
    response::{IntoResponse, Response},
    // GET routes
    routing::get,
};
// bakes files into the exe
use rust_embed::RustEmbed;
// a lock that works with async code
use tokio::sync::Mutex;
// timer that ticks on a schedule
use tokio::time::interval_at;

// saved phones
use crate::devices;
// the yes or no checks
use crate::guard::{self, MAX_MESSAGE, RateLimit};
// hello and command parsing
use crate::message::{self, Command, DragAction, Hello, Manage};
// pairing window
use crate::pairing::Pairing;

// a silent connection gets this long to say hello
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
// how often the phone gets asked "still there?"
const PING_EVERY: Duration = Duration::from_secs(15);
// nothing heard for this long and the phone is cut loose
const DEAD_AFTER: Duration = Duration::from_secs(30);
// how often the device list is checked for a revoked phone
const RECHECK_EVERY: Duration = Duration::from_secs(30);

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
    // the only origin a browser is allowed to connect from, like http://192.168.1.20:8787
    origin: String,
}

impl App {
    // builds the shared state
    pub fn new(
        input: Sender<Command>,
        devices: PathBuf,
        pairing: Pairing,
        address: SocketAddr,
    ) -> Self {
        // wrap the changing bits in locks
        App {
            input,
            devices,
            pairing: Mutex::new(pairing),
            slot: Arc::new(Mutex::new(())),
            origin: format!("http://{address}"),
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
        // every request walks through the gate first, page files included
        .layer(middleware::from_fn(only_home_network))
        // Arc lets every connection share one App
        .with_state(Arc::new(app))
}

// turns away anyone who isn't on the home network, loopback included
async fn only_home_network(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if !guard::peer_ok(peer.ip()) {
        println!("turned away {}", peer.ip());
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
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
async fn ws_handler(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
) -> Response {
    // browsers always fill this in, scripts and other sites show up wrong or empty
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if !guard::origin_ok(origin, &app.origin) {
        // debug format so odd characters can't mess with the terminal
        println!("turned away a connection with origin {origin:?}");
        return StatusCode::FORBIDDEN.into_response();
    }
    socket
        // anything bigger than a real message is cut off before it gets buffered
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        // once upgraded, hand it over
        .on_upgrade(move |socket| handle_socket(socket, app))
}

// sends a small {"type": ...} note to the phone
async fn tell(socket: &mut WebSocket, kind: &str) {
    // build the JSON
    let text = serde_json::json!({ "type": kind }).to_string();
    // if the phone already left, nothing to do
    let _ = socket.send(Message::text(text)).await;
}

// checks the hello, gives back the phone's id when it may come in
async fn greet(socket: &mut WebSocket, app: &App, hello: Hello) -> Option<String> {
    // new phone or returning one
    match hello {
        // new phone
        Hello::Pair { secret, name } => {
            // check the secret, the lock is dropped right after this line
            let good = app.pairing.lock().await.try_secret(&secret, Instant::now());
            // wrong, expired or already used
            if !good {
                return None;
            }
            // save the phone and get its id and token
            match devices::add(&app.devices, &name) {
                Ok((id, token)) => {
                    // the only time the token is ever sent out
                    let text = serde_json::json!({ "type": "paired", "token": token }).to_string();
                    // only counts if the token actually reached the phone
                    socket.send(Message::text(text)).await.ok().map(|_| id)
                }
                Err(error) => {
                    eprintln!("Could not save the phone: {error}");
                    None
                }
            }
        }
        // returning phone
        Hello::Login { token } => match devices::check(&app.devices, &token) {
            // known
            Ok(Some(id)) => {
                tell(socket, "welcome").await;
                Some(id)
            }
            // unknown
            Ok(None) => None,
            // list can't be read
            Err(error) => {
                eprintln!("Could not read the device list: {error}");
                None
            }
        },
    }
}

// still on the list? a list that can't be read counts as no
fn still_listed(app: &App, id: &str) -> bool {
    match devices::is_listed(&app.devices, id) {
        Ok(listed) => listed,
        Err(error) => {
            eprintln!("Could not read the device list: {error}");
            false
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
        return;
    };

    // check who this is
    let Some(id) = greet(&mut socket, &app, hello).await else {
        tell(&mut socket, "denied").await;
        println!("refused a phone");
        return;
    };

    // from here on the phone is trusted
    println!("phone connected");

    // counts messages per second
    let mut limit = RateLimit::new();
    // true while the left button is held down for a drag, it must never outlive the connection
    let mut dragging = false;
    // last time anything at all came in from the phone
    let mut heard = Instant::now();
    // devices.json as it looked a moment ago, any change means it's worth a reread
    let mut list_stamp = devices::modified(&app.devices);
    // first ping and first recheck are due after a full interval, not right away
    let mut ping = interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
    let mut recheck = interval_at(tokio::time::Instant::now() + RECHECK_EVERY, RECHECK_EVERY);

    // waits on the phone, the ping timer and the recheck timer, whichever fires first
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                // closed, broken or too big, all the same
                let Some(Ok(message)) = incoming else { break };

                // any sign of life counts, pings included
                let now = Instant::now();
                heard = now;

                // too many messages in a second, cut it off
                if !limit.allow(now) {
                    println!("phone is flooding, dropped");
                    break;
                }

                // checking the file's date is cheap, reading it only happens when the date moved
                let stamp = devices::modified(&app.devices);
                if stamp != list_stamp {
                    list_stamp = stamp;
                    if !still_listed(&app, &id) {
                        println!("phone was revoked, dropped");
                        break;
                    }
                }

                match message {
                    // commands come as text
                    Message::Text(text) => {
                        // parse and carry out
                        let reply = match message::parse(text.as_str()) {
                            // good command, sane numbers
                            Ok(command) if guard::in_range(&command) => {
                                // Moves and scrolls arrive dozens of times a second, printing them would flood the terminal.
                                if !matches!(command, Command::Move { .. } | Command::Scroll { .. }) {
                                    println!("{command:?}");
                                }
                                                                // remember the button state so it can be let go if the phone vanishes
                                if let Command::Drag { action } = &command {
                                    dragging = matches!(action, DragAction::Start);
                                }
                                // A failed send means the input thread has stopped, so nothing can be carried out.
                                if app.input.send(command).is_ok() {
                                    "ok"
                                } else {
                                    "input unavailable"
                                }
                            }
                            // good shape but a move or scroll way too big
                            Ok(_) => {
                                println!("refused: move or scroll out of range");
                                "invalid command"
                            }
                            // bad command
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
                    // phone said bye
                    Message::Close(_) => break,
                    // Binary data and pings are not part of the protocol.
                    _ => {}
                }
            }
            _ = ping.tick() => {
                // nothing for 30 seconds, the phone is gone even if the connection looks open
                if heard.elapsed() >= DEAD_AFTER {
                    println!("phone stopped answering, dropped");
                    break;
                }
                // a live browser answers with a pong on its own
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
            _ = recheck.tick() => {
                // safety net for a revoke that slipped between two messages
                if !still_listed(&app, &id) {
                    println!("phone was revoked, dropped");
                    break;
                }
            }
        }
    }

        // a phone that leaves mid drag would leave the mouse button stuck down
    if dragging {
        println!("let go of a held mouse button");
        let _ = app.input.send(Command::Drag {
            action: DragAction::End,
        });
    }

    // slot frees itself right after this
    println!("Phone disconnected.");
}
