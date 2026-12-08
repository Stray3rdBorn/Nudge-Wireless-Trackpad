// quick yes or no checks, kept apart from the server so tests can run them without a socket
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::message::Command;

// busiest real sender is a 120 Hz phone with one move per frame, plus a few taps on top
const MAX_PER_SECOND: u32 = 130;
// biggest real message is the pair hello, about 230 bytes
pub const MAX_MESSAGE: usize = 256;
// one move covers a single frame, 400 pixels is way past any real swipe
const MAX_MOVE: i32 = 400;
// scroll is counted in wheel notches, a hard flick is a few per frame
const MAX_SCROLL: i32 = 10;

// only home network addresses get in, loopback and everything else is out
pub fn peer_ok(ip: IpAddr) -> bool {
    // is_private covers 10.x, 172.16 to 31.x and 192.168.x, and v6 never qualifies
    matches!(ip, IpAddr::V4(v4) if v4.is_private())
}

// the browser has to say the page came from this exact address, no origin at all is a no
pub fn origin_ok(origin: Option<&str>, expected: &str) -> bool {
    origin == Some(expected)
}

// true when a value sits between minus limit and plus limit
fn within(value: i32, limit: i32) -> bool {
    (-limit..=limit).contains(&value)
}

// move and scroll can't be huge, the other commands have nothing to measure
pub fn in_range(command: &Command) -> bool {
    match command {
        Command::Move { dx, dy } => within(*dx, MAX_MOVE) && within(*dy, MAX_MOVE),
        Command::Scroll { dx, dy } => within(*dx, MAX_SCROLL) && within(*dy, MAX_SCROLL),
        _ => true,
    }
}

// counts messages in one second windows
pub struct RateLimit {
    // when the current window began
    start: Instant,
    // messages seen in it so far
    count: u32,
}

impl RateLimit {
    pub fn new() -> Self {
        RateLimit {
            start: Instant::now(),
            count: 0,
        }
    }

    // "now" comes in from outside so tests can fake the clock
    pub fn allow(&mut self, now: Instant) -> bool {
        // a second has passed, fresh window
        if now.duration_since(self.start) >= Duration::from_secs(1) {
            self.start = now;
            self.count = 0;
        }
        self.count += 1;
        self.count <= MAX_PER_SECOND
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Button;
    use std::net::Ipv4Addr;

    // home network ranges pass
    #[test]
    fn private_addresses_pass() {
        assert!(peer_ok(Ipv4Addr::new(192, 168, 1, 20).into()));
        assert!(peer_ok(Ipv4Addr::new(10, 0, 0, 5).into()));
        assert!(peer_ok(Ipv4Addr::new(172, 16, 4, 4).into()));
    }

    // loopback, public, link local and v6 all fail
    #[test]
    fn everything_else_fails() {
        assert!(!peer_ok(Ipv4Addr::LOCALHOST.into()));
        assert!(!peer_ok(Ipv4Addr::new(8, 8, 8, 8).into()));
        assert!(!peer_ok(Ipv4Addr::new(169, 254, 1, 1).into()));
        assert!(!peer_ok(Ipv4Addr::new(100, 64, 0, 1).into()));
        assert!(!peer_ok("::1".parse().unwrap()));
        assert!(!peer_ok("fe80::1".parse().unwrap()));
    }

    // only the exact origin passes
    #[test]
    fn origin_must_match_exactly() {
        let me = "http://192.168.1.20:8787";
        assert!(origin_ok(Some(me), me));
        assert!(!origin_ok(None, me));
        assert!(!origin_ok(Some("null"), me));
        assert!(!origin_ok(Some("http://evil.com:8787"), me));
        assert!(!origin_ok(Some("https://192.168.1.20:8787"), me));
        assert!(!origin_ok(Some("http://192.168.1.20:9999"), me));
    }

    // the limits themselves are fine, one past them is not
    #[test]
    fn move_and_scroll_have_caps() {
        assert!(in_range(&Command::Move { dx: 400, dy: -400 }));
        assert!(!in_range(&Command::Move { dx: 401, dy: 0 }));
        assert!(!in_range(&Command::Move { dx: 0, dy: -401 }));
        assert!(in_range(&Command::Scroll { dx: 10, dy: -10 }));
        assert!(!in_range(&Command::Scroll { dx: 0, dy: 11 }));
        // the smallest possible number must not blow up
        assert!(!in_range(&Command::Move {
            dx: i32::MIN,
            dy: 0
        }));
        assert!(in_range(&Command::Click {
            button: Button::Left
        }));
    }

    // 130 pass, the 131st doesn't, a second later it starts over
    #[test]
    fn rate_limit_counts_per_second() {
        let mut limit = RateLimit::new();
        let start = Instant::now();
        for _ in 0..MAX_PER_SECOND {
            assert!(limit.allow(start));
        }
        assert!(!limit.allow(start));
        assert!(limit.allow(start + Duration::from_secs(1)));
    }
}