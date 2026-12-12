// errors and the Display trait for them
use std::fmt;
use std::io;
// socket address types for the caller id
use std::net::SocketAddr;
// where devices.json lives
use std::path::PathBuf;
// shared ownership, a lock for quick sync use, and the channel to the input thread
use std::sync::{
    Arc, Mutex as StdMutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};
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
// async lock, and the channel used to push a phone off from outside its own connection
use tokio::sync::{Mutex, OwnedMutexGuard, mpsc};
// timer that ticks on a schedule
use tokio::time::interval_at;

// saved phones
use crate::devices;
// the yes or no checks
use crate::guard::{self, MAX_MESSAGE, RateLimit};
// hello, command and manage parsing
use crate::message::{self, Command, DragAction, Hello, Manage};
// pairing window and QR
use crate::pairing::{self, Pairing};

// a silent connection gets this long to say hello
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
// how often the phone gets asked "still there?"
const PING_EVERY: Duration = Duration::from_secs(15);
// nothing heard for this long and the phone is cut loose
const DEAD_AFTER: Duration = Duration::from_secs(30);
// how often the device list is checked for a revoked phone
const RECHECK_EVERY: Duration = Duration::from_secs(30);
// how long a phone coming back waits for its own stale connection to let go
const TAKEOVER_WAIT: Duration = Duration::from_secs(2);

// The built phone page is compiled into the program, so Nudge stays a single file.
#[derive(RustEmbed)]
// folder that Vite builds into
#[folder = "web/dist"]
struct Page;

// why a connected phone is being pushed off
#[derive(Clone, Copy)]
pub enum Kick {
    // asked for from the PC window or by the phone itself, the phone stays paired
    Disconnect,
    // the same phone connected again, this is the old connection
    Replaced,
    // the phone was removed from the paired list
    Revoked,
}

impl Kick {
    // the word the phone page and the log use for it
    fn reason(self) -> &'static str {
        match self {
            Kick::Disconnect => "Disconnected",
            Kick::Replaced => "Replaced",
            Kick::Revoked => "Revoked",
        }
    }
}

// why a pairing window could not be opened
pub enum PairError {
    // already as many phones as allowed
    Full,
    // the list could not be read
    Io(String),
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PairError::Full => write!(
                f,
                "Paired phone limit ({}) reached, remove a phone first.",
                devices::MAX_PHONES
            ),
            PairError::Io(error) => write!(f, "Could not read the paired phones: {error}"),
        }
    }
}

// the phone that is connected right now
struct Current {
    id: String,
    // a way to tell its connection to leave
    kick: mpsc::UnboundedSender<Kick>,
}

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
    // who holds the slot, so the PC window can push that phone off
    current: StdMutex<Option<Current>>,
    // true while the left button is held down for a drag, it must never outlive the connection or the program
    held: AtomicBool,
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
            current: StdMutex::new(None),
            held: AtomicBool::new(false),
        }
    }

    // a poisoned lock only means another thread panicked, the data inside is still fine
    fn current(&self) -> MutexGuard<'_, Option<Current>> {
        self.current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // all paired phones
    pub fn list(&self) -> io::Result<Vec<devices::Device>> {
        devices::load(&self.devices)
    }

    // id of the phone connected right now, if any
    pub fn active_id(&self) -> Option<String> {
        self.current().as_ref().map(|current| current.id.clone())
    }

    // pushes the connected phone off, true when there was one
    pub fn kick(&self, why: Kick) -> bool {
        match self.current().as_ref() {
            Some(current) => current.kick.send(why).is_ok(),
            None => false,
        }
    }

    // pushes a specific phone off, only if it is the connected one
    fn kick_id(&self, id: &str, why: Kick) -> bool {
        match self.current().as_ref() {
            Some(current) if current.id == id => current.kick.send(why).is_ok(),
            _ => false,
        }
    }

    // removes a phone from the list and drops it right away if it is connected
    pub fn revoke(&self, id: &str) -> io::Result<Option<String>> {
        let name = devices::revoke(&self.devices, id)?;
        if name.is_some() {
            self.kick_id(id, Kick::Revoked);
        }
        Ok(name)
    }

    // opens a fresh pairing window, gives back the link the QR has to carry
    pub async fn open_pairing(&self) -> Result<String, PairError> {
        match devices::is_full(&self.devices) {
            Ok(false) => {}
            Ok(true) => return Err(PairError::Full),
            Err(error) => return Err(PairError::Io(error.to_string())),
        }
        let mut pairing = self.pairing.lock().await;
        // a new window replaces the old one, so only the newest secret works
        *pairing = Pairing::open();
        let secret = pairing.secret().unwrap_or_default();
        // the part after # never gets sent to a server by the browser
        Ok(format!("{}/#{}", self.origin, secret))
    }
    // let go of the left button if a drag is still held, so it isn't left pressed
    fn release_drag(&self) -> bool {
        // swap reads and clears in one step, so only one caller ever lets go
        let held = self.held.swap(false, Ordering::SeqCst);
        if held {
            println!("let go of a held mouse button");
            // a failed send means the input thread has stopped, nothing is left to release
            let _ = self.input.send(Command::Drag {
                action: DragAction::End,
            });
        }
        held
    }

    // called when the program is stopping, every connected phone gets its leave time saved
    pub fn shutdown(&self) {
        // a drag still held when the program stops would leave the button pressed
        if self.release_drag() {
            // the input thread needs a moment to carry it out before the program exits
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Err(error) = devices::offline_all(&self.devices, true) {
            eprintln!("Could not save the last seen times: {error}");
        }
    }
}

