// file reading and writing
use std::fs;
// "not found" and friends
use std::io::{self, ErrorKind};
// file paths
use std::path::{Path, PathBuf};
// wall clock for "last seen" and the file's modified time
use std::time::{SystemTime, UNIX_EPOCH};

// turns structs into JSON and back
use serde::{Deserialize, Serialize};
// the fingerprint maker
use sha2::{Digest, Sha256};

// same random helper the pairing uses
use crate::pairing::random_hex;

// last seen only gets written when it's older than this, fewer writes means less chance to clash with revoke
const SEEN_EVERY: u64 = 60;

// one paired phone as saved on disk
#[derive(Serialize, Deserialize)]
pub struct Device {
    // short id, handy for removing a phone
    pub id: String,
    // whatever was typed on the phone
    pub name: String,
    // fingerprint of the token, never the token itself
    pub token_hash: String,
    // seconds since 1970, updated at login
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
pub fn now() -> u64 {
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

// saves a new phone, gives back its id and its token
pub fn add(path: &Path, name: &str) -> io::Result<(String, String)> {
    // current list
    let mut devices = load(path)?;
    // 32 random bytes, only the phone keeps this
    let token = random_hex::<32>();
    // 4 random bytes is plenty for an id
    let id = random_hex::<4>();
    // add the new entry
    devices.push(Device {
        id: id.clone(),
        // tidied name
        name: clean(name),
        // only the fingerprint is stored
        token_hash: hash(&token),
        // seen right now
        last_seen: now(),
    });
    // write it out
    save(path, &devices)?;
    // both are needed by the caller
    Ok((id, token))
}

// finds the phone this token belongs to and gives back its id
pub fn check(path: &Path, token: &str) -> io::Result<Option<String>> {
    // read fresh every time, so a removed phone is gone on its next connect
    let mut devices = load(path)?;
    // fingerprint what the phone sent
    let wanted = hash(token);
    // look for the same fingerprint
    let Some(device) = devices
        .iter_mut()
        .find(|device| device.token_hash == wanted)
    else {
        // unknown phone
        return Ok(None);
    };
    // copy the id out before touching anything
    let id = device.id.clone();
    let current = now();
    // only write when the old value is stale
    if current.saturating_sub(device.last_seen) > SEEN_EVERY {
        device.last_seen = current;
        save(path, &devices)?;
    }
    Ok(Some(id))
}

// is this phone still on the list
pub fn is_listed(path: &Path, id: &str) -> io::Result<bool> {
    Ok(load(path)?.iter().any(|device| device.id == id))
}

// when the file was last changed, a cheap way to notice edits without reading it
pub fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

// removes a phone, gives back its name or None when the id isn't there
pub fn revoke(path: &Path, id: &str) -> io::Result<Option<String>> {
    let mut devices = load(path)?;
    // position instead of retain, so the name is still at hand for the message
    let Some(spot) = devices.iter().position(|device| device.id == id) else {
        return Ok(None);
    };
    let gone = devices.remove(spot);
    save(path, &devices)?;
    Ok(Some(gone.name))
}

// "5 min ago" style text, both times are seconds since 1970
pub fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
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
        let path = temp_file();
        let (id, token) = add(&path, "test").unwrap();
        // raw token must not appear in the file
        assert!(!fs::read_to_string(&path).unwrap().contains(&token));
        // right token gives the id back
        assert_eq!(check(&path, &token).unwrap(), Some(id));
        // wrong one gives nothing
        assert_eq!(check(&path, "wrong").unwrap(), None);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // broken file is an error, not an empty list
    #[test]
    fn damaged_file_is_an_error() {
        let path = temp_file();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not json").unwrap();
        assert!(load(&path).is_err());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // control characters get dropped
    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean("my\u{1b}phone"), "myphone");
        assert_eq!(clean("   "), "phone");
    }

    // revoke removes the right phone, the token stops working, a wrong id changes nothing
    #[test]
    fn revoke_removes_the_phone() {
        let path = temp_file();
        let (id, token) = add(&path, "old phone").unwrap();
        let (other_id, other_token) = add(&path, "new phone").unwrap();
        assert_eq!(revoke(&path, "nope").unwrap(), None);
        assert_eq!(revoke(&path, &id).unwrap(), Some("old phone".to_string()));
        assert!(!is_listed(&path, &id).unwrap());
        assert_eq!(check(&path, &token).unwrap(), None);
        // the other phone is untouched
        assert!(is_listed(&path, &other_id).unwrap());
        assert_eq!(check(&path, &other_token).unwrap(), Some(other_id));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // a login right after pairing must not rewrite the file
    #[test]
    fn fresh_last_seen_is_not_rewritten() {
        let path = temp_file();
        let (_, token) = add(&path, "test").unwrap();
        let before = modified(&path);
        check(&path, &token).unwrap();
        assert_eq!(modified(&path), before);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    // the text for each range
    #[test]
    fn ago_reads_naturally() {
        assert_eq!(ago(1000, 990), "just now");
        assert_eq!(ago(1000, 700), "5 min ago");
        assert_eq!(ago(100_000, 100_000 - 7300), "2 h ago");
        assert_eq!(ago(1_000_000, 1_000_000 - 200_000), "2 d ago");
        // a clock that jumped backwards must not underflow
        assert_eq!(ago(10, 500), "just now");
    }
}