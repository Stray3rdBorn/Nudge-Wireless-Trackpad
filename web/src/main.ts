// Brings in the Command type from messages.ts, so the compiler knows what messages are allowed
import type { Command } from "./messages";

// Grabs the status text element from the HTML to update it ("connecting", "connected", etc.)
const status = document.querySelector<HTMLParagraphElement>("#status")!;
// Grabs the reply element to show errors from the PC
const reply = document.querySelector<HTMLParagraphElement>("#reply")!;
// Grabs the empty container to add buttons dynamically
const buttons = document.querySelector<HTMLDivElement>("#buttons")!;
// Grabs the touchpad area where fingers go
const pad = document.querySelector<HTMLDivElement>("#touchpad")!;

// Grab the three row containers
const rowClicks = document.querySelector<HTMLDivElement>("#row-clicks")!;
const rowVolume = document.querySelector<HTMLDivElement>("#row-volume")!;
const rowMedia = document.querySelector<HTMLDivElement>("#row-media")!;

// Opens a WebSocket back to the same address the page was loaded from
const socket = new WebSocket(`ws://${location.host}/ws`);

// When the connection opens, show "connected"
socket.addEventListener("open", () => {
  status.textContent = "Connected";
});

// When the connection drops, show "disconnected"
socket.addEventListener("close", () => {
  status.textContent = "Disconnected";
});

// The PC answers every command. Only show it if it wasn't "ok"
socket.addEventListener("message", (event) => {
  const answer = String(event.data);
  reply.textContent = answer === "ok" ? "" : `PC says: ${answer}`;
});

// Sends a command as JSON over the socket, but only if the socket is actually open
function send(command: Command) {
  // If the connection isn't open yet, silently do nothing
  if (socket.readyState !== WebSocket.OPEN) return;
  socket.send(JSON.stringify(command));
}

// How many cursor pixels one finger pixel moves (makes the cursor feel faster than the finger)
const CURSOR_SPEED = 1.6;
// How many finger pixels equal one scroll notch
const PIXELS_PER_NOTCH = 30;
// A touch shorter than this counts as a tap
const TAP_MAX_MS = 250;
// A touch that moved less than this counts as a tap
const TAP_MAX_MOVE = 10;

// Keeps track of every finger currently on the pad, keyed by pointer id
const fingers = new Map<number, { x: number; y: number }>();

// When the current touch started (milliseconds), used to tell tap from drag
let touchStart = 0;
// The most fingers that were on the pad at once during this touch
let mostFingers = 0;
// Total distance the fingers moved during this touch
let travelled = 0;

// Movement collected but not yet sent. Fractions stay here for the next frame.
let pendingMoveX = 0;
let pendingMoveY = 0;
let pendingScrollX = 0;
let pendingScrollY = 0;
// Whether a frame has already been scheduled (so we don't schedule many at once)
let frameRequested = false;

// When a finger touches the pad
pad.addEventListener("pointerdown", (event) => {
  // Keep receiving events even if the finger slides off the pad
  pad.setPointerCapture(event.pointerId);
  // If this is the first finger down, reset the touch tracking
  if (fingers.size === 0) {
    touchStart = performance.now();
    mostFingers = 0;
    travelled = 0;
  }
  // Remember where this finger is
  fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  // Update the max finger count for this touch
  mostFingers = Math.max(mostFingers, fingers.size);
});

// When a finger moves on the pad
pad.addEventListener("pointermove", (event) => {
  const finger = fingers.get(event.pointerId);
  // Ignore moves from fingers we don't know about
  if (!finger) return;

  // How far this finger moved since the last event
  const dx = event.clientX - finger.x;
  const dy = event.clientY - finger.y;
  // Update its stored position
  finger.x = event.clientX;
  finger.y = event.clientY;
  // Add to the total distance travelled (used for tap detection)
  travelled += Math.abs(dx) + Math.abs(dy);

  // One finger = move the cursor
  if (fingers.size === 1) {
    pendingMoveX += dx * CURSOR_SPEED;
    pendingMoveY += dy * CURSOR_SPEED;
    // Two fingers = scroll
  } else if (fingers.size === 2) {
    // Each finger contributes half, so the pair scrolls by their average movement
    // Signs are flipped so it scrolls the natural phone way
    pendingScrollX += -dx / 2 / PIXELS_PER_NOTCH;
    pendingScrollY += -dy / 2 / PIXELS_PER_NOTCH;
  }

  // Schedule a send on the next frame, but only if one isn't already scheduled
  if (!frameRequested) {
    frameRequested = true;
    requestAnimationFrame(flush);
  }
});

