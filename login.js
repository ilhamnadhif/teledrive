// Non-interactive credential examples keep the design review independent of Telegram.
const login = document.createElement("dialog");
login.id = "login";
document.body.append(login);
let screen,
  previous = [],
  scanTimer,
  locked = true;
const flow = [
  "Connect Telegram",
  "Verify account",
  "Choose a drive",
  "Review files",
];
const screens = {
  welcome: [
    0,
    "cloud",
    "Welcome to TeleDrive",
    "Browse your Telegram files on this Mac. Start with an existing drive to keep your folders and original uploads.",
    "Get started",
    "api",
  ],
  api: [
    0,
    "key-round",
    "Connect Telegram",
    "TeleDrive uses an API ID and API hash from your Telegram developer account. This walkthrough uses sample values.",
    "Continue with demo",
    "qr",
  ],
  qr: [
    1,
    "qr-code",
    "Sign in with Telegram",
    "In Telegram, open Settings → Devices → Link Desktop Device. This sample QR is for layout only.",
    "Simulate approval",
    "drive",
  ],
  phone: [
    1,
    "smartphone",
    "Your phone number",
    "Choose the number associated with your Telegram account.",
    "Send demo code",
    "code",
  ],
  code: [
    1,
    "message-circle",
    "Check Telegram",
    "A login code would arrive in Telegram on your other device.",
    "Verify demo code",
    "password",
  ],
  email: [
    1,
    "mail",
    "Verify your email",
    "Some accounts require email verification before signing in.",
    "Verify sample email",
    "code",
  ],
  password: [
    1,
    "lock-keyhole",
    "Two-step verification",
    "This account has an additional Telegram password.",
    "Verify demo password",
    "drive",
  ],
  drive: [
    2,
    "hard-drive",
    "Choose your drive",
    "Select the private Telegram channel you already use. The first scan only reads its history.",
    "Scan existing drive",
    "scan",
  ],
  recover: [
    2,
    "key-round",
    "Unlock encrypted files",
    "The drive key is protected by your recovery passphrase. Your Telegram login password is separate.",
    "Simulate key recovery",
    "unlocked",
  ],
  unlocked: [
    2,
    "shield-check",
    "Drive key restored",
    "Encrypted files can now be included in the sample index.",
    "Scan all files",
    "scan",
  ],
  scan: [
    3,
    "refresh-cw",
    "Reading your drive",
    "Building a local index from file captions and folder metadata. No originals are uploaded.",
    "View results",
    "review",
  ],
  review: [
    3,
    "circle-check",
    "Ready to explore",
    "Your example drive is ready. Review the index before opening your files.",
    "Open My Drive",
    "finish",
  ],
  error: [
    3,
    "wifi-off",
    "Connection interrupted",
    "The last scan stopped while reading Telegram history. Existing files remain unchanged.",
    "Retry scan",
    "scan",
  ],
};
function sample(name, value) {
  return `<div class="sample"><small>${name}</small><div>${esc(value)}</div></div>`;
}
const route = (to, label, i = "") =>
  `<button data-to="${to}" class="link">${i ? icon(i) : ""}${label}</button>`;
