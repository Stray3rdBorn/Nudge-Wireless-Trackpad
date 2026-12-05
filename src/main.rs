mod input;
mod message;
mod server;

use std::net::{IpAddr, SocketAddr};

const PORT: u16 = 8787;

#[tokio::main]
async fn main() {
    // Only the local network address is used, so the server is not reachable from the internet.
    let ip = match local_ip_address::local_ip() {
        Ok(IpAddr::V4(ip)) if ip.is_private() => ip,
        _ => {
            eprintln!("No local network address found. Connect to wifi and try again.");
            std::process::exit(1);
        }
    };

    // Opens the connection to the mouse and keyboard before anything listens for the phone.
    let input = match input::start() {
        Ok(input) => input,
        Err(error) => {
            eprintln!("Could not start mouse and keyboard control: {error}");
            std::process::exit(1);
        }
    };

    let address = SocketAddr::new(IpAddr::V4(ip), PORT);
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("Could not listen on {address}: {error}");
            std::process::exit(1);
        }
    };

    println!("Nudge is running. Open http://{address} on the phone.");

    if let Err(error) = axum::serve(listener, server::router(input)).await {
        eprintln!("Server stopped: {error}");
        std::process::exit(1);
    }
}