// sets up the routes
pub fn router(app: Arc<App>) -> Router {
    // start empty
    Router::new()
        // live connection
        .route("/ws", get(ws_handler))
        // Any other address is looked up in the embedded page files.
        .fallback(static_file)
        // every request walks through the gate first, page files included
        .layer(middleware::from_fn(only_home_network))
        // every connection shares the same App
        .with_state(app)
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

// tells the phone why it is being disconnected, so the page can show the right message
async fn say_bye(socket: &mut WebSocket, reason: &str) {
    let text = serde_json::json!({ "type": "bye", "reason": reason }).to_string();
    let _ = socket.send(Message::text(text)).await;
}

// the no answer, and a line on the PC
async fn deny(socket: &mut WebSocket) {
    tell(socket, "denied").await;
    println!("refused a phone");
}

// checks the hello, gives back the phone's id and the slot when it may come in
async fn admit(
    socket: &mut WebSocket,
    app: &App,
    hello: Hello,
) -> Option<(String, OwnedMutexGuard<()>)> {
    match hello {
        // new phone
        Hello::Pair { secret, name } => {
            // a new phone never pushes anyone off, so a busy slot means busy and the secret stays unused
            let Ok(slot) = app.slot.clone().try_lock_owned() else {
                tell(socket, "Busy").await;
                return None;
            };
            // a full list also leaves the secret unused
            match devices::is_full(&app.devices) {
                Ok(false) => {}
                Ok(true) => {
                    tell(socket, "Full").await;
                    return None;
                }
                Err(error) => {
                    eprintln!("Could not read the device list: {error}");
                    deny(socket).await;
                    return None;
                }
            }
            // check the secret, the lock is dropped right after this line
            let good = app.pairing.lock().await.try_secret(&secret, Instant::now());
            // wrong, expired or already used
            if !good {
                deny(socket).await;
                return None;
            }
            // save the phone and get its id and token
            match devices::add(&app.devices, &name) {
                Ok(Some((id, token))) => {
                    // the only time the token is ever sent out
                    let text = serde_json::json!({ "type": "paired", "token": token }).to_string();
                    // only counts if the token actually reached the phone
                    socket.send(Message::text(text)).await.ok()?;
                    Some((id, slot))
                }
                // somebody else took the last place a moment ago
                Ok(None) => {
                    tell(socket, "Full").await;
                    None
                }
                Err(error) => {
                    eprintln!("Could not save the phone: {error}");
                    deny(socket).await;
                    None
                }
            }
        }
        // returning phone
        Hello::Login { token } => {
            // the token tells who this is, nothing is written yet
            let id = match devices::check(&app.devices, &token) {
                Ok(Some(id)) => id,
                Ok(None) => {
                    deny(socket).await;
                    return None;
                }
                Err(error) => {
                    eprintln!("Could not read the device list: {error}");
                    deny(socket).await;
                    return None;
                }
            };
            let slot = match app.slot.clone().try_lock_owned() {
                Ok(slot) => slot,
                Err(_) => {
                    // the same phone coming back pushes its own stale connection off, any other phone waits
                    if !app.kick_id(&id, Kick::Replaced) {
                        tell(socket, "Busy").await;
                        return None;
                    }
                    // the old connection needs a moment to say bye and let go of the slot
                    match tokio::time::timeout(TAKEOVER_WAIT, app.slot.clone().lock_owned()).await {
                        Ok(slot) => slot,
                        Err(_) => {
                            tell(socket, "Busy").await;
                            return None;
                        }
                    }
                }
            };
            tell(socket, "welcome").await;
            Some((id, slot))
        }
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

// what goes back to the phone after one message
enum Reply {
    // a short plain answer like ok
    Plain(&'static str),
    // an answer that is JSON, built on the fly
    Json(String),
    // say bye with this reason and close
    Bye(&'static str),
}

// a JSON error note for the manage messages
fn error_reply(message: &str) -> Reply {
    Reply::Json(serde_json::json!({ "type": "error", "message": message }).to_string())
}

// the paired phones as the page wants them
fn devices_reply(app: &App, me: &str) -> Reply {
    match devices::load(&app.devices) {
        Ok(list) => {
            let current = devices::now();
            let phones: Vec<_> = list
                .iter()
                .map(|device| {
                    serde_json::json!({
                        "id": device.id,
                        "name": device.name,
                        "online": device.online,
                        // seconds since the phone left, the PC does the maths so a wrong phone clock can't matter
                        "ago": current.saturating_sub(device.last_seen),
                        "you": device.id == me,
                    })
                })
                .collect();
            Reply::Json(
                serde_json::json!({ "type": "devices", "phones": phones, "max": devices::MAX_PHONES })
                    .to_string(),
            )
        }
        Err(error) => {
            eprintln!("Could not read the device list: {error}");
            error_reply("Could not read the paired phones")
        }
    }
}

// a pairing window plus its QR, for another phone to scan
async fn pair_reply(app: &App) -> Reply {
    let link = match app.open_pairing().await {
        Ok(link) => link,
        Err(PairError::Full) => {
            return Reply::Json(
                serde_json::json!({ "type": "pairing_refused", "reason": "full", "max": devices::MAX_PHONES })
                    .to_string(),
            );
        }
        Err(PairError::Io(error)) => {
            eprintln!("Could not read the device list: {error}");
            return error_reply("Could not read the paired phones");
        }
    };
    match pairing::qr_modules(&link) {
        Ok((size, modules)) => Reply::Json(
            serde_json::json!({
                "type": "pairing",
                "size": size,
                "modules": modules,
                "expires": pairing::LIFETIME.as_secs(),
            })
            .to_string(),
        ),
        Err(error) => {
            eprintln!("Could not draw the QR: {error}");
            error_reply("Could not draw the QR")
        }
    }
}

// carries out one manage message from the connected phone
async fn manage_reply(app: &App, me: &str, manage: Manage) -> Reply {
    match manage {
        Manage::Devices => devices_reply(app, me),
        Manage::Revoke { id } => {
            // removing yourself is the same as logging out
            if id == me {
                return log_out(app, me);
            }
            match app.revoke(&id) {
                // the fresh list shows the phone is gone
                Ok(_) => devices_reply(app, me),
                Err(error) => {
                    eprintln!("Could not update the device list: {error}");
                    error_reply("Could not remove that phone")
                }
            }
        }
        Manage::Disconnect => Reply::Bye("Disconnected"),
        Manage::Logout => log_out(app, me),
        Manage::Pair => pair_reply(app).await,
    }
}

// unpairs the phone that asked, its connection closes after the bye
fn log_out(app: &App, me: &str) -> Reply {
    match devices::revoke(&app.devices, me) {
        Ok(_) => {
            println!("phone logged out");
            Reply::Bye("Logged Out")
        }
        Err(error) => {
            eprintln!("Could not update the device list: {error}");
            error_reply("Could not log out")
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

    // check who this is, the slot stays held until this function ends
    let Some((id, _slot)) = admit(&mut socket, &app, hello).await else {
        return;
    };

    // from here on the phone is trusted, and anyone on the PC can push it off through this channel
    let (kick, mut kicks) = mpsc::unbounded_channel();
    *app.current() = Some(Current {
        id: id.clone(),
        kick,
    });
    if let Err(error) = devices::set_online(&app.devices, &id) {
        eprintln!("Could not save the phone as active: {error}");
    }
    println!("phone connected");

    session(&mut socket, &app, &id, &mut kicks).await;

    // the phone is gone, this is the moment last seen shows, and the slot frees itself right after
    *app.current() = None;
    if let Err(error) = devices::set_offline(&app.devices, &id) {
        eprintln!("Could not save the last seen time: {error}");
    }
    println!("Phone disconnected.");
}

// everything that happens while a trusted phone is connected
async fn session(
    socket: &mut WebSocket,
    app: &App,
    id: &str,
    kicks: &mut mpsc::UnboundedReceiver<Kick>,
) {
    // counts messages per second
    let mut limit = RateLimit::new();
    // last time anything at all came in from the phone
    let mut heard = Instant::now();
    // devices.json as it looked a moment ago, any change means it's worth a reread
    let mut list_stamp = devices::modified(&app.devices);
    // first ping and first recheck are due after a full interval, not right away
    let mut ping = interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
    let mut recheck = interval_at(tokio::time::Instant::now() + RECHECK_EVERY, RECHECK_EVERY);

    // waits on the phone, the PC side pushes, and the two timers, whichever fires first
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
                    if !still_listed(app, id) {
                        println!("phone was revoked, dropped");
                        say_bye(socket, "Revoked").await;
                        break;
                    }
                }

                match message {
                    // commands and manage messages come as text
                    Message::Text(text) => {
                        let reply = match message::parse(text.as_str()) {
                            // good command, sane numbers
                            Ok(command) if guard::in_range(&command) => {
                                // Moves and scrolls arrive dozens of times a second, printing them would flood the terminal.
                                if !matches!(command, Command::Move { .. } | Command::Scroll { .. }) {
                                    println!("{command:?}");
                                }
                                // remember the button state so it can be let go if the phone vanishes
                                if let Command::Drag { action } = &command {
                                                                        app.held
                                        .store(matches!(action, DragAction::Start), Ordering::SeqCst);
                                }
                                // A failed send means the input thread has stopped, so nothing can be carried out.
                                if app.input.send(command).is_ok() {
                                    Reply::Plain("ok")
                                } else {
                                    Reply::Plain("input unavailable")
                                }
                            }
                            // good shape but a move or scroll way too big
                            Ok(_) => {
                                println!("refused: move or scroll out of range");
                                Reply::Plain("invalid command")
                            }
                            // not a command, maybe a manage message
                            Err(command_error) => match message::parse_manage(text.as_str()) {
                                Ok(manage) => manage_reply(app, id, manage).await,
                                Err(_) => {
                                    // The detail stays on the PC, the phone only learns that the command was refused.
                                    println!("refused: {command_error}");
                                    Reply::Plain("invalid command")
                                }
                            },
                        };
                        match reply {
                            Reply::Plain(answer) => {
                                // A failed send means the phone is gone.
                                if socket.send(Message::text(answer)).await.is_err() {
                                    break;
                                }
                            }
                            Reply::Json(answer) => {
                                if socket.send(Message::text(answer)).await.is_err() {
                                    break;
                                }
                            }
                            Reply::Bye(reason) => {
                                say_bye(socket, reason).await;
                                break;
                            }
                        }
                    }
                    // phone said bye
                    Message::Close(_) => break,
                    // Binary data and pings are not part of the protocol.
                    _ => {}
                }
            }
            // the PC window or another connection wants this phone gone
            Some(why) = kicks.recv() => {
                println!("phone was {}, dropped", why.reason());
                say_bye(socket, why.reason()).await;
                break;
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
                if !still_listed(app, id) {
                    println!("phone was revoked, dropped");
                    say_bye(socket, "Revoked").await;
                    break;
                }
            }
        }
    }
    // let go of the left button if the phone left mid drag
    app.release_drag();
}
