// Native bridge. The browser prototype never makes Telegram calls.
let activeChat = 0,
  driveTitle = "",
  authTimer,
  scanInterval,
  preferences = {},
  polling = false,
  allowWrite = false,
  initialPage = true,
  version = "";
const invoke = (op, p = {}) =>
  window.__TAURI__.core.invoke("drive", { op, p: { chat: activeChat, ...p } });
function reportError(err) {
  const message = String(err).slice(0, 500);
  const box = login.open
    ? $("#login .nativeError")
    : viewer.open
      ? $("#viewer footer")
      : null;
  if (box) box.textContent = message;
  else toast(message);
}
const guard =
  (fn) =>
  async (...args) => {
    try {
      await fn(...args);
    } catch (e) {
      reportError(e);
    }
  };
const field = (name, label, type = "text", placeholder = "") =>
  `<label class="authField">${label}<input required autocomplete="off" autocapitalize="none" spellcheck="false" name="${name}" type="${type}" placeholder="${placeholder}"></label>`;
function formStep(
  key,
  desc,
  body,
  label,
  submit,
  options = [],
  titleOverride,
  back = undefined,
) {
  if (back === undefined)
    back = {
      api: welcome,
      code: phoneLogin,
      password: phoneLogin,
      email: phoneLogin,
      qr: leaveQr,
    }[key];
  clearTimeout(authTimer);
  clearInterval(scanInterval);
  if (!login.open) login.showModal();
  const [step, i, title] = screens[key];
  login.innerHTML = `<div class="scene" data-tauri-drag-region="deep"><div class="brand">${$(".brand svg").outerHTML}TeleDrive</div>
 <div class="steps">${flow.map((n, k) => `<div class="${step === k ? "here" : ""}"><b>${k < step ? icon("check") : k + 1}</b>${n}</div>`).join("")}</div></div>
 <div class="onboard"><div class="between" data-tauri-drag-region="deep">${back ? `<button type="button" id="loginBack">${icon("chevron-left")}Back</button>` : ""}<small>Telegram · macOS</small><div class="windowActions"><button id="loginUpdate" title="Check for updates">${icon("refresh-cw")}</button>${windowButton()}</div></div>
 <form class="step step-${key}">${key === "qr" ? "" : `<div class="stamp">${icon(i)}</div>`}<h1>${esc(titleOverride || title)}</h1><p>${esc(desc)}</p>${body}
 <small role="alert" class="nativeError"></small>
 ${label ? `<button class="primary">${label} ${icon("arrow-right")}</button>` : ""}
 ${options.map(([text], n) => `<button type="button" class="link" data-choice="${n}">${esc(text)}</button>`).join("")}</form>
 <div class="disclaimer">${icon("shield-check")} Session data stays on this Mac</div></div>`;
  draw();
  const form = $("#login form");
  $("#loginUpdate").onclick = guard(checkUpdate);
  attachWindowButton(login);
  async function run(action) {
    if (form.hasAttribute("aria-busy")) return;
    form.setAttribute("aria-busy", "true");
    const buttons = [...login.querySelectorAll("button:enabled")];
    buttons.forEach((button) => (button.disabled = true));
    form.querySelector(".nativeError").textContent = "";
    try {
      await action();
    } catch (error) {
      if (form.isConnected)
        form.querySelector(".nativeError").textContent = authError(error);
      else reportError(error);
    } finally {
      form.removeAttribute("aria-busy");
      buttons.forEach((button) => (button.disabled = false));
    }
  }
  if (back) $("#loginBack").onclick = () => run(back);
  form.onsubmit = (e) => {
    e.preventDefault();
    if (submit) run(() => submit(Object.fromEntries(new FormData(form))));
  };
  form
    .querySelectorAll("[data-choice]")
    .forEach(
      (b) => (b.onclick = () => run(options[Number(b.dataset.choice)][1])),
    );
  form.querySelector("input")?.focus();
}
function welcome() {
  formStep(
    "welcome",
    "Browse your Telegram files on this Mac. Start with your existing drive to keep your folders and original uploads.",
    `<div class="features">${[
      ["folder-open", "Keep your existing folders"],
      ["image", "Preview HEIC, videos and documents"],
      ["arrow-up-down", "Manage uploads and backups"],
    ]
      .map(([i, t]) => `<div>${icon(i)}${t}</div>`)
      .join("")}</div>`,
    "Get started",
    credentials,
  );
}
function credentials() {
  formStep(
    "api",
    "Enter the API credentials from my.telegram.org. TeleDrive saves them on this Mac.",
    apiGuideButton() +
      field("id", "API ID", "text", "Numeric ID") +
      field("hash", "API hash", "password", "32 characters"),
    "Continue",
    async (p) => {
      if (!/^[1-9][0-9]*$/.test(p.id.trim()) || Number(p.id) > 2147483647)
        throw new Error("API ID must be the number shown as App api_id.");
      if (!/^[0-9a-f]{32}$/i.test(p.hash.trim()))
        throw new Error(
          "Copy all 32 characters of App api_hash from my.telegram.org.",
        );
      await invoke("configure", { id: Number(p.id), hash: p.hash.trim() });
      await checkAuth();
    },
  );
}
let draftPhone = "",
  draftRegion = "ID",
  requestedNumber = "";
