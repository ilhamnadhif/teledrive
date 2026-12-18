const work = $("#workspace"),
  selected = new Set(),
  jobs = [],
  backups = [];
let selecting = false,
  nextId = files.length,
  tab = "All",
  limit = 2,
  delayNew = false,
  cache = 983040,
  deviceFree = 78383153152,
  sequence = 0;
const sum = (arr) => arr.reduce((n, f) => n + (f.size || 0), 0);
const active = (j) => ["Running", "Pending", "Paused"].includes(j.state);
const canPause = (j) =>
  j.state === "Running" || (native && j.state === "Pending");
const uploaded = (j) => j.kind === "Upload";
const left = (j) => (j.file.size || 0) * (1 - j.done);
const speed = (j) =>
  native ? j.rate || 0 : Math.max(16384, Math.ceil((j.file.size || 0) / 24));
const btn = (label, i, act, style = "", compact = false) =>
  `<button class="${style}" data-do="${act}" title="${label}" aria-label="${label}">${i ? icon(i) : ""}${compact ? "" : label}</button>`;
const action = (label, i, act) => btn(label, i, act, "", true);
const path = (f) => f.path || folders[f.folder] || "My Drive";
const blank = (i, title, sub) =>
  `<div class="placeholder">${icon(i)}<h2>${title}</h2><p>${sub}</p></div>`;
const queue = (file, kind, state, done = 0) => {
  const job = { id: sequence++, file, kind, state, done };
  jobs.push(job);
  return job;
};
function queueUpload(f) {
  queue(f, "Upload", delayNew ? "Paused" : "Pending");
  schedule();
}
function recordDownload(f) {
  queue(f, "Download", "Completed", 1);
  summary();
  if (page === "Transfers") render();
}
function schedule() {
  let slots = limit - jobs.filter((j) => j.state === "Running").length;
  for (const j of jobs)
    if (j.state === "Pending" && slots > 0) {
      j.state = "Running";
      slots--;
    }
}
function split() {
  const groups = [...types, "Trash"].map((name, i) => ({
    name, count: 0, color: ink[i] || "#bcc5d0", size: 0,
  }));
  for (const f of files) {
    const group = groups[f.trash ? types.length : f.type];
    group.count++;
    group.size += f.size || 0;
  }
  return groups.filter((s) => s.count);
}
function summary() {
  const total = sum(files),
    segments = split();
  $("#storage").innerHTML =
    `<span class="between"><span>${icon("cloud")} Storage</span>${icon("chevron-right")}</span><span class="meter">${segments.map((s) => `<i style="background:${s.color};width:${(s.size / (total || 1)) * 100}%"></i>`).join("")}</span><small><b>${bytes(total)}</b> · ${files.length} files</small>`;
  $("#storage").classList.toggle("active", page === "Storage");
  const waiting = jobs.filter(active),
    up = waiting.filter(uploaded),
    failed = jobs.filter((j) => j.state === "Failed").length;
  const nav = $('[data-page="Transfers"]');
  nav.querySelector("b")?.remove();
  if (waiting.length + failed)
    nav.insertAdjacentHTML("beforeend", `<b>${waiting.length + failed}</b>`);
  const strip = $("#strip");
  strip.hidden = page === "Transfers";
  const running = waiting.some(canPause);
  strip.innerHTML = `<button data-do="${up.length ? "pending" : "transfers"}" class="openJobs"><span class="status">${icon(waiting.length ? "cloud-upload" : "cloud")}</span><span><strong>${up.length ? up.length + " " + (running ? "uploads in queue" : "uploads pending") : waiting.length ? waiting.length + " downloads" : "Transfers"}</strong><small id="progressLabel"></small></span></button><div class="meter" id="totalProgress"><i></i></div>${failed ? btn(failed + " failed", "circle-alert", "failed", "warn") : ""}${waiting.length ? action(running ? "Pause all" : "Resume all", running ? "pause" : "play", "toggleAll") : ""}${action("Open transfers", "chevron-right", "transfers")}`;
  $("#totalProgress").hidden = !waiting.length;
  progress();
}
function progress() {
  const waiting = jobs.filter(active),
    running = waiting.filter((j) => j.state === "Running");
  const total = sum(waiting.map((j) => j.file)),
    remaining = waiting.reduce((n, j) => n + left(j), 0);
  $("#totalProgress i").style.width =
    (total ? 100 * (1 - remaining / total) : 0) + "%";
  $("#progressLabel").textContent = waiting.length
    ? (running.length
        ? bytes(running.reduce((n, j) => n + speed(j), 0)) + "/s"
        : "Paused") +
      " · " +
      bytes(remaining) +
      " left"
    : "No active transfers";
  if (page !== "Transfers") return;
  for (const j of jobs) {
    const row = $("#job" + j.id);
    if (!row) continue;
    const bar = row.querySelector(".meter i");
    if (bar) bar.style.width = j.done * 100 + "%";
    const note = row.querySelector(".note");
    if (note)
      note.textContent = j.action
        ? "Finishing current part…"
        : j.state === "Running" && !speed(j)
          ? "Starting…"
          : j.state === "Running"
            ? Math.floor(j.done * 100) +
              "% · " +
              bytes(speed(j)) +
              "/s · " +
              Math.ceil(left(j) / speed(j)) +
              "s left"
            : j.state === "Paused"
              ? Math.floor(j.done * 100) + "% · Paused"
              : j.state === "Failed"
                ? j.error || "Connection interrupted"
                : j.state;
  }
}
function complete(j) {
  j.done = 1;
  j.state = "Completed";
  if (uploaded(j)) {
    j.file.added = Date.now();
    files.unshift(j.file);
  } else cache += j.file.size || 0;
}
if (!native)
  setInterval(() => {
    let changed = false;
    for (const j of jobs)
      if (j.state === "Running") {
        j.done += speed(j) / Math.max(1, j.file.size || 0);
        if (j.done >= 1) {
          complete(j);
          changed = true;
        }
      }
    if (changed) {
      schedule();
      render();
    } else if (jobs.some((j) => j.state === "Running")) progress();
  }, 1000);