// Turns a float into a whole number, with a tiny nudge to avoid floating point edge cases
function whole(value: number) {
  return Math.trunc(value + Math.sign(value) * 1e-6);
}

// Actually sends the accumulated move/scroll, once per frame
function flush() {
  frameRequested = false;

  // Pull whole units out of the pending move, keep the fractions for next time
  const moveX = whole(pendingMoveX);
  const moveY = whole(pendingMoveY);
  pendingMoveX -= moveX;
  pendingMoveY -= moveY;
  // Only send if there was actually movement
  if (moveX !== 0 || moveY !== 0) send({ type: "move", dx: moveX, dy: moveY });

  // Same for scroll
  const scrollX = whole(pendingScrollX);
  const scrollY = whole(pendingScrollY);
  pendingScrollX -= scrollX;
  pendingScrollY -= scrollY;
  if (scrollX !== 0 || scrollY !== 0)
    send({ type: "scroll", dx: scrollX, dy: scrollY });
}

// When a finger lifts off the pad
function release(event: PointerEvent) {
  // Remove this finger; if we didn't know about it, do nothing
  if (!fingers.delete(event.pointerId)) return;
  // If other fingers are still down, don't decide tap yet
  if (fingers.size > 0) return;

  // Clear leftover fractions so they don't leak into the next touch
  pendingMoveX = 0;
  pendingMoveY = 0;
  pendingScrollX = 0;
  pendingScrollY = 0;

  // Was it quick? Was it still?
  const quick = performance.now() - touchStart < TAP_MAX_MS;
  const still = travelled < TAP_MAX_MOVE;
  // Only a real pointerup counts, and only if quick and still
  if (event.type !== "pointerup" || !quick || !still) return;

  // One finger tap = left click; two finger tap = right click
  if (mostFingers === 1) send({ type: "click", button: "left" });
  if (mostFingers === 2) send({ type: "click", button: "right" });
}

// Hook up release for both up and cancel (cancel counts as non-tap)
pad.addEventListener("pointerup", release);
pad.addEventListener("pointercancel", release);

// A list of test buttons, each with a label and the command it sends
const tests: { label: string; command: Command }[] = [
  { label: "Left click", command: { type: "click", button: "left" } },
  { label: "Right click", command: { type: "click", button: "right" } },
  { label: "Volume up", command: { type: "volume", action: "up" } },
  { label: "Volume down", command: { type: "volume", action: "down" } },
  { label: "Volume mute", command: { type: "volume", action: "mute" } },
  { label: "Play or pause", command: { type: "media", action: "play_pause" } },
  { label: "Next", command: { type: "media", action: "next" } },
  { label: "Previous", command: { type: "media", action: "previous" } },
];

// create a button, wire it to send its command, and add it to the page
function addButton(row: HTMLElement, label: string, command: Command) {
  const button = document.createElement("button");
  button.textContent = label;
  button.addEventListener("click", () => send(command));
  row.append(button);
}

// Row 1: left and right click
addButton(rowClicks, "Left click", { type: "click", button: "left" });
addButton(rowClicks, "Right click", { type: "click", button: "right" });

// Row 2: volume
addButton(rowVolume, "Vol up", { type: "volume", action: "up" });
addButton(rowVolume, "Vol down", { type: "volume", action: "down" });
addButton(rowVolume, "Mute", { type: "volume", action: "mute" });

// Row 3: media
addButton(rowMedia, "Previous", { type: "media", action: "previous" });
addButton(rowMedia, "Play/Pause", { type: "media", action: "play_pause" });
addButton(rowMedia, "Next", { type: "media", action: "next" });