function authError(e) {
  const msg = String(e);
  if (msg.includes("PHONE_NUMBER_INVALID"))
    return "Check your country and phone number.";
  if (msg.includes("PHONE_CODE_INVALID"))
    return "That code didn’t match. Use the latest code for this sign-in.";
  if (msg.includes("PHONE_CODE_EXPIRED")) {
    requestedNumber = "";
    return "This code has expired. Go back to request a new one.";
  }
  if (msg.includes("PASSWORD_HASH_INVALID"))
    return "Incorrect Telegram two-step verification password.";
  const wait = msg.match(/(?:FLOOD_WAIT_|retry after )(\d+)/i);
  if (wait)
    return (
      "Telegram has limited requests. Try again in " + wait[1] + " seconds."
    );
  return msg.replace(/^Error: /, "");
}
function methodLogin() {
  formStep(
    "phone",
    "Your Telegram API is connected. Choose how to sign in.",
    "",
    "Use phone number",
    phoneLogin,
    [["Use QR code", qrLogin]],
    "Sign in to Telegram",
    null,
  );
}
async function qrLogin() {
  await invoke("qr");
  requestedNumber = "";
  await checkAuth();
}
async function leaveQr() {
  clearTimeout(authTimer);
  const result = await invoke("leaveQr");
  if (result.state === "authorizationStateWaitPhoneNumber") return phoneLogin();
  await checkAuth();
}
function phoneLogin() {
  const tools = phoneTools(libphonenumber);
  const countries = tools.countries();
  const options = countries
    .map(
      ({ iso, flag, name, prefix }) =>
        `<option value="${iso}">${flag}  ${esc(name)} (${prefix})</option>`,
    )
    .join("");
  formStep(
    "phone",
    "Choose your country and enter the number you use for Telegram.",
    `<label class="authField">Country or region<select name="region">${options}</select></label>
    <label class="authField">Phone number<div class="phoneInput"><span aria-hidden="true"></span>
    <input name="value" type="tel" required autocomplete="tel-national" maxlength="32"></div></label>
    <small class="phoneHint" aria-live="polite"></small>`,
    "Continue",
    async ({ region, value }) => {
      const phone = tools.parse(value, region);
      if (!phone)
        throw Error("Check the number and country code before continuing.");
      if (
        requestedNumber !== phone.number ||
        (await invoke("auth")).state !== "authorizationStateWaitCode"
      ) {
        await invoke("phone", { value: phone.number });
        requestedNumber = phone.number;
      }
      await checkAuth();
    },
    [["Use QR code", qrLogin]],
    undefined,
    methodLogin,
  );
  const region = $("#login select"),
    input = $("#login input");
  region.value = draftRegion;
  input.value = draftPhone;
  function preview() {
    const number = tools.parse(input.value, region.value);
    if (number?.country && /^(\+|00)/.test(input.value.trim())) {
      region.value = number.country;
      input.value = number.nationalNumber;
    }
    draftRegion = region.value;
    draftPhone = input.value;
    $("#login .phoneInput span").textContent = tools.prefix(region.value);
    input.placeholder =
      region.value === "ID" ? "812 3456 7890" : "Phone number";
    $("#login .phoneHint").textContent = number
      ? "Telegram number  " + number.formatInternational()
      : "A local number or a full number starting with + is accepted.";
  }
  input.oninput = preview;
  region.onchange = () => {
    preview();
    input.focus();
  };
  preview();
}
function codeLogin(info) {
  const [title, desc] = codeInstructions(info);
  const options = [];
  if (info.next)
    options.push([
      "Resend code",
      async () => {
        await invoke("resend");
        await checkAuth();
      },
    ]);
  options.push(["Use QR code instead", qrLogin]);
  const note = !info.next
    ? '<small class="phoneHint">Telegram hasn’t offered another code. Check the number with Back or use QR sign-in.</small>'
    : "";
  formStep(
    "code",
    desc,
    field("value", "Login code") + note,
    "Verify",
    sendAuth("code"),
    options,
    title,
    phoneLogin,
  );
  const input = $("#login input");
  input.autocomplete = "one-time-code";
  if (info.length) input.inputMode = "numeric";
  if (!info.next) return;
  const button = $("#login [data-choice='0']");
  const until = Date.now() + info.timeout * 1000;
  function tick() {
    if (!button.isConnected) return;
    const left = Math.max(0, Math.ceil((until - Date.now()) / 1000));
    const label = "Resend via " + deliveryName(info.next);
    button.textContent = left ? label + " in " + left + "s" : label;
    button.disabled = left > 0;
    if (left) authTimer = setTimeout(tick, 1000);
  }
  tick();
}
function sendAuth(op) {
  return async ({ value }) => {
    await invoke(op, { value: op === "password" ? value : value.trim() });
    await checkAuth();
  };
}
function pollAuth() {
  clearTimeout(authTimer);
  authTimer = setTimeout(guard(checkAuth), 950);
}
let profileRequest = 0, lastProfileCheck = 0;
function showProfile(name, photo) {
  const label = name.trim() || "Telegram";
  const initials = label.split(/\s+/u).slice(0, 2)
    .map(word => Array.from(word)[0]).join("").toUpperCase();
  const avatar = $(".accountAvatar");
  $("#account strong").textContent = label;
  $("#account strong").title = label;
  avatar.textContent = initials;
  if (!photo) return;
  const img = new Image();
  img.alt = "";
  img.decoding = "async";
  img.onerror = () => {
    if (img.parentElement === avatar) avatar.textContent = initials;
  };
  img.src = photo;
  avatar.replaceChildren(img);
}
async function refreshProfile() {
  const request = ++profileRequest;
  lastProfileCheck = Date.now();
  try {
    const profile = await invoke("myProfile");
    if (request === profileRequest) showProfile(profile.name, profile.photo);
  } catch {
    // A slow or offline profile lookup must not interrupt the drive.
  }
}
async function checkAuth() {
  const previous = $("#login form");
  const info = await invoke("auth");
  if (previous && !previous.isConnected) return;
  const { state, qr } = info;
  if (state !== "authorizationStateReady" && lastProfileCheck) {
    profileRequest++;
    lastProfileCheck = 0;
    showProfile("Telegram", null);
  }
  switch (state) {
    case "authorizationStateWaitTdlibParameters":
      return welcome();
    case "authorizationStateWaitPhoneNumber":
      return phoneLogin();
    case "authorizationStateWaitOtherDeviceConfirmation":
      if (!$("#login .qr img"))
        formStep(
          "qr",
          "On your phone, open Telegram → Settings → Devices → Link Desktop Device.",
          '<div class="qr"><img alt="Telegram sign-in QR code" width="180" height="180"></div>',
          null,
          null,
          [["Use phone number", leaveQr]],
        );
      if (qr) $("#login .qr img").src = "data:image/svg+xml;base64," + qr;
      return pollAuth();
    case "authorizationStateWaitCode":
      return codeLogin(info);
    case "authorizationStateWaitPassword":
      return formStep(
        "password",
        "Enter your Telegram two-step verification password.",
        field("value", "Password", "password"),
        "Verify",
        sendAuth("password"),
      );
    case "authorizationStateWaitEmailAddress":
      return formStep(
        "email",
        "Telegram requires an email address.",
        field("value", "Email", "email"),
        "Continue",
        sendAuth("email"),
      );
    case "authorizationStateWaitEmailCode":
      return formStep(
        "email",
        "Enter the verification code sent to your email.",
        field("value", "Verification code"),
        "Continue",
        sendAuth("emailCode"),
      );
    case "authorizationStateReady": {
      void refreshProfile();
      draftPhone = requestedNumber = "";
      let last = 0;
      try { last = Number(localStorage.getItem("channel")); } catch {}
      if (last && initialPage) {
        initialPage = false;
        try {
          const d = await invoke("index", { chat: last });
          driveTitle = localStorage.getItem("driveTitle") || "My Drive";
          loadDrive(d);
          return openDrive();
        } catch {}
      }
      return pickDrive();
    }
    case undefined:
    case null:
    case "authorizationStateWaitEncryptionKey":
      return pollAuth();
    default:
      formStep(
        "api",
        "Telegram returned " + state + ". Retry or relaunch TeleDrive.",
        "",
        "Retry",
        checkAuth,
        [],
        "Sign-in unavailable",
      );
  }
}
async function pickDrive() {
  if (jobs.some(active))
    throw Error("Finish or cancel pending transfers before switching drives.");
  formStep(
    "drive",
    "Looking for your existing Telegram channels…",
    "",
    "",
    null,
  );
  const options = await invoke("chats");
  formStep(
    "drive",
    "Select your existing private TeleDrive channel. Scanning does not edit or re-upload any files.",
    `<select required name="id"><option value="">Choose a channel</option>${options.map((c) => `<option value="${c.id}">${esc(c.title)} · ${c.id}</option>`).join("")}</select>`,
    "Scan existing drive",
    async ({ id }) => {
      driveTitle = options.find((c) => String(c.id) === id).title;
      await syncDrive(Number(id));
    },
    [["Refresh channels", pickDrive]],
  );
}
async function syncDrive(chat, password = "") {
  if (jobs.some((j) => j.state === "Running"))
    throw Error("Pause transfers before rescanning.");
  formStep(
    "scan",
    "Reading channel history and file captions. Originals stay in Telegram.",
    '<div class="scan"><div class="meter"><i></i></div><small>Starting…</small></div>',
    "",
    null,
  );
  scanInterval = setInterval(
    guard(async () => {
      const n = await invoke("scanned");
      if ($(".scan small"))
        $(".scan small").textContent = n.toLocaleString() + " messages scanned";
    }),
    700,
  );
  let data;
  try {
    data = await invoke("scan", { chat, password });
  } catch (e) {
    return formStep(
      "error",
      String(e),
      "",
      "Try again",
      () => syncDrive(chat),
      [["Choose a channel", pickDrive]],
      "Scan interrupted",
    );
  }
  loadDrive(data);
  if (data.locked && data.hasBackup) {
    formStep(
      "recover",
      data.locked +
        " encrypted records need a recovery key. Your passphrase stays on this Mac.",
      field("password", "Recovery passphrase", "password"),
      "Unlock",
      (p) => syncDrive(chat, p.password),
      [["View readable files only", () => reviewDrive(data)]],
    );
  } else reviewDrive(data);
}
function reviewDrive(d) {
  formStep(
    "review",
    driveTitle + " · Review the local index before browsing.",
    `<dl><dt>Files</dt><dd>${files.length}</dd><dt>Folders</dt><dd>${folders.length}</dd><dt>Storage used</dt><dd>${bytes(sum(files))}</dd><dt>Locked</dt><dd>${d.locked}</dd><dt>Incomplete</dt><dd>${d.broken}</dd></dl>`,
    "Open My Drive",
    openDrive,
    [["Choose a different drive", pickDrive]],
  );
}
// Message IDs are stable within one channel. Keep the same objects for
// selections, open previews and edits while replacing their metadata.
let driveFiles = new Map(),
  driveGeneration = 0,
  editRevision = 0;