function qrShape() {
  let marks = "";
  for (let x = 0; x < 29; x++)
    for (let y = 0; y < 29; y++) {
      if ((x < 8 && y < 8) || (x > 20 && y < 8) || (x < 8 && y > 20)) continue;
      if (Math.sin((x + 1) * 54 + y * 997) > 0.02)
        marks += `<rect x="${x}" y="${y}" width="1" height="1" rx=".18"/>`;
    }
  for (const [x, y] of [
    [0, 0],
    [22, 0],
    [0, 22],
  ])
    marks += `<g transform="translate(${x},${y})"><rect width="7" height="7" rx="1.3"/><rect x="1" y="1" width="5" height="5" fill="white" rx=".7"/><rect x="2" y="2" width="3" height="3" rx=".5"/></g>`;
  return `<div class="qr"><svg viewBox="-1 -1 31 31" fill="#17253c" aria-label="Nonfunctional QR illustration">${marks}</svg>${$(".brand svg").outerHTML}</div>`;
}
function startLogin() {
  previous = [];
  locked = true;
  if (!login.open) login.showModal();
  loginScreen("welcome");
}
function loginScreen(s) {
  clearInterval(scanTimer);
  screen = s;
  const [step, i, title, desc, primary, next] = screens[s];
  const total = files.length,
    privateCount = Math.min(3, total);
  const extra = {
    welcome: `<div class="features">${[
      ["folder-open", "Keep your existing folders"],
      ["image", "Preview HEIC, videos and documents"],
      ["arrow-up-down", "Manage uploads and backups"],
    ]
      .map(([a, b]) => `<div>${icon(a)}${b}</div>`)
      .join("")}</div>`,
    api:
      sample("API ID", "12345678") +
      sample("API hash", "•••• •••• •••• •••• •••• ••••"),
    qr: qrShape(),
    phone:
      sample("Country", "🇮🇩    Indonesia") +
      sample("Phone number", "+62   8•• •••• 1234"),
    code:
      '<div class="digits">' +
      [2, 4, 6, 8, 0].map((n) => "<b>" + n + "</b>").join("") +
      "</div>",
    email:
      sample("Email", "demo@example.com") +
      sample("Verification code", "123 456"),
    password: sample("Telegram password", "••••••••••••"),
    drive: `<div class="driveOption">${icon("cloud")}<div><strong>Demo drive</strong><small>Existing channel · ${total} files</small></div>${icon("circle-check")}</div><div class="secure">${icon("lock-keyhole")} ${locked ? privateCount + " encrypted files · Key required" : "Key restored"}</div>`,
    recover: sample("Recovery passphrase", "••••••••••••••••"),
    scan: '<div class="scan"><div class="meter"><i></i></div><small>Reading channel history…</small></div>',
    review: `<dl><dt>Drive</dt><dd>Demo drive</dd><dt>Files indexed</dt><dd>${total}</dd><dt>Folders</dt><dd>${folders.length}</dd><dt>Storage used</dt><dd>${bytes(sum(files))}</dd><dt>Re-uploads</dt><dd>0</dd></dl>`,
  };
  const options = {
    welcome: route("finish", "Explore the demo drive", "arrow-right"),
    qr: route("phone", "Use phone number", "smartphone"),
    phone: route("qr", "Use QR instead", "qr-code"),
    code: route("email", "Preview email verification"),
    drive: "",
    recover: route("drive", "Back to drive selection"),
    scan: route("error", "Simulate connection loss"),
    review: route("backup", "Set up folder backups", "folder-sync"),
  };
  login.innerHTML = `<div class="scene"><div class="brand">${$(".brand svg").outerHTML}TeleDrive</div><div class="steps">${flow.map((n, k) => `<div class="${step === k ? "here" : ""}"><b>${k < step ? icon("check") : k + 1}</b>${n}</div>`).join("")}</div></div>
 <div class="onboard"><div class="between"><button data-to="prev" title="Previous step" ${previous.length ? "" : "disabled"}>${icon("chevron-left")}</button><small>Local demo</small><button data-to="close" title="Close setup">${icon("x")}</button></div>
 <div class="step step-${s}">
 ${s === "qr" ? "" : `<div class="stamp">${icon(i)}</div>`}<h1>${title}</h1><p>${desc}</p>
 ${extra[s] || ""}
 <button class="primary" data-to="${s === "drive" && locked ? "recover" : next}" ${s === "scan" ? "disabled" : ""}>${s === "drive" && locked ? "Continue to recovery" : primary}${icon("arrow-right")}</button>
 ${options[s] || ""}</div>
 <div class="disclaimer">${icon("shield-check")} Simulation only · No real credentials required</div></div>`;
  draw();
  login.querySelector(".primary").focus({ preventScroll: true });
  if (s === "scan") {
    let progress = 0;
    scanTimer = setInterval(() => {
      progress += 4;
      $(".scan i").style.width = progress + "%";
      $(".scan small").textContent =
        progress < 50
          ? "Reading file captions…"
          : progress < 100
            ? "Checking folders and file parts…"
            : "Scan complete";
      if (progress >= 100) {
        clearInterval(scanTimer);
        $(".step .primary").disabled = false;
        $(".step .link").hidden = true;
      }
    }, 120);
  }
}
login.onclick = (e) => {
  const to = e.target.closest("[data-to]")?.dataset.to;
  if (!to) return;
  if (to === "prev") return loginScreen(previous.pop());
  if (["finish", "close", "backup"].includes(to)) {
    login.close();
    if (to !== "close") go(to === "backup" ? "Backups" : "My Drive");
    return;
  }
  if (to === "unlocked") locked = false;
  previous.push(screen);
  loginScreen(to);
};
login.onclose = () => {
  clearInterval(scanTimer);
  if (location.hash === "#login")
    history.replaceState(null, "", location.pathname);
};
function openLink() {
  const key = location.hash.slice(1);
  if (key === "login") return startLogin();
  if (login.open) login.close();
  if (key === "pending" || key === "transfers")
    tab = key === "pending" ? "Pending" : "All";
  const dest = {
    pending: "Transfers",
    storage: "Storage",
    transfers: "Transfers",
    backups: "Backups",
    drive: "My Drive",
  }[key];
  if (dest) {
    go(dest);
    history.replaceState(null, "", location.pathname);
  }
}
if (!native) {
  window.addEventListener("hashchange", openLink);
  openLink();
}
