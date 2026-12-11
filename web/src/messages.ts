// Every command the phone can send, mirrors the Command enum in src/message.rs.
// The "type" field tells the PC which command it is.
export type Command =
  | { type: "move"; dx: number; dy: number }
  | { type: "click"; button: "left" | "right" }
  | { type: "scroll"; dx: number; dy: number }
  | { type: "volume"; action: "up" | "down" | "mute" }
  | { type: "media"; action: "play_pause" | "next" | "previous" }
  | { type: "drag"; action: "start" | "end" };

// first message on every connection, mirrors the Hello enum in src/message.rs
export type Hello =
  // new phone
  | { type: "pair"; secret: string; name: string }
  // returning phone
  | { type: "login"; token: string };

// what the PC answers to a hello
export type Welcome =
  // pairing worked, here is the token to keep
  | { type: "paired"; token: string }
  // token accepted, already taken, or refused
  | { type: "welcome" | "Busy" | "Full" | "denied" };

// manage messages sent once the phone is in, mirrors the Manage enum in src/message.rs
export type Manage =
  // ask for the paired phones
  | { type: "devices" }
  // remove a phone from the list
  | { type: "revoke"; id: string }
  // drop the connection, the phone stays paired
  | { type: "disconnect" }
  // unpair this phone
  | { type: "logout" }
  // open a pairing window for another phone
  | { type: "pair" };

// one row of the paired phones list
export type Phone = {
  id: string;
  name: string;
  // connected right now
  online: boolean;
  // seconds since it left
  ago: number;
  // true for the phone looking at the list
  you: boolean;
};

// the JSON answers the PC sends to manage messages
export type Info =
  // the paired phones and the most the PC allows
  | { type: "devices"; phones: Phone[]; max: number }
  // QR for a new phone, modules is a string of 0 and 1 with size * size characters
  | { type: "pairing"; size: number; modules: string; expires: number }
  // the list is full so no QR
  | { type: "pairing_refused"; reason: "full"; max: number }
  // the PC is closing this connection and says why
  | {
      type: "bye";
      reason: "disconnected" | "replaced" | "revoked" | "logged_out";
    }
  // something went wrong on the PC
  | { type: "error"; message: string };
