const native = !!window.__TAURI__;
const pageSize = 100;
let offlineIds = new Set(), filterRequest = 0;
function offlinePreview() {
  return native && filter === "Available offline";
}
let limits = { files: pageSize, folders: pageSize };
const $ = (s) => document.querySelector(s),
  icon = (n) => `<i data-lucide="${n}"></i>`;
const esc = (s) =>
  String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
// Only replace new placeholders. The bundled Lucide createIcons scans the
// entire document and would also replace every icon on existing cards.
const iconTemplates = new Map();
function draw(root = document) {
  for (const slot of root.querySelectorAll("i[data-lucide]")) {
    const name = slot.dataset.lucide;
    if (!iconTemplates.has(name)) {
      const key = name
        .split("-")
        .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
        .join("");
      const definition = lucide.icons[key];
      if (!definition) continue;
      const svg = lucide.createElement(definition);
      svg.classList.add("lucide", "lucide-" + name);
      svg.dataset.lucide = name;
      iconTemplates.set(name, svg);
    }
    slot.replaceWith(iconTemplates.get(name).cloneNode(true));
  }
}
const groups = {
  Library: {
    "My Drive": "hard-drive",
    Recents: "clock-3",
    Favorites: "star",
    Transfers: "arrow-up-down",
    Backups: "folder-sync",
    Archived: "archive-restore",
    Hidden: "eye-off",
    Trash: "trash-2",
  },
  Categories: {
    Images: "image",
    Videos: "video",
    Audio: "music-2",
    Documents: "file-text",
    Archives: "archive",
    Others: "shapes",
  },
};
const folders = native ? [] : ["Camera Roll", "Projects", "Travel", "Personal"];
const colors = ["#389aff", "#9464f9", "#ffa314", "#11b999"];
const types = Object.keys(groups.Categories);
const ink = ["#3987f6", "#9663ed", "#e65e96", "#ec6152", "#e8a32b", "#748399"];
const samples = [
  ["IMG_4821.HEIC", "alps", 0, 0, 1],
  ["Ocean Waves.mp4", "ocean", 1, 2],
  ["Kyoto Sunset.jpg", "japan", 0, 2],
  ["Brand Guidelines.pdf", "cover", 3, 1],
  ["Highlands.jpg", "trees", 0, 2],
  ["Midnight Drift.mp3", "night", 2, 3],
  ["Desert Road.mp4", "dunes", 1, 2, 1],
  ["Living Room.jpg", "house", 0, 1],
  ["Nusa Bali.jpg", "bali", 0, 2],
  ["Porsche 911.jpg", "car", 0, 3],
  ["Dolomites.jpg", "dolomites", 0, 0, 1],
  ["Product Shot.jpg", "headphones", 0, 1],
  ["Walk in the Woods.jpg", "forest", 0, 0],
  ["Himalayas.jpg", "peak", 0, 2],
  ["City Lines.jpg", "arch", 0, 1],
  ["Summer.jpg", "sea", 0, 0],
  ["Valley.jpg", "mountain", 0, 2],
  ["Coastline.jpg", "coast", 0, 0],
  ["Sahara.jpg", "desert", 0, 2],
  ["Travel Notes.zip", "notes", 4, 3],
];
const files = (native ? [] : samples).map(
  ([name, asset, type, folder, fav], id) => ({
    id,
    name,
    type,
    folder,
    fav,
    added: Date.now() - Math.floor(id / 2) * 86400000,
    url:
      "assets/" +
      (id === 0 || type === 3
        ? name
        : asset + "." + ["jpg", "mp4", "mp3", "", "zip"][type]),
    thumb: type === 4 ? null : "assets/" + asset + ".jpg",
    length: type === 1 ? "0:12" : "",
    trash: asset === "desert",
  }),
);
const query = $("#query"),
  sheet = $("#sheet"),
  viewer = $("#viewer"),
  menu = $("#menu");
let historyStack = [{ page: "My Drive" }],
  pos = 0,
  page = historyStack[0].page,
  order = "Date added",
  filter = "All types",
  list = false,
  visible = [],
  current,
  timer;
const bytes = (n) =>
  n == null
    ? "…"
    : n < 1024
      ? n + " B"
      : n < 1048576
        ? Math.ceil(n / 1024) + " KB"
        : n >= 1073741824
          ? (n / 1073741824).toFixed(2) + " GB"
          : (n / 1048576).toFixed(1) + " MB";
const dateFormat = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  year: "numeric",
});
const date = (n) => Number.isFinite(n) && Math.abs(n) <= 8.64e15
  ? dateFormat.format(n) : "Unknown date";
