// Every command the phone can send, mirrors the Command enum in src/message.rs.
// The "type" field tells the PC which command it is.
export type Command =
  | { type: "move"; dx: number; dy: number }
  | { type: "click"; button: "left" | "right" }
  | { type: "scroll"; dx: number; dy: number }
  | { type: "volume"; action: "up" | "down" | "mute" }
  | { type: "media"; action: "play_pause" | "next" | "previous" };
