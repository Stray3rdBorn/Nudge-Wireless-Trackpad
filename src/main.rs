// saved phones
mod devices;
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

// command line reader
use clap::{Parser, Subcommand};
// pairing window
use pairing::Pairing;

// port the server listens on
const PORT: u16 = 8787;

// the whole command line
#[derive(Parser)]
struct Cli {
    // which subcommand was typed
    #[command(subcommand)]
    command: Action,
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
}

// prints a problem and quits
fn fail(message: String) -> ! {
    // goes to the error output
    eprintln!("{message}");
    // non zero means something went wrong
    std::process::exit(1);
}

// starts the async runtime and runs main inside it
#[tokio::main]
async fn main() {
    // read what was typed, only "start" exists for now
    let Action::Start { pair } = Cli::parse().command;

    // Only the local network address is used, so the server is not reachable from the internet.
    let ip = match local_ip_address::local_ip() {
        // a home network style address
        Ok(IpAddr::V4(ip)) if ip.is_private() => ip,
        // anything else is a no
        _ => fail("No local network address found. Connect to wifi and try again.".to_string()),
    };

    // find the folder for the device list
    let Some(path) = devices::default_path() else {
        // can't go on without it
        fail("APPDATA is not set, no place to keep paired phones.".to_string());
    };
    // load once now so a damaged file stops everything early
    let paired = match devices::load(&path) {
        // all good
        Ok(paired) => paired,
        // say which file is broken
        Err(error) => fail(format!("Could not read {}: {error}", path.display())),
    };

    // Opens the connection to the mouse and keyboard before anything listens for the phone.
    let input = match input::start() {
        // ready
        Ok(input) => input,
        // not available
        Err(error) => fail(format!(
            "Could not start mouse and keyboard control: {error}"
        )),
    };

    // ip plus port
    let address = SocketAddr::new(IpAddr::V4(ip), PORT);
    // claim the port
    let listener = match tokio::net::TcpListener::bind(address).await {
        // got it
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
        // draw it
        match pairing::qr(&link) {
            // show the QR
            Ok(code) => println!("Scan within 2 minutes to pair:\n{code}"),
            // drawing failed
            Err(error) => fail(format!("Could not draw the QR: {error}")),
        }
    }

    // bundle what the server needs
    let app = server::App::new(input, path, pairing);
    // serve until stopped
    if let Err(error) = axum::serve(listener, server::router(app)).await {
        // report why it stopped
        fail(format!("Server stopped: {error}"));
    }
}