function toast(msg) {
  clearTimeout(timer);
  $("#toast").textContent = msg;
  $("#toast").hidden = false;
  timer = setTimeout(() => ($("#toast").hidden = true), 3000);
}
function rememberView() {
  historyStack[pos] = {
    page,
    limits: { ...limits },
    top: $("#scroll").scrollTop,
    search: query.value,
    filter,
    order,
    list,
    collapsed: $("#folders").classList.contains("closed"),
  };
}
function go(next, push = true) {
  filterRequest++;
  if (push) {
    rememberView();
    historyStack.splice(++pos);
    historyStack.push({ page: next });
  }
  clearTimeout(searchTimer);
  const saved = historyStack[pos];
  selecting = false;
  selected.clear();
  page = next;
  limits = saved.limits
    ? { ...saved.limits }
    : { files: pageSize, folders: pageSize };
  query.value = saved.search || "";
  filter = saved.filter || "All types";
  order = saved.order ?? order;
  list = saved.list ?? list;
  if (saved.collapsed !== undefined)
    $("#folders").classList.toggle("closed", saved.collapsed);
  document.body.classList.remove("open");
  render();
  $("#scroll").scrollTop = saved.top || 0;
  virtualFiles?.update();
}
function followHistory(delta) {
  if (!historyStack[pos + delta]) return;
  rememberView();
  pos += delta;
  go(historyStack[pos].page, false);
}
$("#back").onclick = () => followHistory(-1);
$("#forward").onclick = () => followHistory(1);
$("#sidebar").onclick = () => document.body.classList.toggle("open");
$("nav").innerHTML = Object.entries(groups)
  .map(
    ([section, items]) =>
      `<h3>${section}</h3>` +
      Object.entries(items)
        .map(
          ([name, i]) =>
            `<button data-page="${name}">${icon(i)}${name}</button>`,
        )
        .join(""),
  )
  .join("");
document.querySelectorAll("nav button").forEach(
  (b) =>
    (b.onclick = () => {
      if (b.dataset.page === "Transfers") tab = "All";
      go(b.dataset.page);
    }),
);
function folderIcon(id) {
  const c = colors[id % 4];
  return `<svg viewBox="0 0 52 44" aria-hidden="true"><defs><linearGradient id="g${id}" x2="0" y2="1"><stop stop-color="white" stop-opacity=".34"/><stop offset="1" stop-color="white" stop-opacity="0"/></linearGradient></defs><path fill="${c}" d="M1 8q0-6 6-6h13q3 0 5 3l3 3h17q6 0 6 6v21q0 7-6 7H7q-6 0-6-6z"/><rect x="4" y="11" width="44" height="14" rx="4" fill="white" opacity=".9"/><rect x="1" y="13" width="50" height="29" rx="5" fill="${c}"/><rect x="1" y="13" width="50" height="29" rx="5" fill="url(#g${id})"/></svg>`;
}
function wave() {
  return (
    '<div class="art"><svg viewBox="0 0 250 88">' +
    Array.from({ length: 63 }, (_, i) => {
      const h =
        4 +
        Math.abs(Math.sin(i * 87) * Math.cos(i * 0.13)) *
          66 *
          Math.sin((i / 63) * Math.PI);
      return `<rect x="${i * 4}" y="${44 - h / 2}" width="2.4" height="${h}" rx="1.2" fill="white"/>`;
    }).join("") +
    "</svg></div>"
  );
}
const thumbnails = native ? createThumbnails($("#scroll"), viewer) : null;
function thumb(f, immediate = false) {
  if (offlinePreview() && f.thumb) {
    const src = thumbnails.peek(f.id);
    if (src) return '<img alt="" src="' + src + '">';
    return '<div class="generic">' + icon(groups.Categories[types[f.type]]) + '</div>';
  }
  if (thumbnails && f.thumb && !immediate)
    return `<img class="type-${f.type}" data-thumb-id="${f.id}" ${f.hasThumb ? 'data-small="1"' : ''} alt="" decoding="async">`;
  if (f.type === 2) return wave();
  if (f.thumb)
    return `<img class="type-${f.type}" src="${f.thumb}" alt="" loading="lazy">`;
  if (!native && f.type === 1)
    return `<video muted preload="metadata" src="${f.url}#t=0.1"></video>`;
  return `<div class="generic">${icon(groups.Categories[types[f.type]])}${esc(f.name.split(".").pop().slice(0, 8).toUpperCase())}</div>`;
}
const more =
  '<button class="more" title="More options">' + icon("ellipsis") + "</button>";
