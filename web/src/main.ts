import type { Command } from "./messages";

const status = document.querySelector<HTMLParagraphElement>("#status")!;
const reply = document.querySelector<HTMLParagraphElement>("#reply")!;
const buttons = document.querySelector<HTMLDivElement>("#buttons")!;
const pad = document.querySelector<HTMLDivElement>("#touchpad")!;

// The socket points at the same address the page was loaded from, so no address is typed anywhere.
const socket = new WebSocket(`ws://${location.host}/ws`);

socket.addEventListener("open", () => {
  status.textContent = "connected";
});

socket.addEventListener("close", () => {
  status.textContent = "disconnected";
});

// The PC answers every command, only a problem is worth showing.
socket.addEventListener("message", (event) => {
  const answer = String(event.data);
  reply.textContent = answer === "ok" ? "" : `PC says: ${answer}`;
});

function send(command: Command) {
  // Nothing is sent while the connection is not open.
  if (socket.readyState !== WebSocket.OPEN) return;
  socket.send(JSON.stringify(command));
}

// Cursor pixels per finger pixel, and finger pixels that equal one mouse wheel notch.
const CURSOR_SPEED = 1.6;
const PIXELS_PER_NOTCH = 30;
// A touch counts as a tap when it is short and the fingers barely moved.
const TAP_MAX_MS = 250;
const TAP_MAX_MOVE = 10;

// Every finger currently on the pad with its last known position, keyed by pointer id.
const fingers = new Map<number, { x: number; y: number }>();

// Facts about the touch in progress, used to tell a tap from a drag when the last finger lifts.
let touchStart = 0;
let mostFingers = 0;
let travelled = 0;

// Movement collected since the last frame. Whole units are sent, the fraction stays for the next frame,
// otherwise slow finger movement would round down to nothing.
let pendingMoveX = 0;
let pendingMoveY = 0;
let pendingScrollX = 0;
let pendingScrollY = 0;
let frameRequested = false;

pad.addEventListener("pointerdown", (event) => {
  // Keeps the events coming even when the finger slides off the pad.
  pad.setPointerCapture(event.pointerId);
  if (fingers.size === 0) {
    touchStart = performance.now();
    mostFingers = 0;
    travelled = 0;
  }
  fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  mostFingers = Math.max(mostFingers, fingers.size);
});

pad.addEventListener("pointermove", (event) => {
  const finger = fingers.get(event.pointerId);
  if (!finger) return;

  const dx = event.clientX - finger.x;
  const dy = event.clientY - finger.y;
  finger.x = event.clientX;
  finger.y = event.clientY;
  travelled += Math.abs(dx) + Math.abs(dy);

  if (fingers.size === 1) {
    pendingMoveX += dx * CURSOR_SPEED;
    pendingMoveY += dy * CURSOR_SPEED;
  } else if (fingers.size === 2) {
    // Each finger adds half, so the pair together scrolls by the average distance.
    // The signs are flipped so the page follows the fingers like it does on a phone.
    pendingScrollX += -dx / 2 / PIXELS_PER_NOTCH;
    pendingScrollY += -dy / 2 / PIXELS_PER_NOTCH;
  }

  // At most one send per screen frame keeps the connection from being flooded.
  if (!frameRequested) {
    frameRequested = true;
    requestAnimationFrame(flush);
  }
});

// Takes the whole units out of a collected amount.
// The small extra keeps a sum like 2.9999999 from losing a whole unit to floating point error.
function whole(value: number) {
  return Math.trunc(value + Math.sign(value) * 1e-6);
}

function flush() {
  frameRequested = false;

  const moveX = whole(pendingMoveX);
  const moveY = whole(pendingMoveY);
  pendingMoveX -= moveX;
  pendingMoveY -= moveY;
  if (moveX !== 0 || moveY !== 0) send({ type: "move", dx: moveX, dy: moveY });

  const scrollX = whole(pendingScrollX);
  const scrollY = whole(pendingScrollY);
  pendingScrollX -= scrollX;
  pendingScrollY -= scrollY;
  if (scrollX !== 0 || scrollY !== 0) send({ type: "scroll", dx: scrollX, dy: scrollY });
}

function release(event: PointerEvent) {
  if (!fingers.delete(event.pointerId)) return;
  // The tap decision waits until the last finger is up.
  if (fingers.size > 0) return;

  // Leftover fractions belong to the touch that just ended and must not leak into the next one.
  pendingMoveX = 0;
  pendingMoveY = 0;
  pendingScrollX = 0;
  pendingScrollY = 0;

  const quick = performance.now() - touchStart < TAP_MAX_MS;
  const still = travelled < TAP_MAX_MOVE;
  // A cancelled touch is never a tap.
  if (event.type !== "pointerup" || !quick || !still) return;

  // One finger taps the left button, two fingers tap the right button.
  if (mostFingers === 1) send({ type: "click", button: "left" });
  if (mostFingers === 2) send({ type: "click", button: "right" });
}

pad.addEventListener("pointerup", release);
pad.addEventListener("pointercancel", release);

// Test buttons until the proper volume and media controls arrive.
const tests: { label: string; command: Command }[] = [
  { label: "Left click", command: { type: "click", button: "left" } },
  { label: "Right click", command: { type: "click", button: "right" } },
  { label: "Volume up", command: { type: "volume", action: "up" } },
  { label: "Play or pause", command: { type: "media", action: "play_pause" } },
];

for (const test of tests) {
  const button = document.createElement("button");
  button.textContent = test.label;
  button.addEventListener("click", () => send(test.command));
  buttons.append(button);
}