function savedFolders(chat) {
  try {
    const value = JSON.parse(localStorage.getItem("folders" + chat) || "[]");
    return Array.isArray(value) ? value.filter(name => typeof name === "string" && name.trim()) : [];
  } catch {
    return [];
  }
}
function loadDrive(d) {
  const sameDrive = activeChat === d.chat;
  if (!sameDrive) {
    driveGeneration++;
    offlineIds.clear();
    thumbnails.clear();
    driveFiles.clear();
    selected.clear();
    selecting = false;
    historyStack = [{ page: "My Drive" }];
    page = "My Drive";
    pos = 0;
    if (viewer.open) viewer.close();
    jobs.length = 0;
    allowWrite = false;
  }
  activeChat = d.chat;
  const names = new Set([
    ...d.folders,
    ...savedFolders(d.chat),
  ]);
  for (const f of d.files) if (f.path) names.add(f.path);
  const ids = new Map(Array.from(names, (name, i) => [name, i]));
  // Resolve the old indices before replacing the folder array. A removed
  // folder must never silently point to the next folder at that index.
  const remap = (p) =>
    typeof p === "number" ? (ids.get(folders[p]) ?? "My Drive") : p;
  page = remap(page);
  for (const state of historyStack) state.page = remap(state.page);
  folders.length = 0;
  for (const name of names) folders.push(name);
  const nextFiles = new Map();
  files.length = 0;
  for (const f of d.files) {
    const entry = driveFiles.get(f.id) || f;
    if (entry !== f) Object.assign(entry, f);
    entry.folder = ids.get(f.path) ?? null;
    nextFiles.set(f.id, entry);
    files.push(entry);
  }
  driveFiles = nextFiles;
  if (viewer.open && current) {
    if (!driveFiles.has(current.id)) viewer.close();
    else {
      const count = galleryItems.length;
      galleryItems = galleryItems.filter((item) => driveFiles.has(item.id));
      galleryIndex = galleryItems.indexOf(current);
      if (count !== galleryItems.length) refreshFilmstrip();
      refreshViewerInfo();
    }
  }
  $("#account small").title = driveTitle;
  $("#account small").textContent = d.locked
    ? d.locked + " locked"
    : d.broken
      ? d.broken + " incomplete"
      : d.encrypted
        ? "Encrypted drive"
        : driveTitle || "My Drive";
}
async function openDrive() {
  try {
    localStorage.setItem("channel", activeChat);
    localStorage.setItem("driveTitle", driveTitle);
  } catch { /* Browsing still works without a saved startup drive. */ }
  historyStack = [{ page: "My Drive" }];
  pos = 0;
  go("My Drive", false);
  login.close();
  await refreshJobs();
  await refreshBackups();
}
async function readStats() {
  const s = await invoke("stats");
  cache = s.cache;
  deviceFree = s.free;
  preferences = s.settings;
  version = s.version;
  limit = preferences.parallel;
  delayNew = !!preferences.delayNew;
}
function desktopSettings() {
  const options = (arr, value) =>
    arr
      .map((n) => `<option ${n === value ? "selected" : ""}>${n}</option>`)
      .join("");
  dialog(
    "Drive settings",
    `<p>${esc(driveTitle)} · TeleDrive v${esc(version)}</p>
 <label>Parallel transfers<select id="parallel">${options([1, 2, 3, 4], limit)}</select></label>
 <label>New uploads<select id="auto"><option>Start automatically</option><option ${delayNew ? "selected" : ""}>Add paused</option></select></label>
 <label>Preview cache (GB)<select id="budget">${options([1, 5, 10, 20, 50], preferences.gb)}</select></label>
 <label>Expire after (days)<select id="expiry">${options([1, 3, 7, 14, 30], preferences.days)}</select></label>
 <label>Clear on quit<select id="exit"><option>No</option><option ${preferences.exit ? "selected" : ""}>Yes</option></select></label>
 <small>Thumbnails have a separate 500 MB budget. Downloads stay on disk until you remove them.</small>
 <div class="settingsLinks"><button type="button" id="update">${icon("refresh-cw")} Check for updates</button></div>`,
    "Save changes",
    () => {
      const prefs = {
        parallel: +$("#parallel").value,
        delayNew: !!$("#auto").selectedIndex,
        gb: +$("#budget").value,
        days: +$("#expiry").value,
        exit: !!$("#exit").selectedIndex,
      };
      invoke("preferences", prefs)
        .then(readStats)
        .then(render)
        .catch(reportError);
    },
  );
  $("#update").onclick = guard(async () => {
    sheet.close();
    await checkUpdate();
  });
  sheet.querySelector(".actions button").onclick = () => sheet.close();
  draw();
}
function restartPrompt(installed) {
  dialog(
    "Update installed",
    `<p>TeleDrive ${esc(installed)} is ready. Restart TeleDrive to use the new version.</p><p role="alert" hidden></p>`,
    "Restart now",
    () => {
      const button = $("#sheet .primary");
      const message = $("#sheet [role=alert]");
      button.disabled = true;
      button.textContent = "Restarting…";
      invoke("restart").catch((error) => {
        message.textContent = String(error);
        message.hidden = false;
        button.disabled = false;
        button.textContent = "Restart now";
      });
      return false;
    },
  );
  $("#sheet .actions button").textContent = "Later";
}