function actionable(el, open, options) {
  el.onclick = (e) => (e.target.closest(".more") ? options(e) : open());
  el.oncontextmenu = (e) => {
    e.preventDefault();
    options(e);
  };
  el.onkeydown = (e) => {
    if (e.target === el && ["Enter", " "].includes(e.key)) {
      e.preventDefault();
      open();
    }
  };
}
// Watch the last card of each section inside the drive's own scroll pane.
// A new render replaces both cards, so queued events for old targets are inert.
const nextPages = new Map();
const pageObserver = new IntersectionObserver(
  (entries) => {
    for (const { target, isIntersecting } of entries) {
      const append = nextPages.get(target);
      if (!isIntersecting || !append || !target.getClientRects().length) continue;
      pageObserver.unobserve(target);
      nextPages.delete(target);
      append();
    }
  },
  { root: $("#scroll"), rootMargin: "0px 0px 640px 0px" },
);
// Keep small folders simple. Once the fourth page is requested, use the
// measured row pitch and padding to represent the remaining files.
let virtualFiles;
function windowFiles(container, items, markup, bind) {
  const scroll = $("#scroll");
  let first = -1, last = -1, frame, columns, pitch, anchor, gap;
  function measure() {
    const style = getComputedStyle(container);
    columns = list ? 1 : style.gridTemplateColumns.split(" ").length;
    gap = list ? 0 : parseFloat(style.rowGap) || 0;
    const a = container.firstElementChild, b = container.children[columns];
    if (!a || !container.offsetWidth) return;
    pitch = b ? b.getBoundingClientRect().top - a.getBoundingClientRect().top :
      a.getBoundingClientRect().height + gap;
  }
  function update(index, offset = 0) {
    if (!pitch || pitch <= 0) return;
    const requested = scroll.scrollTop;
    const origin = container.getBoundingClientRect().top - scroll.getBoundingClientRect().top;
    const y = index == null ? -origin : Math.floor(index / columns) * pitch - offset;
    const rows = Math.ceil(items.length / columns);
    const margin = Math.ceil(900 / pitch) + 1;
    const top = Math.min(rows - 1, Math.max(0, Math.floor(y / pitch) - margin));
    const bottom = Math.min(rows, Math.max(top + margin + 1,
      Math.ceil((y + scroll.clientHeight) / pitch) + margin));
    const from = top * columns, to = Math.min(items.length, bottom * columns);
    container.style.paddingTop = top * pitch + "px";
    container.style.paddingBottom = (rows - bottom) * pitch + "px";
    if (from !== first || to !== last) {
      first = from;
      last = to;
      reconcileCards(container, items.slice(from, to), markup, bind, false);
    }
    // Removing the previous rows can temporarily shorten the grid. Restore
    // the requested position after inserting their replacements.
    const target = requested + (index == null ? 0 : origin + y);
    if (scroll.scrollTop !== target) scroll.scrollTop = target;
    const at = y + scroll.scrollTop - target;
    // The leading edge can fall in the space between rows. Anchor the
    // next visible file, not the row that has just left the viewport.
    const row = Math.floor((at + gap) / pitch);
    const old = anchor?.index;
    const preserve = old != null && Math.floor(old / columns) === row;
    anchor = at >= 0 ? {
      index: index ?? (preserve ? old : Math.min(items.length - 1, row * columns)),
      offset: row * pitch - at,
    } : null;
  }
  function schedule() {
    if (!frame) frame = requestAnimationFrame(() => { frame = 0; update(); });
  }
  function layout(index, offset) {
    measure();
    update(index, offset);
  }
  const resize = new ResizeObserver(() => {
    const oldColumns = columns, oldPitch = pitch;
    measure();
    if (anchor && (columns !== oldColumns || pitch !== oldPitch)) {
      update(anchor.index, Math.min(Math.max(0, gap - 1), Math.max(anchor.offset, gap - pitch + 2)));
    } else update();
  });
  resize.observe(scroll);
  scroll.addEventListener("scroll", schedule, { passive: true });
  virtualFiles = {
    layout, update,
    dispose() {
      resize.disconnect();
      cancelAnimationFrame(frame);
      scroll.removeEventListener("scroll", schedule);
      container.style.paddingTop = container.style.paddingBottom = "";
    },
  };
  if (!container.firstElementChild?.classList.contains("file"))
    reconcileCards(container, items.slice(0, 24), markup, bind, false);
  layout();
}
function stopPaging() {
  virtualFiles?.dispose();
  virtualFiles = null;
  pageObserver.disconnect();
  nextPages.clear();
}
// The native bridge preserves file objects on refresh. Keep unchanged cards
// mounted even when a newly uploaded item moves them down one position.
let fileCards = new Map();
function reconcileCards(container, rows, markup, bind, append) {
  const previous = fileCards;
  if (!append) fileCards = new Map();
  const missing = [];
  for (const f of rows) {
    const stamp = JSON.stringify([offlinePreview(), f.name, f.type, f.thumb, f.hasThumb, f.length,
      f.fav, f.size, f.added]);
    const old = previous.get(f);
    if (old?.stamp === stamp) fileCards.set(f, old);
    else {
      fileCards.set(f, { stamp });
      missing.push(f);
    }
  }
  const template = document.createElement("template");
  template.innerHTML = missing.map(markup).join("");
  Array.from(template.content.children).forEach((el, i) => {
    const f = missing[i];
    bind(el, f);
    fileCards.get(f).el = el;
  });
  draw(template.content);
  if (append || missing.length === rows.length) {
    if (!append) thumbnails.unwatch(container);
    thumbnails.watch(template.content);
    if (append) container.append(template.content);
    else container.replaceChildren(template.content);
    return;
  }
  for (const [f, card] of previous)
    if (fileCards.get(f) !== card) {
      thumbnails.unwatch(card.el);
      card.el.remove();
    }
  let cursor = container.firstElementChild;
  for (const { el } of fileCards.values()) {
    if (el !== cursor) container.insertBefore(el, cursor);
    else cursor = cursor.nextElementSibling;
  }
  thumbnails.watch(container);
}
function renderPages(container, items, key, markup, bind) {
  const reuse = native && key === "files";
  if (!reuse) container.replaceChildren();
  let shown = 0;
  function append() {
    if (shown) limits[key] += pageSize;
    if (reuse && items.length > 300 && limits[key] > 300)
      return windowFiles(container, items, markup, bind);
    const rows = items.slice(shown, limits[key]);
    if (reuse) reconcileCards(container, rows, markup, bind, shown > 0);
    else {
      const template = document.createElement("template");
      template.innerHTML = rows.map(markup).join("");
      Array.from(template.content.children).forEach((el, i) => bind(el, rows[i]));
      if (shown) draw(template.content);
      container.append(template.content);
    }
    shown += rows.length;
    if (shown < items.length) {
      const last = container.lastElementChild;
      nextPages.set(last, append);
      pageObserver.observe(last);
    }
  }
  append();
}
function render() {
  const scroll = $("#scroll");
  const top = scroll.scrollTop;
  stopPaging();
  thumbnails?.reset();
  renderContents();
  scroll.scrollTop = top;
  virtualFiles?.update();
}
function renderContents() {
  const term = query.value.trim().toLowerCase(),
    root = page === "My Drive",
    inside = typeof page === "number";
  $("#back").disabled = pos === 0;
  $("#forward").disabled = pos === historyStack.length - 1;
  $("#path").innerHTML = inside
    ? `<button>My Drive</button>${icon("chevron-right")}<span>${esc(folders[page])}</span>`
    : `<span>${page}</span>`;
  if (inside) $("#path button").onclick = () => go("My Drive");
  document
    .querySelectorAll("nav button")
    .forEach((b) =>
      b.classList.toggle(
        "active",
        b.dataset.page === (inside ? "My Drive" : page),
      ),
    );
  if (renderWorkspace(term)) {
    thumbnails?.watch($("#workspace"));
    return;
  }
  const matches = (root ? folders : [])
    .map((name, id) => ({ name, id }))
    .filter((f) => f.name.toLowerCase().includes(term));
  $("#folders").hidden = !root || !matches.length;
  const counts = new Map();
  if (root) {
    for (const f of files)
      if (!f.trash && !f.hidden && !f.archived)
        counts.set(f.folder, (counts.get(f.folder) || 0) + 1);
  }
  renderPages(
    $(".foldergrid"),
    root ? matches : [],
    "folders",
    ({ name, id }) => {
      const n = counts.get(id) || 0;
      return `<div class="folder" tabindex="0" role="button" title="${esc(name)}">${folderIcon(id)}<div><strong>${esc(name)}</strong><small>${n} ${n === 1 ? "file" : "files"}</small></div>${more}</div>`;
    },
    (el, { id, name }) => {
      actionable(
        el,
        () => go(id),
        (e) =>
          popup(
            e,
            native
              ? desktopFolderMenu(id)
              : [
                  ["folder-open", "Open", () => go(id)],
                  [
                    "pencil",
                    "Rename",
                    () =>
                      nameBox("Rename folder", name, (v) =>
                        renameFolder(v, id),
                      ),
                  ],
                ],
          ),
      );
    },
  );
  visible = files.filter(
    (f) =>
      (page === "Trash"
        ? f.trash
        : !f.trash &&
          (page === "Hidden"
            ? f.hidden
            : page === "Archived"
              ? f.archived
              : !f.archived && !f.hidden)) &&
      (!inside || f.folder === page) &&
      (page !== "Favorites" || f.fav) &&
      (!types.includes(page) || types[f.type] === page) &&
      (filter === "All types" || types[f.type] === filter || (offlinePreview() && offlineIds.has(f.id))) &&
      f.name.toLowerCase().includes(term),
  );
  visible.sort((a, b) => {
    const difference =
      order === "Name"
        ? a.name.localeCompare(b.name)
        : order === "Size"
          ? b.size - a.size
          : b.added - a.added;
    return difference || a.id - b.id;
  });
  if (page === "Recents")
    visible = visible.filter((f) => Date.now() - f.added < 7 * 86400000);
  if (selected.size) {
    const found = new Set(visible);
    for (const f of selected) if (!found.has(f)) selected.delete(f);
  }
  $("#tools h2").textContent = offlinePreview() ? "Available offline" : term ? "Results" : "Files";
  $("#count").textContent = visible.length;
  $("#sort").innerHTML = icon("arrow-up-down") + order;
  $("#filter").classList.toggle("on", filter !== "All types");
  $("#grid").classList.toggle("active", !list);
  $("#list").classList.toggle("active", list);
  $("#files").classList.toggle("list", list);
  renderPages(
    $("#files"),
    visible,
    "files",
    (f) => `<div class="file" tabindex="0" role="button" title="${esc(f.name)}">
 <div class="thumb">${thumb(f)}${f.length ? `<span class="duration">${icon("play")}${f.length}</span>` : ""}${f.fav ? `<span class="fav">${icon("star")}</span>` : ""}</div>
 <div class="info" style="--ink:${ink[f.type]}">${icon(groups.Categories[types[f.type]])}<div class="label"><span>${esc(f.name)}</span><small class="meta">${bytes(f.size)} &nbsp;·&nbsp; ${date(f.added)}</small></div>${more}</div></div>`,
    (el, f) => {
      el.fileItem = f;
      actionable(
        el,
        () => (selecting ? toggleFile(f, el) : preview(f)),
        (e) => fileMenu(e, f),
      );
      if (selecting) markSelected(el, f);
    },
  );
  if (!visible.length)
    $("#files").innerHTML =
      `<div class="empty">No files ${term ? "found" : "here"}${filter !== "All types" ? '<br><button id="clear">Clear filter</button>' : ""}</div>`;
  if ($("#clear"))
    $("#clear").onclick = () => {
      filter = "All types";
      render();
    };
  renderSelection();
  draw();
}
function popup(e, items) {
  menu.innerHTML = items
    .map(
      ([i, n]) =>
        `<button class="${i === "trash-2" ? "danger" : ""}">${icon(i)}${esc(n)}</button>`,
    )
    .join("");
  menu.querySelectorAll("button").forEach(
    (b, i) =>
      (b.onclick = () => {
        menu.hidden = true;
        items[i][2]();
      }),
  );
  draw();
  menu.hidden = false;
  const r = e.target.closest("button")?.getBoundingClientRect();
  menu.style.left =
    Math.max(
      6,
      Math.min(
        innerWidth - menu.offsetWidth - 8,
        (r ? r.right : e.clientX) - menu.offsetWidth,
      ),
    ) + "px";
  menu.style.top =
    Math.max(
      6,
      Math.min(
        innerHeight - menu.offsetHeight - 8,
        (r ? r.bottom : e.clientY) + 5,
      ),
    ) + "px";
}
document.addEventListener("pointerdown", (e) => {
  if (!menu.contains(e.target)) menu.hidden = true;
  if (!e.target.closest("aside,#sidebar"))
    document.body.classList.remove("open");
});
$("#scroll").onscroll = () => (menu.hidden = true);
$("#sort").onclick = (e) =>
  popup(
    e,
    ["Date added", "Name", "Size"].map((n) => [
      order === n ? "check" : "minus",
      n,
      () => {
        order = n;
        render();
      },
    ]),
  );
