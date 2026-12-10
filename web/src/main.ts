// message shapes shared with the PC
import type { Command, Hello, Welcome } from "./messages";

// the bits of the page that get changed
const status = document.querySelector<HTMLParagraphElement>("#status")!;
const reply = document.querySelector<HTMLParagraphElement>("#reply")!;
const pad = document.querySelector<HTMLDivElement>("#touchpad")!;

// the three row containers
const rowClicks = document.querySelector<HTMLDivElement>("#row-clicks")!;
const rowVolume = document.querySelector<HTMLDivElement>("#row-volume")!;
const rowMedia = document.querySelector<HTMLDivElement>("#row-media")!;

// pairing form
const pairForm = document.querySelector<HTMLFormElement>("#pair")!;
// name box inside it
const nameInput = document.querySelector<HTMLInputElement>("#name")!;
// touchpad plus buttons
const remote = document.querySelector<HTMLElement>("#remote")!;

// label under which the token sits in the browser
const TOKEN_KEY = "nudge-token";
// the QR puts the secret after the #
const secret = location.hash.slice(1);
// wipe it from the address bar right away
history.replaceState(null, "", location.pathname);
// scanning a new QR in the same tab only changes the #, so reload to pick it up
window.addEventListener("hashchange", () => location.reload());

// no connection until there is something to say
let socket: WebSocket | undefined;
// true once the PC says yes
let trusted = false;

// opens the connection and introduces the phone
function connect(hello: Hello) {
  // same address the page came from
  socket = new WebSocket(`ws://${location.host}/ws`);
  // show progress
  status.textContent = "Connecting";
  // hello goes first, the PC only waits 5 seconds
  socket.addEventListener("open", () => socket!.send(JSON.stringify(hello)));
  // connection gone
  socket.addEventListener("close", () => {
    // hide the controls
    remote.hidden = true;
    // keep a busy or denied note if one is already showing
    if (trusted) status.textContent = "Disconnected, reload to reconnect";
    // never got in and no reason given
    else if (status.textContent === "Connecting")
      status.textContent = "Could not connect, reload to retry";
  });
  // anything the PC says
  socket.addEventListener("message", (event) => {
    // raw text
    const answer = String(event.data);
    // already in, so this answers a command
    if (trusted) {
      // only problems are worth showing
      reply.textContent = answer === "ok" ? "" : `PC says: ${answer}`;
      // done
      return;
    }
    // otherwise it answers the hello
    const welcome = JSON.parse(answer) as Welcome;
    // another phone is connected
    if (welcome.type === "busy") {
      // say so
      status.textContent = "Another phone is connected, reload later";
    } else if (welcome.type === "denied") {
      // a dead token is useless, drop it
      if (hello.type === "login") localStorage.removeItem(TOKEN_KEY);
      // say what to do next
      status.textContent =
        "Not allowed, run start --pair on the PC and scan again";
    } else {
      // first time pairing, keep the token
      if (welcome.type === "paired")
        localStorage.setItem(TOKEN_KEY, welcome.token);
      // in
      trusted = true;
      // update the line at the top
      status.textContent = "Connected";
      // show the controls
      remote.hidden = false;
    }
  });
}

// token from an earlier pairing, if any
const saved = localStorage.getItem(TOKEN_KEY);
// came from a QR
if (secret) {
  // ask for a name first
  pairForm.hidden = false;
  // update the line at the top
  status.textContent = "Pair this phone";
} else if (saved) {
  // paired before, go straight in
  connect({ type: "login", token: saved });
} else {
  // nothing to go on
  status.textContent = "Scan the QR on the PC to pair";
}

// Pair button pressed
pairForm.addEventListener("submit", (event) => {
  // stop the page from reloading
  event.preventDefault();
  // one go per scan
  pairForm.hidden = true;
  // send the secret and name
  connect({ type: "pair", secret, name: nameInput.value });
});

function send(command: Command) {
  // Nothing is sent until the PC has let the phone in and the connection is open.
  if (!trusted || socket?.readyState !== WebSocket.OPEN) return;
  socket.send(JSON.stringify(command));
}

// Cursor pixels per finger pixel, and finger pixels that equal one mouse wheel notch.
const CURSOR_SPEED = 1.6;
const PIXELS_PER_NOTCH = 30;
// A touch counts as a tap when it is short and the fingers barely moved.
const TAP_MAX_MS = 250;
const TAP_MAX_MOVE = 10;
// A touch that lands this soon after a tap starts a drag instead of a new tap.
const DRAG_WINDOW_MS = 300;

// Every finger currently on the pad with its last known position, keyed by pointer id.
const fingers = new Map<number, { x: number; y: number }>();

// Facts about the touch in progress, used to tell a tap from a drag when the last finger lifts.
let touchStart = 0;
let mostFingers = 0;
let travelled = 0;

// When the last tap ended, minus infinity means no tap is waiting for a drag.
let lastTapEnd = -Infinity;
// True while the left button is held down on the PC.
let dragging = false;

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

    // A touch right after a tap holds the left button down until the finger lifts.
    if (performance.now() - lastTapEnd < DRAG_WINDOW_MS) {
      dragging = true;
      send({ type: "drag", action: "start" });
    }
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
  if (scrollX !== 0 || scrollY !== 0)
    send({ type: "scroll", dx: scrollX, dy: scrollY });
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

  // The last finger lifting ends a drag, and a cancelled touch ends it too.
  if (dragging) {
    dragging = false;
    lastTapEnd = -Infinity;
    send({ type: "drag", action: "end" });
    return;
  }

  const quick = performance.now() - touchStart < TAP_MAX_MS;
  const still = travelled < TAP_MAX_MOVE;
  // A cancelled touch is never a tap.
  if (event.type !== "pointerup" || !quick || !still) return;

  // One finger taps the left button, two fingers tap the right button.
  if (mostFingers === 1) {
    send({ type: "click", button: "left" });
    // Remembers the moment so a quick second touch can turn into a drag.
    lastTapEnd = performance.now();
  }
  if (mostFingers === 2) send({ type: "click", button: "right" });
}

pad.addEventListener("pointerup", release);
pad.addEventListener("pointercancel", release);

// the eight buttons
const controls: { label: string; command: Command }[] = [
  // top row is clicks
  { label: "Left click", command: { type: "click", button: "left" } },
  { label: "Right click", command: { type: "click", button: "right" } },
  // top row is volume
  { label: "Vol down", command: { type: "volume", action: "down" } },
  { label: "Mute", command: { type: "volume", action: "mute" } },
  { label: "Vol up", command: { type: "volume", action: "up" } },
  // bottom row is media
  { label: "Previous", command: { type: "media", action: "previous" } },
  { label: "Play/Pause", command: { type: "media", action: "play_pause" } },
  { label: "Next", command: { type: "media", action: "next" } },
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