function transferPage(term) {
  const uploadCount = jobs.filter((j) => active(j) && uploaded(j)).length,
    downloadCount = jobs.filter((j) => active(j) && !uploaded(j)).length;
  const count = jobs.filter(active).length,
    running = jobs.some(canPause);
  const tabs = {
    All: () => true,
    Pending: (j) => active(j) && uploaded(j),
    Uploads: uploaded,
    Downloads: (j) => !uploaded(j),
    Failed: (j) => j.state === "Failed",
    Completed: (j) => j.state === "Completed",
  };
  const groups = ["Running", "Paused", "Pending", "Failed", "Completed"];
  const filtered = jobs.filter(
    (j) => tabs[tab](j) && j.file.name.toLowerCase().includes(term),
  );
  const sections = groups
    .map((state) => {
      const arr = filtered.filter((j) => j.state === state);
      if (!arr.length) return "";
      return `<section class="group"><div class="between"><h3>${state === "Running" ? "In progress" : state === "Paused" && tab === "Pending" ? "Paused uploads" : state} <em>${arr.length}</em></h3>${state === "Completed" ? btn("Clear history", "", "clearHistory", "link") : state === "Failed" ? btn("Retry all", "rotate-cw", "retryAll", "link") : ""}</div>
 <div class="box">${arr
   .map((j) => {
     const f = j.file;
     return `<div class="job ${state}" id="job${j.id}">
 <button data-do="inspect:${j.id}" class="tile" title="Transfer details">${thumb(f)}<span>${icon(uploaded(j) ? "arrow-up" : "arrow-down")}</span></button>
 <div class="grow"><strong>${esc(f.name)}</strong><small>${bytes(f.size)} · ${uploaded(j) ? "To " + esc(path(f)) : "To Downloads"}</small></div>
 <div class="process">${active(j) && state !== "Pending" ? '<div class="meter"><i></i></div>' : ""}<small class="note"></small></div>
 <div class="controls">${active(j) ? action(canPause(j) ? "Pause" : state === "Paused" ? "Resume" : "Start now", canPause(j) ? "pause" : "play", "toggle:" + j.id) : state === "Failed" ? action("Retry", "rotate-cw", "retry:" + j.id) : action("File details", "info", "inspect:" + j.id)}${state !== "Completed" ? action("Cancel transfer", "x", "cancel:" + j.id) : action("Remove from history", "x", "remove:" + j.id)}</div></div>`;
   })
   .join("")}</div></section>`;
    })
    .join("");
  work.innerHTML = `<div class="between heading"><div><h2>Transfer queue</h2><small>${count} unfinished · ${uploadCount} upload${uploadCount === 1 ? "" : "s"} · ${downloadCount} download${downloadCount === 1 ? "" : "s"}</small></div>${count ? btn(running ? "Pause all" : "Resume all", running ? "pause" : "play", "toggleAll", "outline") : ""}${action("Transfer settings", "settings-2", "settings")}</div>
 <div class="tabs">${Object.keys(tabs)
   .map(
     (t) =>
       `<button data-do="tab:${t}" class="${tab === t ? "chosen" : ""}" title="${t === "Pending" ? "Unfinished uploads" : t}">${t} <em>${jobs.filter(tabs[t]).length}</em></button>`,
   )
   .join("")}</div>
 ${sections || blank("circle-check", "Nothing here", term ? "Try another file name." : "Choose Upload or drop files into this window.")}
 <p class="hint">${native ? "Uploads pause after the current part. A canceled upload may leave parts in Telegram." : "Local simulation · No files are sent to Telegram. Completed uploads appear in My Drive."}</p>`;
}
function storagePage() {
  const total = sum(files),
    segments = split();
  let start = 0;
  const ring = segments
    .map((s) => {
      const a = start;
      start += (s.size / (total || 1)) * 100;
      return s.color + " " + a + "% " + start + "%";
    })
    .join(",");
  work.innerHTML = `<div class="heading between"><div><h2>Storage overview</h2><small>${native ? "Telegram" : "Demo drive"} · Includes files in Trash</small></div>${btn("Transfers", "arrow-up-down", "transfers", "outline")}</div>
 <div class="box usage"><div class="ring" style="background:conic-gradient(${ring})"><div><b>${bytes(total)}</b><small>${files.length} files</small></div></div>
 <div class="legend">${segments.map((s) => `<button data-do="open:${s.name}"><i style="background:${s.color}"></i>${s.name}<em>${s.count}</em><b>${bytes(s.size)}</b>${icon("chevron-right")}</button>`).join("")}</div></div>
 <div class="statistics">${[
   [
     "cloud-upload",
     "Pending uploads",
     bytes(
       jobs
         .filter((j) => active(j) && uploaded(j))
         .reduce((n, j) => n + left(j), 0),
     ),
   ],
   ["database", "Local cache", bytes(cache)],
   ["hard-drive", "Mac available", bytes(deviceFree)],
 ]
   .map(
     ([i, n, val]) =>
       `<div class="box">${icon(i)}<small>${n}</small><b>${val}</b></div>`,
   )
   .join("")}</div>
 <div class="between"><small>${native ? '<span id="diskDetail">Calculating disk use…</span>' : "Mac and cache values are simulated."}</small>${btn("Clear cache", "trash-2", "cache", "link")}</div>
 <div class="between heading"><h2>Largest files</h2>${btn("View all", "arrow-right", "largest", "link")}</div>
 <div class="box">${[...files]
   .filter((f) => !f.trash && !f.hidden && !f.archived)
   .sort((a, b) => b.size - a.size)
   .slice(0, 5)
   .map(
     (f) =>
       `<button class="wide" data-do="details:${f.id}"><div class="tile">${thumb(f)}</div><div class="grow"><strong>${esc(f.name)}</strong><small>${esc(path(f))}</small></div>${bytes(f.size)}${icon("chevron-right")}</button>`,
   )
   .join("")}</div>`;
  if (native) {
    const detail = $("#diskDetail");
    invoke("diskUsage").then(({ previews, telegram }) => {
      detail.textContent = "On disk · Preview database " + bytes(previews) + " · Telegram staging " + bytes(telegram);
    }).catch(() => { detail.textContent = "Disk usage unavailable"; });
  }
}
function backupPage(term) {
  if (native) return desktopBackups();
  work.innerHTML = `<div class="heading between"><div><h2>Folder backups</h2><small>Mac → Demo drive</small></div>${btn("Add folder", "folder-plus", "addFolder", "outline")}</div>
 <div class="box">${
   backups
     .filter((b) => b.name.toLowerCase().includes(term))
     .map(
       (b) =>
         `<div class="job">${folderIcon(b.folder)}<div class="grow"><strong>${esc(b.name)}</strong><small>${b.items.length} files · ${esc(b.schedule)} · ${b.enabled ? "Enabled" : "Paused"}</small></div>${btn("Back up", "cloud-upload", "backup:" + b.id, "outline")}${action("Backup options", "settings-2", "edit:" + b.id)}${action("Remove backup", "x", "forget:" + b.id)}</div>`,
     )
     .join("") ||
   blank(
     "folder-sync",
     "No matching folders",
     "Add a folder to simulate a backup.",
   )
 }</div>
 <p class="hint">Schedules are examples. Use Back up to queue a snapshot of your selected files. No background access or disk changes.</p>
 <div class="heading between"><h2>Backup activity</h2></div><div class="box">${
   backups
     .filter((b) => b.last)
     .map(
       (b) =>
         `<div class="job">${icon("history")}<div class="grow"><strong>${esc(b.name)}</strong><small>${b.last}</small></div>${btn("Transfers", "chevron-right", "transfers", "link")}</div>`,
     )
     .join("") || '<p class="hint">No backups started this session.</p>'
 }</div>`;
}
function renderWorkspace(term) {
  const fn = {
    Transfers: transferPage,
    Storage: storagePage,
    Backups: backupPage,
  }[page];
  work.hidden = !fn;
  $("#content").hidden = !!fn;
  $(".search").hidden = page === "Storage";
  $("#create").hidden = !!fn;
  query.placeholder =
    page === "Transfers"
      ? "Search queue"
      : page === "Backups"
        ? "Search folders"
        : "Search files";
  if (fn) fn(term);
  else work.replaceChildren();
  summary();
  if (fn) draw();
  return !!fn;
}
function details(f, j) {
  if (native && f.id === -1) {
    toast(j?.error || "Upload in progress");
    return;
  }
  if (native) f = driveFiles.get(f.id) || f;
  const entries = [
    ["Location", path(f)],
    ["Category", types[f.type]],
    ["Size", bytes(f.size)],
    ["Added", date(f.added)],
    [
      "Status",
      j
        ? j.kind + " · " + j.state
        : f.trash
          ? "Trash"
          : f.archived
            ? "Archived"
            : f.hidden
              ? "Hidden"
              : native
                ? "In Telegram"
                : "In demo drive",
    ],
  ];
  dialog(
    "File details",
    `<div class="thumb detail">${thumb(f, true)}</div><strong>${esc(f.name)}</strong><dl>${entries.map(([n, v]) => `<dt>${n}</dt><dd>${esc(v)}</dd>`).join("")}</dl>`,
    "Preview",
    () => {
      if (!visible.includes(f) || !work.hidden) visible = [f];
      sheet.close();
      preview(f);
    },
  );
  draw();
}
function settings() {
  if (native) return desktopSettings();
  dialog(
    "Drive settings",
    `<p>Demo drive · Local session only</p>
 <label>Parallel transfers<select id="parallel">${[1, 2, 3, 4].map((n) => `<option ${limit === n ? "selected" : ""}>${n}</option>`).join("")}</select></label>
 <label>New uploads<select id="auto"><option>Start automatically</option><option ${delayNew ? "selected" : ""}>Add paused</option></select></label>
 <label>File browser<select id="layout"><option>Grid</option><option ${list ? "selected" : ""}>List</option></select></label>
 <div class="settingsLinks">${btn("Storage & cache", "database", "storage")}${btn("Manage backups", "folder-sync", "backups")}${btn("Login & drive setup", "log-in", "welcome")}</div>
 <small>⌘ K  Search &nbsp; · &nbsp; ⌘ J  Transfers &nbsp; · &nbsp; Space  Preview</small>`,
    "Save changes",
    () => {
      limit = Number($("#parallel").value);
      delayNew = !!$("#auto").selectedIndex;
      list = !!$("#layout").selectedIndex;
      jobs
        .filter((j) => j.state === "Running")
        .slice(limit)
        .forEach((j) => (j.state = "Pending"));
      schedule();
      render();
    },
  );
  sheet.querySelectorAll("[data-do]").forEach((b) => (b.type = "button"));
  draw();
}
function markSelected(el, file) {
  if (!el.querySelector(".tick"))
    el.insertAdjacentHTML("afterbegin", '<span class="tick">✓</span>');
  el.classList.toggle("checked", selected.has(file));
}
function renderSelection(changed, changedFile) {
  $("#select").classList.toggle("on", selecting);
  $("#bulk").hidden = !selecting;
  if (!selecting) {
    if ($("#files").classList.contains("selecting")) {
      $("#files").classList.remove("selecting");
      for (const tick of document.querySelectorAll("#files .tick")) {
        tick.parentElement.classList.remove("checked");
        tick.remove();
      }
    }
    return;
  }
  $("#files").classList.add("selecting");
  const arr = Array.from(selected);
  $("#bulk").innerHTML =
    `${btn("Select all", "", "all", "link")}<strong>${arr.length} · ${bytes(sum(arr))}</strong><span class="grow"></span>${arr.length ? action("Favorite", "star", "star") + action("Move", "folder-input", "move") + action(page === "Trash" ? "Restore" : "Trash", page === "Trash" ? "undo-2" : "trash-2", "trash") : ""}${action("Done", "x", "stop")}`;
  if (changed) changed.classList.toggle("checked", selected.has(changedFile));
  else document.querySelectorAll(".file").forEach((el, i) => markSelected(el, el.fileItem || visible[i]));
  draw($("#bulk"));
}
function toggleFile(f, el) {
  if (selected.has(f)) selected.delete(f);
  else selected.add(f);
  renderSelection(el, f);
}
function stopSelect() {
  selected.clear();
  selecting = false;
  render();
}
function selectAll() {
  visible.forEach((f) => selected.add(f));
  renderSelection();
}
$("#select").onclick = () => {
  if (selecting) return stopSelect();
  selecting = true;
  renderSelection();
};
$("#storage").onclick = () => go("Storage");
if (!native) {
  $(".accountAvatar").innerHTML = '<img src="assets/portrait.jpg" alt="">';
  $("#account strong").textContent = "Ilham";
  $("#account small").textContent = "Demo drive";
}
$("#account").onclick = (e) =>
  popup(e, [
    ["settings", "Drive settings", settings],
    ["log-in", "Login & drive setup", () => startLogin()],
    ["database", "Storage overview", () => go("Storage")],
    ["folder-sync", "Folder backups", () => go("Backups")],
  ]);
