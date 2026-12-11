// typing commands into the running window
mod console;
// saved phones
mod devices;
// yes or no checks
mod guard;
// mouse and keyboard
mod input;
// message shapes
mod message;
// pairing window and QR
mod pairing;
// web server
mod server;

// address types
use std::net::{IpAddr, SocketAddr};
// file paths
use std::path::PathBuf;
// shared ownership of the app
use std::sync::Arc;

// command line reader
use clap::{Parser, Subcommand};
// pairing window
use pairing::Pairing;

// port the server listens on
const PORT: u16 = 8787;

// the whole command line
#[derive(Parser)]
struct Cli {
    // which subcommand was typed, none at all means a plain start (double clicking the exe)
    #[command(subcommand)]
    command: Option<Action>,
}

// every subcommand (the /// lines show up in --help)
#[derive(Subcommand)]
enum Action {
    /// Run the server
    Start {
        /// Show a pairing QR even if a phone is already paired
        #[arg(long)]
        pair: bool,
    },
    /// Show the paired phones
    Devices,
    /// Remove a paired phone, the id comes from the devices list
    Revoke {
        /// Id of the phone to remove
        id: String,
        /// Skip the question and remove it right away
        #[arg(long)]
        yes: bool,
    },
}

// prints a problem and quits
fn fail(message: String) -> ! {
    // goes to the error output
    eprintln!("{message}");
    // non zero means something went wrong
    std::process::exit(1);
}

// where devices.json lives, no point going on without it
fn devices_path() -> PathBuf {
    devices::default_path()
        .unwrap_or_else(|| fail("APPDATA is not set, no place to keep paired phones.".to_string()))
}

// prints the phones as a little table
fn list() {
    let path = devices_path();
    let phones = devices::load(&path)
        .unwrap_or_else(|error| fail(format!("Could not read {}: {error}", path.display())));
    if phones.is_empty() {
        println!("No paired phones.");
        return;
    }
    println!("{}", devices::table(&phones));
}

// asks a question and only a y counts as a yes
fn confirm(question: &str) -> bool {
    println!("{question} Type y to confirm.");
    let mut answer = String::new();
    // a closed input or an error reads as no
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

// removes one phone, a running server drops it on its next message or recheck, so within 30 seconds
fn revoke(id: &str, yes: bool) {
    let path = devices_path();
    let phones = devices::load(&path)
        .unwrap_or_else(|error| fail(format!("Could not read {}: {error}", path.display())));
    // the name goes into the question so it is clear what is about to go
    let Some(phone) = phones.iter().find(|phone| phone.id == id) else {
        fail(format!(
            "No paired phone with id {id}. Run devices to see the ids."
        ));
    };
    if !yes && !confirm(&format!("Remove {} ({})?", phone.name, phone.id)) {
        println!("Cancelled.");
        return;
    }
    match devices::revoke(&path, id) {
        Ok(Some(name)) => println!("Revoked {name} ({id})."),
        Ok(None) => fail(format!("{id} was already gone.")),
        Err(error) => fail(format!("Could not update {}: {error}", path.display())),
    }
}

// waits until the program is told to stop, from Ctrl+C or from closing the window
async fn wait_for_exit() {
    #[cfg(windows)]
    {
        // closing the console window is a different signal from Ctrl+C on Windows
        let mut close = tokio::signal::windows::ctrl_close().expect("could not watch window close");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = close.recv() => {}
        }
    }
    #[cfg(not(windows))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

// runs the server
async fn start(pair: bool) {
    // Only the local network address is used, so the server is not reachable from the internet.
    let ip = match local_ip_address::local_ip() {
        // a home network style address
        Ok(IpAddr::V4(ip)) if ip.is_private() => ip,
        // anything else is a no
        _ => fail("No local network address found. Connect to wifi and try again.".to_string()),
    };

    let path = devices_path();
    // load once now so a damaged file stops everything early
    let paired = match devices::load(&path) {
        Ok(paired) => paired,
        // say which file is broken
        Err(error) => fail(format!("Could not read {}: {error}", path.display())),
    };

    // a hard kill can leave phones marked active, nobody is connected at startup so reset them without touching last seen
    if let Err(error) = devices::offline_all(&path, false) {
        fail(format!("Could not update {}: {error}", path.display()));
    }

    // Opens the connection to the mouse and keyboard before anything listens for the phone.
    let input = match input::start() {
        Ok(input) => input,
        Err(error) => fail(format!(
            "Could not start mouse and keyboard control: {error}"
        )),
    };

    // ip plus port
    let address = SocketAddr::new(IpAddr::V4(ip), PORT);
    // claim the port
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        // probably taken already
        Err(error) => fail(format!("Could not listen on {address}: {error}")),
    };

    // tell where the page is
    println!("Nudge is running. Open http://{address} on the phone.");

    // open pairing if asked, or if nobody is paired yet
    let full = paired.len() >= devices::MAX_PHONES;
    let pairing = if (pair || paired.is_empty()) && !full {
        Pairing::open()
    } else {
        Pairing::closed()
    };
    // asked for a QR but there is no room
    if pair && full {
        println!(
            "Paired phone limit ({}) reached, remove a phone first.",
            devices::MAX_PHONES
        );
    }
    // an open window has a secret to show
    if let Some(secret) = pairing.secret() {
        // the part after # never gets sent to a server by the browser
        let link = format!("http://{address}/#{secret}");
        match pairing::qr(&link) {
            Ok(code) => println!("Scan within 2 minutes to pair:\n{code}"),
            Err(error) => fail(format!("Could not draw the QR: {error}")),
        }
    }

    println!("Type help for commands.");

    // bundle what the server needs
    let app = Arc::new(server::App::new(input, path, pairing, address));
    // the window starts listening to typed commands
    console::start(app.clone());
    // Ctrl+C or closing the window saves the leave time of a connected phone first
    let watcher = app.clone();
    tokio::spawn(async move {
        wait_for_exit().await;
        watcher.shutdown();
        std::process::exit(0);
    });
    // the connect info version hands every request the caller's address, the gate needs it
    let service = server::router(app).into_make_service_with_connect_info::<SocketAddr>();
    // serve until stopped
    if let Err(error) = axum::serve(listener, service).await {
        fail(format!("Server stopped: {error}"));
    }
}

// starts the async runtime and picks what to run
#[tokio::main]
async fn main() {
    match Cli::parse().command {
        // no subcommand, same as start without the pair flag
        None => start(false).await,
        Some(Action::Start { pair }) => start(pair).await,
        Some(Action::Devices) => list(),
        Some(Action::Revoke { id, yes }) => revoke(&id, yes),
    }
}
