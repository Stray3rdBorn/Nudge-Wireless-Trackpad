mod input; // handles the mouse and keyboard input, and runs in a separate thread
mod message; // parses the text messages from the phone into commands, and formats the replies
mod server; // handles the HTTP and WebSocket server logic

// The server listens on this port, and the phone connects to it
use std::net::{IpAddr, SocketAddr};
// hardcoded port
const PORT: u16 = 8787;

// tokio's asynce main, where the server is started, and the input thread is started
#[tokio::main]
async fn main() {
    // Only the local network address is used, so the server is not reachable from the internet
    let ip = match local_ip_address::local_ip() {
        Ok(IpAddr::V4(ip)) if ip.is_private() => ip,
        _ => {
            // if the local network address is not found, print an error and exit 
            eprintln!("No local network address found. Connect to wifi and try again.");
            std::process::exit(1);
        }
    };

    // Opens the connection to the mouse and keyboard before anything listens for the phone.
    let input = match input::start() {
        Ok(input) => input,
        Err(error) => {
            // if the mouse and keyboard cannot be controlled, print an error and exit
            eprintln!("Could not start mouse and keyboard control: {error}");
            std::process::exit(1);
        }
    };

    // the address is the local network address and the hardcoded port, e.g. 192.168.1.100:8787
    let address = SocketAddr::new(IpAddr::V4(ip), PORT);
    // TCP socket starts listening for connections
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("Could not listen on {address}: {error}");
            std::process::exit(1);
        }
    };
    // tell the user that the server is running, and where to open it on the phone
    println!("Nudge is running. Open http://{address} on the phone.");

    // the server is started, and runs until the phone disconnects or a read fails
    if let Err(error) = axum::serve(listener, server::router(input)).await {
        eprintln!("Server stopped: {error}");
        std::process::exit(1);
    }
}