$("#dir").onchange = (e) => {
  const items = [...e.target.files];
  if (!items.length) return;
  const name = items[0].webkitRelativePath.split("/")[0];
  if (!folders.includes(name)) folders.push(name);
  backups.push({
    id: sequence++,
    name,
    items,
    folder: folders.indexOf(name),
    enabled: true,
    schedule: "Manual",
  });
  e.target.value = "";
  render();
};
function runBackup(b) {
  const items = b.items.filter(
    (f) =>
      !jobs.some((j) => j.file.local === f && j.state !== "Failed") &&
      !files.some((v) => v.local === f),
  );
  if (!items.length) {
    toast("Already backed up or queued");
    return;
  }
  b.last = items.length + " queued at " + new Date().toLocaleTimeString();
  add(items, b.folder);
}
function toggleAll() {
  const pause = jobs.some((j) => j.state === "Running");
  jobs.filter(active).forEach((j) => (j.state = pause ? "Paused" : "Pending"));
  schedule();
}
document.addEventListener("click", (e) => {
  const el = e.target.closest("[data-do]");
  if (!el) return;
  const [act, arg] = el.dataset.do.split(":");
  if (native && desktopAction(act, arg)) return;
  const j = jobs.find((j) => j.id === +arg),
    b = backups.find((b) => b.id === +arg);
  if (el.closest("#sheet")) sheet.close();
  switch (act) {
    case "welcome":
      return startLogin();
    case "storage":
      return go("Storage");
    case "backups":
      return go("Backups");
    case "pending":
      tab = "Pending";
      return go("Transfers");
    case "transfers":
      tab = "All";
      return go("Transfers");
    case "failed":
      tab = "Failed";
      return go("Transfers");
    case "tab":
      tab = arg;
      break;
    case "toggleAll":
      toggleAll();
      break;
    case "toggle":
    case "retry": {
      if (j.state === "Running") j.state = "Paused";
      else {
        const running = jobs.filter((x) => x.state === "Running");
        if (running.length >= limit) running.at(-1).state = "Pending";
        j.state = "Running";
      }
      break;
    }
    case "retryAll":
      jobs
        .filter((j) => j.state === "Failed")
        .forEach((j) => (j.state = "Pending"));
      break;
    case "cancel":
    case "remove":
      jobs.splice(jobs.indexOf(j), 1);
      toast(act === "cancel" ? "Transfer canceled" : "Removed from history");
      break;
    case "clearHistory":
      for (let i = jobs.length - 1; i >= 0; i--)
        if (jobs[i].state === "Completed") jobs.splice(i, 1);
      break;
    case "inspect":
      return details(j.file, j);
    case "settings":
      return settings();
    case "open":
      return go(arg);
    case "details":
      return details(files.find((f) => f.id === +arg));
    case "largest":
      order = "Size";
      list = true;
      return go("My Drive");
    case "cache":
      return dialog(
        "Clear simulated cache?",
        `<p>Free ${bytes(cache)} on the demo Mac. Drive files stay intact.</p>`,
        "Clear cache",
        () => {
          deviceFree += cache;
          cache = 0;
          render();
        },
      );
    case "addFolder":
      return $("#dir").click();
    case "backup":
      return runBackup(b);
    case "forget":
      return dialog(
        "Remove backup?",
        "<p>This stops the backup. All files stay in the drive.</p>",
        "Remove",
        () => {
          backups.splice(backups.indexOf(b), 1);
          render();
        },
      );
    case "edit":
      return dialog(
        "Backup options",
        `<p>${esc(b.name)} → ${esc(folders[b.folder])}</p><label>Schedule preview<select id="schedule">${["Manual", "Hourly", "Daily", "Weekly"].map((s) => `<option ${s === b.schedule ? "selected" : ""}>${s}</option>`).join("")}</select></label><label>Automatic backup<select id="enabled"><option>Enabled</option><option ${b.enabled ? "" : "selected"}>Paused</option></select></label>`,
        "Save",
        () => {
          b.enabled = !$("#enabled").selectedIndex;
          b.schedule = $("#schedule").value;
          render();
        },
      );
    case "all":
      return selectAll();
    case "stop":
      return stopSelect();
    case "trash":
      selected.forEach((f) => (f.trash = page !== "Trash"));
      return stopSelect();
    case "star":
      selected.forEach((f) => (f.fav = true));
      return stopSelect();
    case "move":
      return dialog(
        "Move selected files",
        "<select>" +
          folders
            .map((n, i) => `<option value="${i}">${esc(n)}</option>`)
            .join("") +
          "</select>",
        "Move",
        () => {
          selected.forEach(
            (f) => (f.folder = Number($("#sheet select").value)),
          );
          stopSelect();
        },
      );
    default:
      return;
  }
  schedule();
  render();
});
if (!native) {
  const examples = ["island", "tower", "canyon", "field", "road"].map(
    (a, i) => ({
      name: [
        "Island Morning.jpg",
        "Manhattan.jpg",
        "Canyon.jpg",
        "Golden Hour.jpg",
        "Forest Road.jpg",
      ][i],
      type: 0,
      folder: [2, 0, 2, 0, 2][i],
      id: nextId++,
      url: "assets/" + a + ".jpg",
      thumb: "assets/" + a + ".jpg",
      added: Date.now(),
    }),
  );
  queue(examples[0], "Upload", "Paused", 0.64);
  queue(examples[1], "Upload", "Paused", 0.28);
  queue(examples[2], "Upload", "Paused");
  queue(files[1], "Download", "Paused", 0.42);
  queue(examples[3], "Upload", "Failed", 0.18);
  queue(files[3], "Download", "Completed", 1);
  queue(files[0], "Upload", "Completed", 1);
  fetch(examples[4].url)
    .then((r) => r.blob())
    .then((blob) => {
      backups.push({
        id: sequence++,
        folder: 2,
        items: [new File([blob], "Forest Road.jpg", { type: "image/jpeg" })],
        name: "Travel photos",
        schedule: "Daily",
        enabled: true,
      });
      if (page === "Backups") render();
    });
  render();
  Promise.all(
    [...files, ...examples].map(async (f) => {
      const r = await fetch(f.url, { method: "HEAD" });
      f.size = Number(r.headers.get("content-length"));
    }),
  ).then(render);
}