$("#filter").onclick = (e) =>
  popup(
    e,
    ["All types", ...types, ...(native ? ["Available offline"] : [])].map((n) => [
      filter === n ? "check" : "minus",
      n,
      async () => {
        const request = ++filterRequest;
        if (n === "Available offline") {
          const chat = activeChat;
          try {
            const ids = await invoke("cachedFiles");
            if (chat !== activeChat || request !== filterRequest) return;
            offlineIds = new Set(ids);
          } catch (e) { return reportError(e); }
        }
        filter = n;
        limits.files = pageSize;
        $("#scroll").scrollTop = 0;
        render();
      },
    ]),
  );
function switchLayout(toList) {
  if (list === toList) return;
  const scroll = $("#scroll"),
    grid = $("#files");
  const top = scroll.getBoundingClientRect().top;
  const anchor =
    grid.getBoundingClientRect().top < top
      ? Array.from(grid.children).find(
          (el) => el.getBoundingClientRect().bottom > top,
        )
      : null;
  const offset = anchor?.getBoundingClientRect().top - top;
  const index = anchor ? visible.indexOf(anchor.fileItem) : -1;
  list = toList;
  grid.classList.toggle("list", list);
  $("#grid").classList.toggle("active", !list);
  $("#list").classList.toggle("active", list);
  if (virtualFiles) {
    virtualFiles.layout(index >= 0 ? index : undefined, offset || 0);
    return;
  }
  if (anchor) {
    const rect = anchor.getBoundingClientRect();
    scroll.scrollTop += rect.top - top - Math.max(offset, -rect.height / 2);
  }
}
$("#grid").onclick = () => switchLayout(false);
$("#list").onclick = () => switchLayout(true);
$("#fold").onclick = () => $("#folders").classList.toggle("closed");
let searchTimer;
query.oninput = () => {
  stopPaging();
  limits = { files: pageSize, folders: pageSize };
  $("#scroll").scrollTop = 0;
  clearTimeout(searchTimer);
  searchTimer = setTimeout(render, 85);
};
function download(f) {
  if (native) return desktopTransfer("download", { id: f.id });
  const a = document.createElement("a");
  a.href = f.url;
  a.download = f.name;
  a.click();
  recordDownload(f);
}
function fileMenu(e, f) {
  if (native) return desktopFileMenu(e, f);
  popup(e, [
    ["eye", "Preview", () => preview(f)],
    ["info", "File details", () => details(f)],
    ["download", "Download", () => download(f)],
    [
      "star",
      f.fav ? "Unfavorite" : "Add to favorites",
      () => {
        f.fav = !f.fav;
        render();
      },
    ],
    [
      "pencil",
      "Rename",
      () =>
        nameBox("Rename file", f.name, (v) => {
          f.name = v;
          render();
        }),
    ],
    ["folder-input", "Move to folder", () => move(f)],
    ...(!f.trash
      ? [
          [
            f.archived ? "archive-restore" : "archive",
            f.archived ? "Unarchive" : "Archive",
            () => {
              f.archived = !f.archived;
              f.hidden = false;
              render();
            },
          ],
          [
            f.hidden ? "eye" : "eye-off",
            f.hidden ? "Unhide" : "Hide",
            () => {
              f.hidden = !f.hidden;
              f.archived = false;
              render();
            },
          ],
        ]
      : []),
    [
      f.trash ? "undo-2" : "trash-2",
      f.trash ? "Restore" : "Move to trash",
      () => {
        f.trash = !f.trash;
        render();
        toast(f.trash ? "Moved to trash" : "File restored");
      },
    ],
  ]);
}
function dialog(title, body, ok, submit) {
  sheet.innerHTML = `<form><h2>${esc(title)}</h2>${body}<div class="actions"><button type="button">Cancel</button><button class="primary">${esc(ok)}</button></div></form>`;
  $("#sheet button").onclick = () => sheet.close();
  $("#sheet form").onsubmit = (e) => {
    e.preventDefault();
    if (submit() !== false) sheet.close();
  };
  sheet.showModal();
}
function nameBox(title, name, save) {
  dialog(
    title,
    '<input required maxlength="180" placeholder="Name" autofocus>',
    name ? "Save" : "Create",
    () => {
      const input = $("#sheet input"),
        val = input.value.trim();
      if (!val || save(val) === false) {
        input.setCustomValidity("Enter a unique name");
        input.reportValidity();
        return false;
      }
    },
  );
  const input = $("#sheet input");
  input.value = name;
  input.select();
  input.oninput = () => input.setCustomValidity("");
}
function renameFolder(name, id) {
  if (
    folders.some((v, i) => i !== id && v.toLowerCase() === name.toLowerCase())
  )
    return false;
  folders[id] = name;
  go("My Drive");
  $("#folders").classList.remove("closed");
}
$("#create").onclick = () =>
  nameBox("New folder", "", (v) => renameFolder(v, folders.length));
