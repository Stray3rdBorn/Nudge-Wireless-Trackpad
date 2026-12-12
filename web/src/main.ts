// message shapes shared with the PC
import type { Command, Hello, Info, Manage, Phone, Welcome } from "./messages";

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
// takes the place of the remote when the connection ends
const offlinePanel = document.querySelector<HTMLElement>("#offline")!;
// the reason shown on it
const offlineNote =
  document.querySelector<HTMLParagraphElement>("#offline-note")!;
// comes back after the connection drops
const reconnectButton =
  document.querySelector<HTMLButtonElement>("#reconnect")!;

// paired phones panel
const phones = document.querySelector<HTMLDetailsElement>("#phones")!;
const phoneList = document.querySelector<HTMLUListElement>("#phone-list")!;
const phoneNote = document.querySelector<HTMLParagraphElement>("#phone-note")!;
const addPhoneButton = document.querySelector<HTMLButtonElement>("#add-phone")!;
const disconnectButton =
  document.querySelector<HTMLButtonElement>("#disconnect")!;
const logoutButton = document.querySelector<HTMLButtonElement>("#logout")!;

// custom yes or no box
const confirmBox = document.querySelector<HTMLDialogElement>("#confirm")!;
const confirmText =
  document.querySelector<HTMLParagraphElement>("#confirm-text")!;
// QR box for pairing another phone
const pairingBox = document.querySelector<HTMLDialogElement>("#pairing")!;
const qrCanvas = document.querySelector<HTMLCanvasElement>("#qr")!;
const pairingTime =
  document.querySelector<HTMLParagraphElement>("#pairing-time")!;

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
// true once the PC said why it is closing, so the close that follows keeps that message
let explained = false;
// true after the page went to the background, until a login is tried again
let wasAway = false;

// sends a manage message, same rule as commands: only when in and open
function manage(message: Manage) {
  if (!trusted || socket?.readyState !== WebSocket.OPEN) return;
  socket.send(JSON.stringify(message));
}

// shows the custom pop up and gives back true when Confirm was pressed
function ask(question: string): Promise<boolean> {
  confirmText.textContent = question;
  // Escape closes the box without a button, so start from no or an old yes would stick
  confirmBox.returnValue = "no";
  return new Promise((resolve) => {
    // the form closes the box and leaves the pressed button's value in returnValue
    confirmBox.addEventListener(
      "close",
      () => resolve(confirmBox.returnValue === "yes"),
      { once: true },
    );
    confirmBox.showModal();
  });
}

