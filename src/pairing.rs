// clock that only moves forward, good for expiry
use std::time::{Duration, Instant};

// the QR renderer that packs two rows into one line of text
use qrcode::{QrCode, render::unicode::Dense1x2};

// the secret dies after 2 minutes
const LIFETIME: Duration = Duration::from_secs(120);
// 5 wrong guesses and pairing shuts
const MAX_WRONG: u8 = 5;

// makes random bytes and writes them as hex text
pub fn random_hex<const N: usize>() -> String {
    // N random bytes from the secure generator
    let bytes: [u8; N] = rand::random();
    // each byte becomes two hex characters, all glued together
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// one pairing window
pub struct Pairing {
    // None means the window is closed
    secret: Option<String>,
    // when the secret was made
    created: Instant,
    // wrong guesses so far
    wrong: u8,
}

impl Pairing {
    // a window nobody can pair through
    pub fn closed() -> Self {
        // no secret, so every try fails
        Pairing {
            secret: None,
            created: Instant::now(),
            wrong: 0,
        }
    }

    // a fresh window with a new 32 byte secret
    pub fn open() -> Self {
        // start from closed and just drop a secret in
        Pairing {
            secret: Some(random_hex::<32>()),
            ..Self::closed()
        }
    }

    // the secret, only needed to build the QR link
    pub fn secret(&self) -> Option<&str> {
        // borrow the text instead of copying it
        self.secret.as_deref()
    }

    // checks a guess, "now" is passed in so tests can fake time
    pub fn try_secret(&mut self, guess: &str, now: Instant) -> bool {
        // closed window, nothing to check
        let Some(secret) = &self.secret else {
            return false;
        };
        // too old
        if now.duration_since(self.created) > LIFETIME {
            // throw the secret away
            self.secret = None;
            // and refuse
            return false;
        }
        // right guess
        if secret == guess {
            // works once only
            self.secret = None;
            // let the phone in
            return true;
        }
        // wrong guess, count it
        self.wrong += 1;
        // hit the limit
        if self.wrong >= MAX_WRONG {
            // shut the window
            self.secret = None;
        }
        // refuse
        false
    }
}

// draws a link as a QR made of text blocks
pub fn qr(link: &str) -> Result<String, qrcode::types::QrError> {
    // turn the link into QR squares
    let code = QrCode::new(link)?;
    // colours are swapped because terminals are usually dark
    Ok(code
        .render::<Dense1x2>()
        .dark_color(Dense1x2::Light)
        .light_color(Dense1x2::Dark)
        .build())
}

#[cfg(test)]
mod tests {
    // pull in everything above
    use super::*;

    // right secret works, then never again
    #[test]
    fn secret_works_once() {
        // fresh window
        let mut pairing = Pairing::open();
        // copy the secret out
        let secret = pairing.secret().unwrap().to_string();
        // first go passes
        assert!(pairing.try_secret(&secret, Instant::now()));
        // second go fails
        assert!(!pairing.try_secret(&secret, Instant::now()));
    }

    // late guesses fail
    #[test]
    fn secret_expires() {
        // fresh window
        let mut pairing = Pairing::open();
        // copy the secret out
        let secret = pairing.secret().unwrap().to_string();
        // pretend it is one second past the limit
        let late = Instant::now() + LIFETIME + Duration::from_secs(1);
        // refused
        assert!(!pairing.try_secret(&secret, late));
    }

    // 5 misses lock out even the right secret
    #[test]
    fn five_wrong_tries_close_it() {
        // fresh window
        let mut pairing = Pairing::open();
        // copy the secret out
        let secret = pairing.secret().unwrap().to_string();
        // miss 5 times
        for _ in 0..MAX_WRONG {
            // every miss is refused
            assert!(!pairing.try_secret("nope", Instant::now()));
        }
        // the real one is too late now
        assert!(!pairing.try_secret(&secret, Instant::now()));
    }
}