function move(f) {
  dialog(
    "Move file",
    "<p>" +
      esc(f.name) +
      "</p><select>" +
      folders
        .map(
          (n, i) =>
            `<option value="${i}" ${i === f.folder ? "selected" : ""}>${esc(n)}</option>`,
        )
        .join("") +
      "</select>",
    "Move",
    () => {
      f.folder = Number($("#sheet select").value);
      render();
      toast("Moved to " + folders[f.folder]);
    },
  );
}
const pending = new WeakMap();
async function decode(f) {
  if (!pending.has(f))
    pending.set(
      f,
      (async () => {
        const blob = f.local || (await (await fetch(f.url)).blob());
        const { heicTo } = await import("./assets/heic.mjs");
        return URL.createObjectURL(
          await heicTo({ blob, type: "image/jpeg", quality: 0.94 }),
        );
      })(),
    );
  return pending.get(f);
}
const heic = (f) =>
  /\.hei[cf]$/i.test(f.local?.name || f.url || f.name) ||
  /hei[cf]/.test(f.local?.type);
function step(by) {
  const count = galleryItems.length;
  if (count > 1) preview(galleryItems[(galleryIndex + by + count) % count]);
}
let previewOrigin,
  refreshPreview = false;
function refreshViewerInfo() {
  const f = current;
  $("#viewer .row strong").textContent = f.name;
  $("#viewer .row strong").title = f.name;
  $("#mark svg").style.fill = f.fav ? "#ffce43" : "none";
  $("#mark").setAttribute("aria-pressed", String(!!f.fav));
  for (const button of viewer.querySelectorAll(".stage > button"))
    button.disabled = galleryItems.length < 2;
  $("#viewer footer").textContent =
    `${galleryIndex + 1} / ${galleryItems.length}  ·  ${f.name.split(".").pop().toUpperCase()}  ·  ${bytes(f.size)}  ·  ${date(f.added)}`;
  if (native && f.type === 1)
    $("#viewer footer").insertAdjacentHTML("beforeend", '<span id="streamStats" title="TDLib read speed and seconds ready for playback">Preparing video…</span>');
}
async function preview(f) {
  if (!f) return;
  if (!viewer.open) previewOrigin = f;
  disposePreview();
  // Pick the navigation order once when opening the viewer. A photo reached
  // from a video stays in the same sequence so Previous reverses Next.
  if (!viewer.open || !galleryItems.includes(f)) {
    galleryItems =
      f.type === 0
        ? visible.filter((item) => item.type === 0)
        : visible.slice();
    if (!galleryItems.includes(f)) galleryItems = [f];
  }
  current = f;
  galleryIndex = galleryItems.indexOf(f);
  viewer.classList.toggle("gallery", f.type === 0);
  viewer.innerHTML = `<div class="row" data-tauri-drag-region="deep"><button id="closeViewer" title="Close (Esc)" aria-label="Close">${icon("x")}</button><strong></strong>
 ${native ? '<button id="quickLook" title="Quick Look · temporary full file">' + icon("external-link") + "</button>" : ""}
 <button id="mark" title="Favorite">${icon("star")}</button><button id="save" title="Download">${icon("download")}</button></div>
 <div class="stage"><button title="Previous">${icon("chevron-left")}</button><div class="canvas">Loading…</div><button title="Next">${icon("chevron-right")}</button></div>
 ${f.type === 0 ? galleryControls() : ""}
 <footer></footer>`;
  if (f.type === 0) setupGallery();
  if (f.type === 1) {
    const expand = document.createElement("button");
    expand.title = "Full screen (F) · Seek (←/→) · Volume (↑/↓) · Mute (M)";
    expand.innerHTML = icon("expand");
    expand.onclick = toggleGalleryFullscreen;
    $("#mark").before(expand);
  }
  draw(viewer);
  if (!viewer.open) viewer.showModal();
  thumbnails?.schedule();
  $("#closeViewer").onclick = () => viewer.close();
  $("#closeViewer").focus({ preventScroll: true });
  $(".stage > button:first-child").onclick = () => step(-1);
  $(".stage > button:last-child").onclick = () => step(1);
  $("#save").onclick = () => download(f);
  if (native) $("#quickLook").onclick = () => quickLook(f, false);
  refreshViewerInfo();
  $("#mark").onclick = async (event) => {
    if (native) {
      const button = event.currentTarget;
      button.disabled = true;
      try {
        await updateEntry(f, { fv: !f.fav });
      } catch (error) {
        reportError(error);
      } finally {
        button.disabled = false;
      }
      return;
    }
    f.fav = !f.fav;
    refreshPreview = true;
    refreshViewerInfo();
  };
  const el = $(".canvas");
  const offline = offlinePreview();
  const srcUrl = offline ? f.url.replace(/\/preview$/, "/cached") : f.url;
  function fallback() {
    if (!el.isConnected || !viewer.open) return;
    $("#streamStats")?.remove();
    if (offline) {
      el.innerHTML = '<div class="generic">Offline preview unavailable. Clear the filter to retry online.</div>';
      return;
    }
    el.innerHTML =
      '<div class="generic">' +
      icon(groups.Categories[types[f.type]]) +
      (native
        ? "Preview unavailable · Use Download to open the original</div>"
        : "Preview unavailable in this browser</div>");
    if (native) {
      el.innerHTML =
        '<div class="generic">Inline preview unavailable<button class="primary">Open in Quick Look</button><small>Uses a temporary full copy</small></div>';
      el.querySelector("button").onclick = () => quickLook(f, false);
      const retry = document.createElement("button");
      retry.className = "link";
      retry.id = "retryPreview";
      retry.textContent = "Retry preview";
      retry.onclick = () => preview(f);
      el.firstChild.append(retry);
      if ([1, 2].includes(f.type)) {
        const alt = document.createElement("button");
        alt.className = "link";
        alt.textContent = "Convert for playback with FFmpeg";
        alt.onclick = () => quickLook(f, true);
        el.firstChild.append(alt);
      }
    }
    draw();
  }
  try {
    if (f.type === 0) {
      // Show a cached rendition while the original is loading.
      const cached = thumbnails?.peek(f.id);
      if (cached) {
        const initial = new Image();
        initial.alt = f.name;
        initial.src = cached;
        el.replaceChildren(initial);
      }
      const img = new Image();
      img.alt = f.name;
      img.decoding = "async";
      img.fetchPriority = "high";
      img.onerror = fallback;
      img.onload = () => {
        if (!el.isConnected || !viewer.open) return;
        if (!img.naturalWidth || !img.naturalHeight) return fallback();
        photoView = mountPhoto(el, img);
        warmNearbyPhotos();
      };
      const src = !native && heic(f) ? await decode(f) : srcUrl;
      if (el.isConnected && viewer.open) img.src = src;
    } else if (f.type === 1 || f.type === 2) {
      const tag = f.type === 1 ? "video" : "audio";
      el.innerHTML =
        (f.type === 2 ? wave() : "") + `<${tag} controls autoplay></${tag}>`;
      const media = el.querySelector(tag);
      if (native && tag === "video") {
        media.autoplay = false;
        media.playsInline = true;
        media.preload = "auto";
        stopVideo = prepareVideo(media, f, offline);
        media.onerror = () => {
          if (!el.isConnected) return;
          stopVideo?.();
          stopVideo = null;
          fallback();
        };
      } else media.onerror = fallback;
      media.src = srcUrl;
    } else if (/\.zip$/i.test(f.name)) {
      await showZip(el, { ...f, url: srcUrl });
    } else if (/\.pdf$/i.test(f.name)) {
      el.innerHTML = '<iframe title="PDF preview"></iframe>';
      el.firstChild.src = srcUrl;
    } else if (
      native &&
      /\.(txt|md|json|csv|rs|log|py|js|css|xml)$/i.test(f.name)
    ) {
      const pre = document.createElement("pre");
      const response = await fetch(srcUrl);
      if (!response.ok) return fallback();
      pre.textContent = await response.text();
      el.replaceChildren(pre);
    } else if (
      f.local &&
      (/^(text\/)/.test(f.local.type) || /\.(txt|json|md|csv)$/i.test(f.name))
    ) {
      const pre = document.createElement("pre");
      pre.textContent = await f.local.slice(0, 250000).text();
      el.replaceChildren(pre);
    } else fallback();
  } catch {
    fallback();
  }
}
viewer.onclose = () => {
  if (viewer.open) return;
  disposePreview();
  galleryItems = [];
  if (viewer.classList.contains("expanded")) toggleGalleryFullscreen();
  current = null;
  viewer.replaceChildren();
  if (refreshPreview) render();
  refreshPreview = false;
  const idx = visible.indexOf(previewOrigin);
  previewOrigin = null;
  if (idx >= 0)
    (native ? fileCards.get(visible[idx])?.el : $("#files").children[idx])?.focus({ preventScroll: true });
};
for (const d of [sheet, viewer])
  d.onclick = (e) => {
    if (e.target === d && !d.dataset.installing) d.close();
  };