// "just now", "5 min ago", same wording as the PC window
function ago(seconds: number) {
  if (seconds < 60) return "just now";
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ago`;
  return `${Math.floor(seconds / 86400)} d ago`;
}

// draws the paired phones list
function showPhones(list: Phone[], max: number) {
  // start clean
  phoneList.replaceChildren();
  for (const phone of list) {
    const item = document.createElement("li");
    const text = document.createElement("span");
    // Names come from phones, so they only ever go in as text, never as HTML.
    text.textContent = phone.you ? `${phone.name} (this phone)` : phone.name;
    const when = document.createElement("small");
    when.textContent = phone.online
      ? "Active now"
      : `Last seen ${ago(phone.ago)}`;
    text.append(when);
    item.append(text);
    // this phone uses Log out instead
    if (!phone.you) {
      const remove = document.createElement("button");
      remove.textContent = "Remove";
      remove.addEventListener("click", async () => {
        if (await ask(`Remove ${phone.name}? It will have to pair again.`))
          manage({ type: "revoke", id: phone.id });
      });
      item.append(remove);
    }
    phoneList.append(item);
  }
  phoneNote.textContent = `${list.length} of ${max} phones paired`;
}

// timer of the pairing countdown
let countdown: number | undefined;

// draws the QR the PC sent, modules is a string of 0 and 1
function showPairing(size: number, modules: string, expires: number) {
  // blank border around the code, scanners need it
  const quiet = 4;
  const total = size + quiet * 2;
  // whole pixels per module keeps the edges sharp
  const scale = Math.max(1, Math.floor(260 / total));
  qrCanvas.width = total * scale;
  qrCanvas.height = total * scale;
  const context = qrCanvas.getContext("2d")!;
  context.fillStyle = "#fff";
  context.fillRect(0, 0, qrCanvas.width, qrCanvas.height);
  context.fillStyle = "#000";
  for (let i = 0; i < modules.length; i++) {
    if (modules[i] === "1") {
      context.fillRect(
        ((i % size) + quiet) * scale,
        (Math.floor(i / size) + quiet) * scale,
        scale,
        scale,
      );
    }
  }
  // the secret dies after this long, so show the time left
  const end = Date.now() + expires * 1000;
  clearInterval(countdown);
  const tick = () => {
    const left = Math.max(0, Math.ceil((end - Date.now()) / 1000));
    pairingTime.textContent =
      left > 0 ? `Expires in ${left}s` : "Expired, close this and try again";
    if (left === 0) clearInterval(countdown);
  };
  tick();
  countdown = setInterval(tick, 1000);
  if (!pairingBox.open) pairingBox.showModal();
}
// closing the box stops the countdown
pairingBox.addEventListener("close", () => clearInterval(countdown));

// shows the offline screen in place of the remote, the button only shows when the saved token can still work
function goOffline(message: string, canRetry: boolean) {
  remote.hidden = true;
  status.classList.remove("online");
  status.textContent = "Offline";
  offlineNote.textContent = message;
  reconnectButton.hidden = !canRetry || localStorage.getItem(TOKEN_KEY) === null;
  offlinePanel.hidden = false;
}

// the PC is ending this connection, say why and what comes next
function goodbye(reason: Extract<Info, { type: "bye" }>["reason"]) {
  explained = true;
  if (reason === "logged_out") {
    localStorage.removeItem(TOKEN_KEY);
    goOffline("Logged out. Scan a QR on the PC to pair again", false);
  } else if (reason === "revoked") {
    localStorage.removeItem(TOKEN_KEY);
    goOffline("This phone was removed. Scan a QR on the PC to pair again", false);
  } else if (reason === "replaced") {
    goOffline("Connected from somewhere else", true);
  } else {
    goOffline("Disconnected", true);
  }
}

// logs in again on its own when the phone browser dropped the connection in the background
function resume() {
  // the page has to be in front
  if (document.visibilityState !== "visible") return;
  // never connected, so there is nothing to come back to
  if (!socket) return;
  // still in, or a login is already on its way
  if (trusted || socket.readyState === WebSocket.CONNECTING) return;
  // the PC ended it on purpose, only the Reconnect button brings it back
  if (explained) return;
  const token = localStorage.getItem(TOKEN_KEY);
  // no token means logged out, removed or never paired
  if (token === null) return;
  // one try per trip to the background, a failed login must not loop
  wasAway = false;
  reconnectButton.hidden = true;
  connect({ type: "login", token });
}

// leaving the page marks it, coming back tries to log in again
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") wasAway = true;
  else resume();
});

// opens the connection and introduces the phone
function connect(hello: Hello) {
  explained = false;
  // same address the page came from
  socket = new WebSocket(`ws://${location.host}/ws`);
  // show progress
  offlinePanel.hidden = true;
  status.textContent = "Connecting";
  // hello goes first, the PC only waits 5 seconds
  socket.addEventListener("open", () => socket!.send(JSON.stringify(hello)));
  // connection gone
  socket.addEventListener("close", () => {
    // hide the controls and any open boxes
    remote.hidden = true;
    pairingBox.close();
    confirmBox.close("no");
    // a reason already on screen (bye, busy, not allowed) stays, otherwise the connection just vanished
    if (offlinePanel.hidden) goOffline(trusted ? "Connection lost" : "Could not connect", true);
    trusted = false;
    if (wasAway) resume();
  });
  // anything the PC says
  socket.addEventListener("message", (event) => {
    // raw text
    const answer = String(event.data);
    // already in, so this answers a command or manage message
    if (trusted) {
      // JSON answers are the manage ones, plain words answer commands
      if (answer.startsWith("{")) {
        const info = JSON.parse(answer) as Info;
        if (info.type === "devices") showPhones(info.phones, info.max);
        else if (info.type === "pairing")
          showPairing(info.size, info.modules, info.expires);
        else if (info.type === "pairing_refused")
          reply.textContent = `Limit of ${info.max} phones reached, remove one first`;
        else if (info.type === "bye") goodbye(info.reason);
        else reply.textContent = `PC says: ${info.message}`;
        return;
      }
      // only problems are worth showing
      reply.textContent = answer === "ok" ? "" : `PC says: ${answer}`;
      // done
      return;
    }
    // otherwise it answers the hello
    const welcome = JSON.parse(answer) as Welcome;
    // another phone is connected
    if (welcome.type === "Busy") {
      // say so
      goOffline("Another phone is connected, try again later", true);
    } else if (welcome.type === "Full") {
      goOffline("The PC has no room for another phone, remove one there first", false);
    } else if (welcome.type === "denied") {
      // a dead token is useless, drop it
      if (hello.type === "login") localStorage.removeItem(TOKEN_KEY);
      // say what to do next
      goOffline("Not allowed, pair this phone again with a new QR from the PC", false);
    } else {
      // first time pairing, keep the token
      if (welcome.type === "paired")
        localStorage.setItem(TOKEN_KEY, welcome.token);
      // in
      trusted = true;
      // update the line at the top
      status.textContent = "Connected";
      status.classList.add("online");
      reply.textContent = "";
      reconnectButton.hidden = true;
      // the connection may only now be noticed as dead after coming back to the page
      if (wasAway) resume();
      // show the controls
      remote.hidden = false;
      // fill in the paired phones list
      manage({ type: "devices" });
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
  goOffline("Scan the QR on the PC to pair", false);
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

// Reconnect button, logs in again with the saved token
reconnectButton.addEventListener("click", () => {
  const token = localStorage.getItem(TOKEN_KEY);
  if (token === null) return;
  reconnectButton.hidden = true;
  connect({ type: "login", token });
});

// opening the panel shows fresh numbers
phones.addEventListener("toggle", () => {
  if (phones.open) manage({ type: "devices" });
});
// asks the PC for a QR, the answer opens the pop up
addPhoneButton.addEventListener("click", () => manage({ type: "pair" }));
disconnectButton.addEventListener("click", async () => {
  if (await ask("Disconnect? This phone stays paired and can reconnect."))
    manage({ type: "disconnect" });
});
logoutButton.addEventListener("click", async () => {
  if (
    await ask("Log out? This phone will be unpaired and has to scan a new QR.")
  )
    manage({ type: "logout" });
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