async function installUpdate(next) {
  dialog(
    "Installing update",
    "<p>Downloading and verifying the signed package…</p>",
    "Close",
    () => {},
  );
  const progress = $("#sheet form");
  progress.querySelector(".actions").remove();
  sheet.dataset.installing = "true";
  const keepOpen = (e) => e.preventDefault();
  sheet.addEventListener("cancel", keepOpen);
  try {
    await invoke("install", { version: next });
    if (!progress.isConnected || !sheet.open) return;
    sheet.close();
    restartPrompt(next);
  } catch (error) {
    if (!progress.isConnected || !sheet.open) return;
    sheet.close();
    dialog("Update failed", `<p>${esc(String(error))}</p>`, "Close", () => {});
    $("#sheet .actions button").hidden = true;
  } finally {
    delete sheet.dataset.installing;
    sheet.removeEventListener("cancel", keepOpen);
  }
}

async function checkUpdate() {
  dialog(
    "Software update",
    "<p>Checking GitHub Releases…</p>",
    "Close",
    () => {},
  );
  const old = $("#sheet form");
  try {
    const result = await invoke("check");
    if (!old.isConnected || !sheet.open) return;
    sheet.close();
    if (result.installed) return restartPrompt(result.installed);
    dialog(
      "Software update",
      `<p>TeleDrive ${esc(result.current)}</p><p>${result.next ? "Version " + esc(result.next) + " is available. The app will verify its signature before installation." : "No newer stable release found."}</p>`,
      result.next ? "Install update" : "Done",
      () => {
        if (result.next) setTimeout(() => installUpdate(result.next), 0);
      },
    );
  } catch (e) {
    old.querySelector("p").textContent = String(e);
  }
}
function confirmWrite(fn) {
  if (allowWrite) return guard(fn)();
  dialog(
    "Enable changes?",
    `<p>Selected channel: <b>${esc(driveTitle)}</b> (${activeChat}).</p><p>Uploads and edits will be sent to this channel. Only continue if this is your private TeleDrive channel.</p>`,
    "Enable for this session",
    () => {
      allowWrite = true;
      setTimeout(guard(fn), 0);
    },
  );
}
async function updateEntry(f, changes, redraw = true) {
  if (!allowWrite) {
    if (viewer.open) viewer.close();
    confirmWrite(() => updateEntry(f, changes));
    return;
  }
  if (driveFiles.get(f.id) !== f) throw Error("File no longer available");
  const updated = await invoke("edit", { id: f.id, ...changes });
  if (driveFiles.get(f.id) !== f) return;
  editRevision++;
  const index = folders.indexOf(updated.path);
  Object.assign(f, updated, { folder: index < 0 ? null : index });
  if (current === f && viewer.open) refreshViewerInfo();
  if (redraw) render();
}
async function updateEntries(entries, changes) {
  const generation = driveGeneration;
  try {
    for (const f of entries) {
      if (generation !== driveGeneration) return;
      await updateEntry(f, changes, false);
      selected.delete(f);
    }
  } finally {
    if (generation === driveGeneration) {
      if (!selected.size) selecting = false;
      render();
    }
  }
}
function moveNative(entries) {
  dialog(
    "Move files",
    '<select><option value="">My Drive</option>' +
      folders.map((n) => `<option>${esc(n)}</option>`).join("") +
      "</select>",
    "Move",
    () => {
      const value = $("#sheet select").value;
      setTimeout(
        () =>
          confirmWrite(() => updateEntries(entries, { folder: value })),
        0,
      );
    },
  );
}
function desktopFileMenu(e, f) {
  const edit = (values) => () => confirmWrite(() => updateEntry(f, values));
  popup(e, [
    ["eye", "Preview", () => preview(f)],
    ["info", "File details", () => details(f)],
    ["download", "Download", () => download(f)],
    ["star", f.fav ? "Unfavorite" : "Add to favorites", edit({ fv: !f.fav })],
    [
      "pencil",
      "Rename",
      () =>
        nameBox("Rename file", f.name, (name) => {
          setTimeout(edit({ name }), 0);
        }),
    ],
    ["folder-input", "Move to folder", () => moveNative([f])],
    [
      "archive",
      f.archived ? "Unarchive" : "Archive",
      edit({ ar: !f.archived, hd: false }),
    ],
    [
      "eye-off",
      f.hidden ? "Unhide" : "Hide",
      edit({ hd: !f.hidden, ar: false }),
    ],
    [
      f.trash ? "undo-2" : "trash-2",
      f.trash ? "Restore" : "Move to trash",
      edit({ trash: !f.trash }),
    ],
  ]);
}
function desktopFolderMenu(id) {
  const name = folders[id];
  return [
    ["folder-open", "Open", () => {
      const index = folders.indexOf(name);
      go(index < 0 ? "My Drive" : index);
    }],
    [
      "upload",
      "Upload here",
      () => desktopTransfer("upload", { folder: name }),
    ],
  ];
}
function desktopBackups() {
  const icons = ["Manual", "Hourly", "Daily", "Weekly"];
  const intervals = [0, 1, 24, 168];
  work.innerHTML = `<div class="heading between"><div><h2>Folder backups</h2><small>Mac → ${esc(driveTitle)}</small></div>${btn("Add folder", "folder-plus", "nativeFolder", "outline")}</div>
 <div class="box">${
   backups
     .filter((b) => b.name.toLowerCase().includes(query.value.toLowerCase()))
     .map(
       (b, i) =>
         `<div class="job">${folderIcon(i + 1000)}<div class="grow"><strong>${esc(b.name)}</strong><small>${icons[intervals.indexOf(b.interval)]} · ${b.last ? "Last scan " + new Date(b.last).toLocaleString() : "Not scanned yet"}</small></div>${btn("Back up", "cloud-upload", "snapshot:" + b.id, "outline")}${action("Schedule", "settings-2", "schedule:" + b.id)}${action("Remove backup", "x", "removeBackup:" + b.id)}</div>`,
     )
     .join("") ||
   blank(
     "folder-sync",
     "Select a folder on your Mac",
     "Choose a folder to back up its contents to this drive.",
   )
 }</div>
 <p class="hint">Runs while TeleDrive is open on this drive. Subfolders are included. Hidden folder contents and symbolic links are skipped. Files with matching SHA-256 hashes are skipped. Changed files are kept as new versions.</p>${btn("View transfers", "arrow-up-down", "transfers", "link")}`;
}
async function refreshBackups(op = "profiles", params = {}) {
  const rows = await invoke(op, params);
  backups.splice(0, backups.length, ...rows);
  if (page === "Backups") render();
}
function backupAction(act, id) {
  const b = backups.find((b) => b.id === id);
  if (act === "nativeFolder")
    return guard(() => refreshBackups("chooseBackup"))();
  if (act === "snapshot") return desktopTransfer("snapshot", { id });
  if (act === "removeBackup")
    return dialog(
      "Stop backing up this folder?",
      "<p>Queued transfers and files in Telegram will remain.</p>",
      "Remove",
      () => guard(() => refreshBackups("removeBackup", { id }))(),
    );
  if (act === "schedule") {
    dialog(
      "Backup schedule",
      `<p>Upload new or changed files in ${esc(b.name)} to ${esc(driveTitle)} automatically when this drive is active. The first scan may start within a minute.</p><select id="interval">${[
        [0, "Manual"],
        [1, "Hourly"],
        [24, "Daily"],
        [168, "Weekly"],
      ]
        .map(
          ([n, label]) =>
            `<option value="${n}" ${b.interval === n ? "selected" : ""}>${label}</option>`,
        )
        .join("")}</select>`,
      "Save schedule",
      () => {
        const hours = +$("#interval").value;
        const run = () => refreshBackups("scheduleBackup", { id, hours });
        setTimeout(() => (hours ? confirmWrite(run) : guard(run)()), 0);
      },
    );
  }
}
function desktopAction(act, arg) {
  const command = {
    toggle: "",
    toggleAll: "",
    cancel: "remove",
    remove: "remove",
    retry: "retry",
    retryAll: "retry",
    clearHistory: "clear",
  };
  if (Object.hasOwn(command, act)) {
    const j = jobs.find((x) => x.id === +arg);
    const action =
      command[act] ||
      ((j ? canPause(j) : jobs.some(canPause)) ? "pause" : "resume");
    const run = () =>
      invoke("control", { action, id: Number(arg) || 0 }).then(refreshJobs);
    const needsWrite = (j ? [j] : jobs).some(
      (job) => uploaded(job) &&
        ((action === "retry" && job.state === "Failed") ||
         (action === "resume" && job.state === "Paused")),
    );
    if (needsWrite) confirmWrite(run);
    else guard(run)();
    return true;
  }
  if (act === "cache") {
    dialog(
      "Clear preview cache?",
      "<p>Your downloads and Telegram files will stay intact.</p>",
      "Clear cache",
      () => {
        thumbnails.clear();
        offlineIds.clear();
        try { localStorage.removeItem("video-positions"); } catch {}
        invoke("clear").then(readStats).then(render).catch(reportError);
      },
    );
    return true;
  }
  if (["nativeFolder", "schedule", "snapshot", "removeBackup"].includes(act)) {
    backupAction(act, Number(arg));
    return true;
  }
  if (["trash", "star", "move"].includes(act)) {
    const entries = [...selected];
    if (act === "move") moveNative(entries);
    else {
      const changes =
        act === "star" ? { fv: true } : { trash: page !== "Trash" };
      confirmWrite(() => updateEntries(entries, changes));
    }
    return true;
  }
  return false;
}
function desktopTransfer(op, p = {}) {
  const run = async () => {
    const prev = jobs.length;
    await invoke(op, {
      folder: typeof page === "number" ? folders[page] : "",
      paused: op !== "download" && delayNew,
      ...p,
    });
    await refreshJobs();
    if (op === "snapshot") {
      await refreshBackups();
      if (jobs.length === prev) toast("No new files to upload");
    }
    if (jobs.length > prev) {
      if (viewer.open) viewer.close();
      tab = op === "download" ? "Downloads" : "Uploads";
      go("Transfers");
    }
  };
  if (op === "download") guard(run)();
  else confirmWrite(run);
}
// Polling, queue actions and scheduled backups can all request a refresh.
// Apply them in order and only acknowledge a completed upload once its
// library snapshot has loaded successfully.
let pendingRefresh = Promise.resolve();
function refreshJobs() {
  const generation = driveGeneration;
  const refresh = pendingRefresh.then(() => {
    if (generation === driveGeneration) return readJobs(generation);
  });
  pendingRefresh = refresh.catch(() => {});
  return refresh;
}
async function readJobs(generation) {
  if (!activeChat) return;
  const chat = activeChat,
    rows = await invoke("jobs");
  if (generation !== driveGeneration) return;
  const prev = new Map(jobs.map((j) => [j.id, j]));
  let changed = jobs.length !== rows.length,
    completed = false;
  const t = performance.now();
  for (const j of rows) {
    const before = prev.get(j.id);
    if (before?.state !== j.state || before?.action !== j.action)
      changed = true;
    if (j.state === "Completed" && before?.state !== "Completed" && uploaded(j))
      completed = true;
    j.t = t;
    j.rate =
      before && t > before.t
        ? Math.max(
            0,
            ((j.done - before.done) * j.file.size * 1000) / (t - before.t),
          )
        : 0;
  }
  if (completed) {
    // An edit may finish while the native bridge is returning a large index.
    // Never let an older snapshot undo the acknowledged edit.
    let data, revision;
    do {
      revision = editRevision;
      data = await invoke("library");
      if (generation !== driveGeneration || data.chat !== chat) return;
    } while (revision !== editRevision);
    loadDrive(data);
  }
  jobs.length = 0;
  for (const row of rows) jobs.push(row);
  if (completed || (changed && (page === "Transfers" || page === "Storage")))
    render();
  else if (changed) {
    summary();
    draw($("#strip"));
    draw($("#storage"));
  } else progress();
}
function windowButton() {
  if (!window.__TAURI__?.window) return "";
  return (
    '<button type="button" class="windowZoom" aria-label="Maximize window" title="Maximize window">' +
    icon("maximize-2") +
    "</button>"
  );
}
async function refreshWindowButtons() {
  const win = window.__TAURI__?.window?.getCurrentWindow();
  if (!win) return;
  const full = await win.isFullscreen();
  const maximized = full || (await win.isMaximized());
  const label = full
    ? "Exit full screen"
    : maximized
      ? "Restore window"
      : "Maximize window";
  document.querySelectorAll(".windowZoom").forEach((button) => {
    if (button.dataset.mode === label) return;
    button.title = button.dataset.mode = label;
    button.setAttribute("aria-label", label);
    button.innerHTML = icon(maximized ? "minimize-2" : "maximize-2");
    draw(button);
  });
}
function attachWindowButton(parent) {
  const button = parent.querySelector(".windowZoom");
  if (!button) return;
  button.onclick = guard(async () => {
    const win = window.__TAURI__.window.getCurrentWindow();
    if (await win.isFullscreen()) await win.setFullscreen(false);
    else await win.toggleMaximize();
    await refreshWindowButtons();
  });
  guard(refreshWindowButtons)();
}
if (native) {
  document.body.classList.add("desktop");
  const header = $("main header");
  header.insertAdjacentHTML("beforeend", windowButton());
  attachWindowButton(header);
  let resizeTimer;
  window.addEventListener("resize", () => {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(guard(refreshWindowButtons), 120);
  });
  login.oncancel = (e) => e.preventDefault();
  login.onclick = null;
  login.onclose = null;
  window.addEventListener("focus", () => {
    if (activeChat && !login.open && Date.now() - lastProfileCheck > 300000)
      void refreshProfile();
  });
  $("#account").onclick = (e) =>
    popup(e, [
      ["settings", "Drive settings", desktopSettings],
      ["refresh-cw", "Sync now", guard(() => {
        void refreshProfile();
        return syncDrive(activeChat);
      })],
      ["hard-drive", "Switch drive", guard(pickDrive)],
      ["arrow-up-circle", "Check for updates", guard(checkUpdate)],
    ]);
  $("#upload").onclick = () => desktopTransfer("upload");
  $("#create").onclick = () =>
    nameBox("New folder", "", (name) => {
      if (folders.includes(name) || name.includes("/")) return false;
      const key = "folders" + activeChat;
      try {
        localStorage.setItem(key, JSON.stringify([...savedFolders(activeChat), name]));
      } catch {
        toast("Unable to save this folder on your Mac.");
        return false;
      }
      folders.push(name);
      go(folders.length - 1);
      toast("Folder path syncs with its first file");
    });
  $("#storage").onclick = guard(async () => {
    await readStats();
    go("Storage");
  });
  window.ondrop = (e) => e.preventDefault();
  window.ondragover = (e) => e.preventDefault();
  window.__TAURI__.event.listen("local-drop", () => {
    if (!document.querySelector("dialog[open]") && activeChat)
      desktopTransfer("drop");
  });
  document.addEventListener(
    "error",
    (e) => {
      const img = e.target;
      if (img instanceof HTMLImageElement && img.closest(".thumb,.tile")) {
        img.replaceWith(document.createTextNode("No thumbnail"));
      }
    },
    true,
  );
  // Timers stop during system sleep. Reconcile when the clock moves
  // forward again, without restarting paused transfers or re-sending edits.
  let lastTick = Date.now(), lastRecovery = 0;
  function recoverDrive() {
    if (!activeChat || login.open || Date.now() - lastRecovery < 3000) return;
    lastRecovery = Date.now();
    viewer.querySelector("video")?.dispatchEvent(new Event("drive-wake"));
    if (viewer.open && current?.type === 1 && !sheet.open)
      viewer.querySelector("#retryPreview")?.click();
    thumbnails.reset();
    thumbnails.watch($("#files"));
    thumbnails.schedule();
    refreshJobs().catch(reportError);
    if (page === "Storage") readStats().then(() => {
      if (page === "Storage") render();
    }).catch(reportError);
  }
  window.addEventListener("online", recoverDrive);
  setInterval(() => {
    const now = Date.now();
    if (now - lastTick > 8000) recoverDrive();
    lastTick = now;
  }, 2500);
  window.addEventListener("unhandledrejection", (e) => reportError(e.reason));
  setInterval(() => {
    if (activeChat && backups.some((b) => b.interval) && !polling)
      guard(async () => {
        await refreshJobs();
        await refreshBackups();
      })();
  }, 15000);
  setInterval(() => {
    if (
      !polling &&
      jobs.some((j) => ["Pending", "Running"].includes(j.state))
    ) {
      polling = true;
      refreshJobs()
        .catch(reportError)
        .finally(() => (polling = false));
    }
  }, 900);
  render();
  formStep("welcome", "Opening your local session…", "", "", null);
  readStats()
    .then(checkAuth)
    .then(async () => {
      if (!login.querySelector("form h1")) return;
      const ready = await invoke("shown");
      if (ready?.testDrive) {
        // The isolated macOS smoke test must decode a real binary IPC response.
        loadDrive(ready.testDrive);
        if (ready.testDrive.files[0]?.type === 1) {
          login.close();
          go("Videos");
          await preview(visible[0]);
          const video = $("#viewer video");
          video.muted = true;
          let stalls = 0, sought = false, frames = 0, dropped = 0, presented = 0;
          const measure = () => {
            const quality = video.getVideoPlaybackQuality();
            frames = Math.max(frames, quality.totalVideoFrames);
            dropped = Math.max(dropped, quality.droppedVideoFrames);
          };
          const sampleFrame = (_, data) => {
            presented = data.presentedFrames;
            if (!video.ended) video.requestVideoFrameCallback(sampleFrame);
          };
          video.requestVideoFrameCallback?.(sampleFrame);
          video.onwaiting = () => {
            if (!video.seeking && video.currentTime > 0) stalls++;
          };
          video.ontimeupdate = () => {
            measure();
            if (ready.testSeek && !sought && video.currentTime >= 2) {
              sought = true;
              video.currentTime = video.duration - 2;
            }
          };
          video.onended = () => {
            measure();
            invoke("shown", {
              decoded: (!ready.testSeek || sought) && video.videoWidth > 0 &&
                video.currentTime >= video.duration - 0.1,
              video: { frames, dropped, presented, stalls, sought },
            });
          };
          return;
        }
        go("Images");
        const img = $("#files img");
        img.onload = () => invoke("shown", { decoded: img.naturalWidth === 800 });
        login.close();
      }
    })
    .catch(reportError);
}
async function quickLook(f, convert) {
  const status = $("#viewer footer"),
    label = status.textContent;
  status.textContent = "Preparing a temporary copy · " + bytes(f.size);
  try {
    await invoke("quicklook", { id: f.id, convert });
    status.textContent = label;
  } catch (e) {
    status.textContent = String(e);
  }
}