document.addEventListener("keydown", (e) => {
  if (sheet.open || $("#login")?.open) return;
  if (!viewer.open && e.target !== query) {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "j") {
      e.preventDefault();
      go("Transfers");
      return;
    }
    if (selecting && e.key === "Escape") {
      stopSelect();
      return;
    }
    if (selecting && (e.metaKey || e.ctrlKey) && e.key === "a") {
      e.preventDefault();
      selectAll();
      return;
    }
  }
  if (viewer.open) {
    if (videoKey(e, viewer.querySelector("video"))) return;
    if (e.target.matches("audio")) return;
    if (photoView?.key(e)) return;
    if (e.key === "Escape" && viewer.classList.contains("expanded")) {
      e.preventDefault();
      toggleGalleryFullscreen();
      return;
    }
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      step(e.key === "ArrowLeft" ? -1 : 1);
    }
    if (e.key === " " && !viewer.querySelector("audio,video")) {
      e.preventDefault();
      viewer.close();
    }
    return;
  }
  if ((e.metaKey || e.ctrlKey) && e.key === "k") {
    e.preventDefault();
    query.focus();
    query.select();
  }
  if (e.key === "Escape") {
    menu.hidden = true;
    query.value = "";
    render();
    query.blur();
  }
});
function localType(f) {
  const t = f.type.split("/")[0];
  if (heic({ local: f }) || t === "image") return 0;
  if (t === "video" || /\.(mov|mkv|webm|mp4|avi)$/i.test(f.name)) return 1;
  if (t === "audio") return 2;
  if (t === "text" || /\.(docx?|pdf|xlsx?|csv|pptx?|json|md)$/i.test(f.name))
    return 3;
  if (/\.(zip|gz|tar|rar|7z)$/i.test(f.name)) return 4;
  return 5;
}
function add(items, folder = typeof page === "number" ? page : null) {
  if (!items.length) return;
  for (const local of items) {
    const f = {
      local,
      id: nextId++,
      name: local.name,
      size: local.size,
      url: URL.createObjectURL(local),
      type: localType(local),
      added: Date.now(),
      folder,
    };
    if (f.type === 0) {
      if (heic(f))
        decode(f)
          .then((url) => {
            f.thumb = url;
            render();
          })
          .catch(() => {});
      else f.thumb = f.url;
    }
    queueUpload(f);
  }
  order = "Date added";
  tab = "Uploads";
  go("Transfers");
  toast(items.length + " queued · Local simulation");
}
$("#upload").onclick = () => $("#picker").click();
$("#picker").onchange = (e) => {
  add([...e.target.files]);
  e.target.value = "";
};
window.ondragover = (e) => {
  e.preventDefault();
  if (!viewer.open && !sheet.open && !$("#login")?.open)
    $("#drop").hidden = false;
};
window.ondragleave = (e) => {
  if (!e.relatedTarget) $("#drop").hidden = true;
};
window.ondrop = (e) => {
  e.preventDefault();
  $("#drop").hidden = true;
  if (!viewer.open && !sheet.open && !$("#login")?.open)
    add([...e.dataTransfer.files]);
};
// List ordinary ZIP central directory entries without decompressing untrusted contents.
async function showZip(el, f) {
  const blob = f.local || (await (await fetch(f.url)).blob());
  const tail = new DataView(await blob.slice(-65557).arrayBuffer());
  let end = tail.byteLength - 22;
  while (end >= 0 && tail.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw Error("Missing ZIP directory");
  const n = tail.getUint16(end + 10, true),
    start = tail.getUint32(end + 16, true),
    size = tail.getUint32(end + 12, true);
  if (n === 65535 || size > 8388608 || start + size > blob.size)
    throw Error("Unsupported directory");
  const view = new DataView(
    await blob.slice(start, start + size).arrayBuffer(),
  );
  let rows = "",
    off = 0;
  for (let i = 0; i < Math.min(n, 200); i++) {
    if (view.getUint32(off, true) !== 0x02014b50) throw Error("Invalid entry");
    const len = view.getUint16(off + 28, true),
      name = new TextDecoder().decode(
        new Uint8Array(view.buffer, off + 46, len),
      );
    rows +=
      '<div class="between"><strong>' +
      esc(name) +
      "</strong><span>" +
      bytes(view.getUint32(off + 24, true)) +
      "</span></div>";
    off +=
      46 +
      len +
      view.getUint16(off + 30, true) +
      view.getUint16(off + 32, true);
  }
  el.innerHTML =
    '<div class="zipList"><h2>Archive contents</h2><p>' +
    Math.min(n, 200) +
    " of " +
    n +
    " entries</p>" +
    rows +
    "</div>";
}
