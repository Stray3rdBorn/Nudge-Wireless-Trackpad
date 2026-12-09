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
    let now = devices::now();
    println!("{:<10}{:<34}LAST SEEN", "ID", "NAME");
    for phone in phones {
        println!(
            "{:<10}{:<34}{}",
            phone.id,
            phone.name,
            devices::ago(now, phone.last_seen)
        );
    }
}

// removes one phone, a running server drops it on its next message or ping answer, so within 15 seconds
fn revoke(id: &str) {
    let path = devices_path();
    match devices::revoke(&path, id) {
        Ok(Some(name)) => println!("Revoked {name} ({id})."),
        Ok(None) => fail(format!(
            "No paired phone with id {id}. Run devices to see the ids."
        )),
        Err(error) => fail(format!("Could not update {}: {error}", path.display())),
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
    let pairing = if pair || paired.is_empty() {
        Pairing::open()
    } else {
        Pairing::closed()
    };
    // an open window has a secret to show
    if let Some(secret) = pairing.secret() {
        // the part after # never gets sent to a server by the browser
        let link = format!("http://{address}/#{secret}");
        match pairing::qr(&link) {
            Ok(code) => println!("Scan within 2 minutes to pair:\n{code}"),
            Err(error) => fail(format!("Could not draw the QR: {error}")),
        }
    }

    // bundle what the server needs
    let app = server::App::new(input, path, pairing, address);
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
        Some(Action::Revoke { id }) => revoke(&id),
    }
}
