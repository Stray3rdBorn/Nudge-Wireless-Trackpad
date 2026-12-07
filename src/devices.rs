// file reading and writing
use std::fs;
// "not found" and friends
use std::io::{self, ErrorKind};
// file paths
use std::path::{Path, PathBuf};
// wall clock for "last seen"
use std::time::{SystemTime, UNIX_EPOCH};

// turns structs into JSON and back
use serde::{Deserialize, Serialize};
// the fingerprint maker
use sha2::{Digest, Sha256};

// same random helper the pairing uses
use crate::pairing::random_hex;

// one paired phone as saved on disk
#[derive(Serialize, Deserialize)]
pub struct Device {
    // short id, handy for removing a phone
    pub id: String,
    // whatever was typed on the phone
    pub name: String,
    // fingerprint of the token, never the token itself
    pub token_hash: String,
    // seconds since 1970
    pub last_seen: u64,
}

// where the list lives: %APPDATA%\nudge\devices.json
pub fn default_path() -> Option<PathBuf> {
    // Windows sets APPDATA for every user
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("nudge").join("devices.json"))
}

// reads the whole list
pub fn load(path: &Path) -> io::Result<Vec<Device>> {
    // try reading the file
    match fs::read_to_string(path) {
        // got text, a damaged file turns into an error here
        Ok(text) => serde_json::from_str(&text).map_err(io::Error::from),
        // no file yet just means no phones yet
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        // anything else is a real problem
        Err(error) => Err(error),
    }
}

// writes the whole list
fn save(path: &Path, devices: &[Device]) -> io::Result<()> {
    // make the folder on first run
    if let Some(folder) = path.parent() {
        // does nothing if it is already there
        fs::create_dir_all(folder)?;
    }
    // write to a side file first
    let temp = path.with_extension("tmp");
    // pretty JSON so it can be read by eye
    fs::write(&temp, serde_json::to_string_pretty(devices)?)?;
    // swap it in, so a crash can't leave half a file
    fs::rename(temp, path)
}

// SHA 256 of the token as hex
fn hash(token: &str) -> String {
    // hash the bytes, then print each one as two hex characters
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// current time in seconds
fn now() -> u64 {
    // a clock set before 1970 just gives 0
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

// strips junk from a typed name
fn clean(name: &str) -> String {
    // no control characters (they can mess with the terminal) and 32 characters at most
    let name: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
    // empty names get a default
    if name.trim().is_empty() {
        "phone".to_string()
    } else {
        name.trim().to_string()
    }
}

// saves a new phone and hands back its token
pub fn add(path: &Path, name: &str) -> io::Result<String> {
    // current list
    let mut devices = load(path)?;
    // 32 random bytes, only the phone keeps this
    let token = random_hex::<32>();
    // add the new entry
    devices.push(Device {
        // 4 random bytes is plenty for an id
        id: random_hex::<4>(),
        // tidied name
        name: clean(name),
        // only the fingerprint is stored
        token_hash: hash(&token),
        // seen right now
        last_seen: now(),
    });
    // write it out
    save(path, &devices)?;
    // give the token back
    Ok(token)
}

// is this token one of the paired phones
pub fn check(path: &Path, token: &str) -> io::Result<bool> {
    // read fresh every time, so removing a phone counts on its next connect
    let mut devices = load(path)?;
    // fingerprint what the phone sent
    let wanted = hash(token);
    // look for the same fingerprint
    let Some(device) = devices
        .iter_mut()
        .find(|device| device.token_hash == wanted)
    else {
        // unknown phone
        return Ok(false);
    };
    // update last seen
    device.last_seen = now();
    // keep it on disk
    save(path, &devices)?;
    // known phone
    Ok(true)
}

#[cfg(test)]
mod tests {
    // pull in everything above
    use super::*;

    // a throwaway file nobody else is using
    fn temp_file() -> PathBuf {
        // random folder name inside the system temp folder
        std::env::temp_dir()
            .join(format!("nudge-{}", random_hex::<8>()))
            .join("devices.json")
    }

    // token works, and is not written to disk
    #[test]
    fn stores_only_the_hash() {
        // fresh file
        let path = temp_file();
        // pair a phone
        let token = add(&path, "test").unwrap();
        // raw token must not appear in the file
        assert!(!fs::read_to_string(&path).unwrap().contains(&token));
        // right token passes
        assert!(check(&path, &token).unwrap());
        // wrong one fails
        assert!(!check(&path, "wrong").unwrap());
        // tidy up
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // broken file is an error, not an empty list
    #[test]
    fn damaged_file_is_an_error() {
        // fresh file
        let path = temp_file();
        // make its folder
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // write garbage
        fs::write(&path, "not json").unwrap();
        // loading must fail
        assert!(load(&path).is_err());
        // tidy up
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // control characters get dropped
    #[test]
    fn names_are_cleaned() {
        // escape character removed
        assert_eq!(clean("my\u{1b}phone"), "myphone");
        // blank becomes the default
        assert_eq!(clean("   "), "phone");
    }
}