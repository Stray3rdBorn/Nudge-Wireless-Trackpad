// shared ownership of the app
use std::sync::Arc;
// the keyboard is read on its own thread because reading blocks
use std::thread;

// channel from that thread into the async side
use tokio::sync::mpsc;

use crate::devices;
use crate::pairing;
use crate::server::{App, Kick};

// something waiting for a yes before it happens
enum Pending {
    Revoke { id: String, name: String },
    Disconnect,
    Quit,
}

// the list printed by help
const HELP: &str = "Commands:
  devices        show the paired phones
  revoke <id>    remove a paired phone
  pair           show a new pairing QR
  disconnect     drop the connected phone, it stays paired
  help           show this list
  quit           stop Nudge";

// starts listening to what gets typed into the window
pub fn start(app: Arc<App>) {
    let (sender, lines) = mpsc::unbounded_channel::<String>();

    // plain thread, read_line waits for the keyboard and would freeze an async task
    thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match std::io::stdin().read_line(&mut line) {
                // 0 bytes or an error means the input is closed, nothing more will come
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    // the receiver is gone only when the program is ending
                    if sender.send(line.clone()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    tokio::spawn(run(app, lines));
}

// handles one typed line after another
async fn run(app: Arc<App>, mut lines: mpsc::UnboundedReceiver<String>) {
    // set while a question is waiting for its answer
    let mut pending: Option<Pending> = None;

    while let Some(line) = lines.recv().await {
        let line = line.trim();

        // the next line is the answer to a question, anything but y cancels
        if let Some(action) = pending.take() {
            if line.eq_ignore_ascii_case("y") || line.eq_ignore_ascii_case("yes") {
                confirmed(&app, action);
            } else {
                println!("Cancelled.");
            }
            continue;
        }

        let mut words = line.split_whitespace();
        // an empty line does nothing
        let Some(command) = words.next() else {
            continue;
        };

        match command {
            "help" => println!("{HELP}"),
            "devices" => match app.list() {
                Ok(phones) if phones.is_empty() => println!("No paired phones."),
                Ok(phones) => println!("{}", devices::table(&phones)),
                Err(error) => println!("Could not read the paired phones: {error}"),
            },
            "revoke" => {
                let Some(id) = words.next() else {
                    println!("Usage: revoke <id>, the ids are in the devices list.");
                    continue;
                };
                // the name goes into the question so it is clear what is about to go
                match app.list() {
                    Ok(phones) => match phones.iter().find(|phone| phone.id == id) {
                        Some(phone) => {
                            println!("Remove {} ({})? Type y to confirm.", phone.name, phone.id);
                            pending = Some(Pending::Revoke {
                                id: phone.id.clone(),
                                name: phone.name.clone(),
                            });
                        }
                        None => println!("No paired phone with id {id:?}."),
                    },
                    Err(error) => println!("Could not read the paired phones: {error}"),
                }
            }
            "pair" => match app.open_pairing().await {
                Ok(link) => match pairing::qr(&link) {
                    Ok(code) => println!("Scan within 2 minutes to pair:\n{code}"),
                    Err(error) => println!("Could not draw the QR: {error}"),
                },
                Err(error) => println!("{error}"),
            },
            "disconnect" => {
                if app.active_id().is_some() {
                    println!("Disconnect the connected phone? It stays paired. Type y to confirm.");
                    pending = Some(Pending::Disconnect);
                } else {
                    println!("No phone is connected.");
                }
            }
            "quit" => {
                println!("Stop Nudge? Type y to confirm.");
                pending = Some(Pending::Quit);
            }
            // debug format so odd characters can't mess with the terminal
            other => println!("Unknown command {other:?}. Type help for the list."),
        }
    }
}

// carries out what was just confirmed
fn confirmed(app: &App, action: Pending) {
    match action {
        Pending::Revoke { id, name } => match app.revoke(&id) {
            Ok(Some(_)) => println!("Removed {name} ({id})."),
            Ok(None) => println!("{name} was already gone."),
            Err(error) => println!("Could not remove {name}: {error}"),
        },
        Pending::Disconnect => {
            if app.kick(Kick::Disconnect) {
                println!("Disconnected.");
            } else {
                println!("No phone is connected anymore.");
            }
        }
        Pending::Quit => {
            // saves the leave time of a connected phone before the program ends
            app.shutdown();
            println!("Nudge stopped.");
            std::process::exit(0);
        }
    }
}
