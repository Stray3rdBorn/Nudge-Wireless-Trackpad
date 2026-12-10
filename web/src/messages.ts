// Every command the phone can send, mirrors the Command enum in src/message.rs.
// The "type" field tells the PC which command it is.
export type Command =
  | { type: "move"; dx: number; dy: number }
  | { type: "click"; button: "left" | "right" }
  | { type: "scroll"; dx: number; dy: number }
  | { type: "volume"; action: "up" | "down" | "mute" }
  | { type: "media"; action: "play_pause" | "next" | "previous" }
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
  | { type: "welcome" | "busy" | "denied" };
