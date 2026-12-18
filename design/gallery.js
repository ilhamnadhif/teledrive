// All dimensions are in CSS pixels, with pan offsets relative to the canvas center.
function photoBounds(w, h, width, height, angle, scale) {
  const rotated = Math.abs(angle % 180) === 90;
  const x = rotated ? height : width;
  const y = rotated ? width : height;
  return {
    fit: Math.min(w / x, h / y),
    dx: Math.max(0, (x * scale - w) / 2),
    dy: Math.max(0, (y * scale - h) / 2),
  };
}
function zoomOffset(offset, anchor, ratio) {
  return anchor + (offset - anchor) * ratio;
}
function photoStrip(items, index) {
  const start = Math.max(0, Math.min(index - 4, items.length - 9));
  return items.slice(start, start + 9);
}

function bufferedAhead(media) {
  const ranges = media.buffered, time = media.currentTime;
  for (let i = 0; i < ranges.length; i++) {
    if (ranges.start(i) <= time && ranges.end(i) > time)
      return ranges.end(i) - time;
  }
  return 0;
}

// Estimate from the original size and duration. Keep extra time in reserve
// when recent TDLib reads are close to (or below) the playback rate.
function bufferPlan(size, duration, rate) {
  const demand = size / duration;
  if (!Number.isFinite(demand) || !(demand > 0)) return { ahead: 24, start: 2.5 };
  const slow = rate > 0 && rate < demand * 1.25;
  const seconds = slow ? 9 : 5;
  return {
    ahead: Math.max(4, Math.min(64, Math.ceil(demand * seconds / 1048576))),
    start: slow ? 4 : demand > 4000000 ? 2.5 : 1.2,
  };
}

function videoHistory(key, position) {
  try {
    const store = "video-positions";
    let entries = [];
    try {
      const parsed = JSON.parse(localStorage.getItem(store) || "[]");
      if (Array.isArray(parsed)) entries = parsed.filter(row =>
        Array.isArray(row) && typeof row[0] === "string" && Number.isFinite(row[1]));
    } catch { /* Recreate damaged playback history on the next save. */ }
    if (position === undefined) return entries.find(([id]) => id === key)?.[1] || 0;
    const rows = entries.filter(([id]) => id !== key);
    if (position > 0) rows.unshift([key, position]);
    localStorage.setItem(store, JSON.stringify(rows.slice(0, 150)));
  } catch { return 0; }
}

const resumeAfterSeek = new WeakSet();
function videoKey(e, media) {
  if (!media || e.metaKey || e.ctrlKey || e.altKey) return false;
  const key = e.key.toLowerCase();
  if (key === "arrowleft" || key === "arrowright") {
    if (!Number.isFinite(media.duration)) return false;
    const amount = (key === "arrowleft" ? -1 : 1) * (e.shiftKey ? 30 : 5);
    media.currentTime = Math.max(0, Math.min(media.duration, media.currentTime + amount));
  } else if (key === "arrowup" || key === "arrowdown") {
    media.muted = false;
    media.volume = Math.min(1, Math.max(0, media.volume + (key === "arrowup" ? 0.05 : -0.05)));
  } else if (key === "m") media.muted = !media.muted;
  else if (key === "f") toggleGalleryFullscreen();
  else if (key === " ") {
    if (!resumeAfterSeek.delete(media)) {
      if (media.paused) media.play().catch(() => {});
      else media.pause();
    }
  } else return false;
  e.preventDefault();
  return true;
}

let stopVideo, playbackUpdates = Promise.resolve(), stopPhotoWarmup;
function prepareVideo(media, file, offline = false) {
  const controller = new AbortController();
  const on = (type, fn) =>
    media.addEventListener(type, fn, { signal: controller.signal });
  const chat = activeChat;
  const key = [chat, file.id, file.size, file.added].join("/");
  let active, starting = true, deadline, indicator, lastSaved = 0, triedResume = false;
  let previous = 0, measured = Date.now(), speed = 0, polling = false, recovery;
  let recovering = false, resumeAt = 0;
  const status = document.createElement("span");
  status.className = "videoBuffer";
  status.setAttribute("role", "status");
  status.textContent = "Buffering…";
  status.hidden = true;
  media.after(status);

  function buffer(enabled, closing = false) {
    if (offline || (enabled === active && !closing)) return;
    active = enabled;
    previous = 0;
    measured = Date.now();
    playbackUpdates = playbackUpdates
      .then(() => invoke("playback", { chat, id: file.id, enabled, closing }))
      .catch(() => {});
  }
  function waiting() {
    if (indicator || (!starting && media.paused && !resumeAfterSeek.has(media))) return;
    indicator = setTimeout(() => (status.hidden = false), 300);
  }
  function ready() {
    clearTimeout(indicator);
    indicator = null;
    status.hidden = true;
  }
  function cancelStart() {
    starting = false;
    clearTimeout(deadline);
  }
  function start() {
    if (!starting) return;
    cancelStart();
    media.play().catch(() => {
      if (media.paused) {
        ready();
        buffer(false);
      }
    });
  }
  function checkBuffer() {
    if (!starting || media.readyState < 2) return;
    const remaining = media.duration - media.currentTime;
    const plan = bufferPlan(file.size, media.duration, speed);
    if (offline || bufferedAhead(media) >= Math.min(plan.start, remaining - 0.05)) start();
    // WebKit may suspend preloading until playback actually starts.
    else deadline ??= setTimeout(start, 4000);
  }
  function remember() {
    if (recovering || !triedResume || !Number.isFinite(media.duration) || media.seeking) return;
    const time = media.currentTime;
    videoHistory(key, time >= 3 && time < media.duration - 3 ? time : 0);
    lastSaved = Date.now();
  }
  async function measure() {
    if (polling || controller.signal.aborted) return;
    polling = true;
    try {
      const plan = bufferPlan(file.size, media.duration, speed);
      if (active) {
        const stats = await invoke("streamStats", { chat, id: file.id, ahead: plan.ahead });
        if (controller.signal.aborted) return;
        if (stats && active) {
          const now = Date.now();
          const rate = Math.max(0, stats.bytes - previous) * 1000 / Math.max(1, now - measured);
          previous = stats.bytes;
          measured = now;
          speed = speed ? speed * 0.55 + rate * 0.45 : rate;
        }
      }
      const label = document.querySelector?.("#streamStats");
      if (label) {
        const delivery = offline ? "Offline" : media.paused && !starting ? "Paused" :
          speed >= 100000 ? (speed / 1000000).toFixed(1) + " MB/s" :
          speed > 1024 ? Math.round(speed / 1000) + " KB/s" : "0 KB/s";
        label.textContent = delivery + " · " + bufferedAhead(media).toFixed(1) + "s buffered";
      }
    } catch { /* Statistics are optional. */ }
    finally { polling = false; }
  }
  const meter = setInterval(measure, 1000);
  on("loadedmetadata", () => {
    if (recovering) {
      recovering = false;
      triedResume = true;
      if (resumeAt > 0 && resumeAt < media.duration) media.currentTime = resumeAt;
      media.play().catch(() => {
        if (media.paused) {
          ready();
          buffer(false);
        }
      });
    } else if (!triedResume) {
      triedResume = true;
      const position = videoHistory(key);
      if (position >= 3 && position < media.duration - 3) media.currentTime = position;
    }
    measure();
  });
  on("loadeddata", checkBuffer);
  on("canplay", () => {
    if (!starting && !media.seeking) ready();
    checkBuffer();
  });
  on("progress", checkBuffer);
  on("play", () => {
    resumeAfterSeek.delete(media);
    cancelStart();
    buffer(true);
  });
  on("playing", ready);
  on("waiting", waiting);
  on("seeking", () => {
    // Stop the playback clock while WebKit decodes from the prior keyframe.
    // Leave a user-paused video alone. A second seek replaces the first.
    if (!starting && !media.paused && !media.ended) {
      resumeAfterSeek.add(media);
      media.pause();
    }
    buffer(false);
    if (starting) buffer(true);
    waiting();
  });
  on("seeked", () => {
    if (media.seeking) return;
    if (resumeAfterSeek.delete(media) && !media.ended) {
      media.play().catch(() => {
        if (media.paused) {
          ready();
          buffer(false);
        }
      });
    }
    if (media.readyState >= 3 || (media.paused && !starting)) ready();
    checkBuffer();
  });
  on("timeupdate", () => {
    if (!media.seeking && media.readyState >= 3 && !media.paused) ready();
    if (Date.now() - lastSaved > 5000) remember();
  });
  on("dblclick", (event) => {
    if (event.clientY >= media.getBoundingClientRect().bottom - 45) return;
    event.preventDefault();
    toggleGalleryFullscreen();
  });
  on("drive-wake", () => {
    if (offline || recovering || media.ended || (media.paused && !starting)) return;
    const at = media.currentTime;
    buffer(false);
    buffer(true);
    clearTimeout(recovery);
    recovery = setTimeout(() => {
      if (media.currentTime !== at || media.readyState >= 3 || (media.paused && !starting)) return;
      cancelStart();
      // load() resets the clock and emits pause/timeupdate before metadata.
      // Keep the saved position intact if the reload fails or the viewer closes.
      remember();
      recovering = true;
      resumeAt = at;
      media.load();
    }, 3000);
  });
  function pause() {
    if (!media.ended && (resumeAfterSeek.has(media) || !media.paused)) return;
    resumeAfterSeek.delete(media);
    clearTimeout(recovery);
    cancelStart();
    ready();
    remember();
    buffer(false);
  }
  on("pause", pause);
  on("ended", pause);
  waiting();
  buffer(true);
  return () => {
    controller.abort();
    resumeAfterSeek.delete(media);
    clearTimeout(recovery);
    clearInterval(meter);
    cancelStart();
    ready();
    remember();
    buffer(false, true);
    status.remove();
  };
}

function warmNearbyPhotos() {
  if (!native || filter === "Available offline" || galleryItems.length < 2) return;
  const chat = activeChat;
  const ids = [...new Set([1, -1].map(delta =>
    galleryItems[(galleryIndex + delta + galleryItems.length) % galleryItems.length]
  ).filter(f => f.type === 0 && f.size <= 8 * 1048576).map(f => f.id))];
  if (!ids.length) return;
  let started = false;
  const timer = setTimeout(() => {
    started = true;
    invoke("warmPhotos", { chat, ids }).catch(() => {});
  }, 450);
  stopPhotoWarmup = () => {
    clearTimeout(timer);
    if (started) invoke("warmPhotos", { chat, ids: [] }).catch(() => {});
  };
}

let photoView,
  galleryItems = [],
  galleryIndex = 0,
  galleryFullscreen = false;
function disposePreview() {
  stopPhotoWarmup?.();
  stopPhotoWarmup = null;
  stopVideo?.();
  stopVideo = null;
  photoView?.dispose();
  photoView = null;
  const media = viewer.querySelector("video, audio");
  if (media) {
    media.onerror = null;
    media.pause();
    media.removeAttribute("src");
    media.load();
  }
}
function galleryButton(id, glyph, label) {
  return `<button id="${id}" aria-label="${label}" title="${label}">${icon(glyph)}</button>`;
}
function galleryControls() {
  return `<div class="photoTools" role="group" aria-label="Photo controls">
    ${galleryButton("zoomOut", "zoom-out", "Zoom out (−)")}
    <button id="fitPhoto" title="Fit image (0)" aria-label="Fit image">Fit</button>
    ${galleryButton("zoomIn", "zoom-in", "Zoom in (+)")}
    <span></span>
    <button id="actualPhoto" title="Actual size (1)">1:1</button>
    ${galleryButton("rotatePhoto", "rotate-cw", "Rotate right (R)")}
    ${galleryButton("expandPhoto", "expand", "Full screen (F)")}
  </div><div class="filmstrip" role="group" aria-label="Nearby photos"></div>`;
}
function refreshFilmstrip() {
  const strip = $(".filmstrip");
  if (!strip) return;
  strip.replaceChildren();
  thumbnails?.schedule();
  strip.hidden = galleryItems.length < 2;
  if (!strip.hidden) {
    for (const photo of photoStrip(galleryItems, galleryIndex)) {
      const button = document.createElement("button");
      button.title = photo.name;
      button.setAttribute("aria-label", photo.name);
      button.setAttribute("aria-current", String(photo === current));
      if (photo.thumb) {
        const img = new Image();
        img.alt = "";
        img.draggable = false;
        img.onerror = () => {
          button.textContent = "⋯";
        };
        if (offlinePreview()) {
          const src = thumbnails.peek(photo.id);
          if (src) img.src = src;
          else img.alt = "…";
        } else if (thumbnails) img.dataset.thumbId = photo.id;
        else img.src = photo.thumb;
        button.append(img);
      } else button.textContent = "⋯";
      button.onclick = () => {
        if (photo !== current) preview(photo);
      };
      strip.append(button);
    }
  }
}
function setupGallery() {
  refreshFilmstrip();
  $("#expandPhoto").onclick = toggleGalleryFullscreen;
  for (const button of viewer.querySelectorAll(
    ".photoTools button:not(#expandPhoto)",
  ))
    button.disabled = true;
  refreshExpandButton();
}
function refreshExpandButton() {
  const button = $("#expandPhoto");
  if (!button) return;
  const expanded = viewer.classList.contains("expanded");
  button.title = expanded ? "Exit full screen (F)" : "Full screen (F)";
  button.setAttribute("aria-label", button.title);
  button.innerHTML = icon(expanded ? "shrink" : "expand");
  draw(button);
}
async function toggleGalleryFullscreen() {
  const expand = viewer.classList.toggle("expanded");
  refreshExpandButton();
  const win = window.__TAURI__?.window?.getCurrentWindow();
  if (!win) return;
  try {
    if (expand && !(await win.isFullscreen()) && viewer.open) {
      galleryFullscreen = true;
      await win.setFullscreen(true);
    } else if (!expand && galleryFullscreen) {
      galleryFullscreen = false;
      await win.setFullscreen(false);
    }
  } catch {
    galleryFullscreen = false;
  }
}
function mountPhoto(canvas, img) {
  let scale = 1,
    x = 0,
    y = 0,
    angle = 0,
    fit = true,
    drag,
    gesture,
    frame;
  const width = img.naturalWidth,
    height = img.naturalHeight;
  const bounds = () =>
    photoBounds(
      canvas.clientWidth,
      canvas.clientHeight,
      width,
      height,
      angle,
      scale,
    );
  const clamp = (v, m) => Math.min(m, Math.max(-m, v));
  const range = () => {
    const base = bounds().fit;
    return [Math.min(0.1, base / 2), Math.max(8, base * 4)];
  };
  const minus = $("#zoomOut"),
    plus = $("#zoomIn"),
    reset = $("#fitPhoto");
  for (const button of viewer.querySelectorAll(".photoTools button"))
    button.disabled = false;
  function paint() {
    frame = null;
    if (!canvas.clientWidth || !canvas.clientHeight) return;
    if (fit) scale = bounds().fit;
    const { dx, dy } = bounds();
    x = clamp(x, dx);
    y = clamp(y, dy);
    img.style.transform = `translate3d(${x}px,${y}px,0) rotate(${angle}deg) scale(${scale})`;
    canvas.style.cursor = drag ? "grabbing" : dx || dy ? "grab" : "zoom-in";
    reset.textContent = Math.round(scale * 100) + "%";
    reset.classList.toggle("fitted", fit);
    const [min, max] = range();
    minus.disabled = scale <= min;
    plus.disabled = scale >= max;
  }
  function queue() {
    if (!frame) frame = requestAnimationFrame(paint);
  }
  function zoom(target, event) {
    if (!Number.isFinite(target) || !canvas.clientWidth || !canvas.clientHeight)
      return;
    const [min, max] = range();
    const next = Math.min(max, Math.max(min, target));
    const box = canvas.getBoundingClientRect();
    const ax = Number.isFinite(event?.clientX)
      ? event.clientX - box.left - box.width / 2
      : 0;
    const ay = Number.isFinite(event?.clientY)
      ? event.clientY - box.top - box.height / 2
      : 0;
    x = zoomOffset(x, ax, next / scale);
    y = zoomOffset(y, ay, next / scale);
    scale = next;
    fit = false;
    queue();
  }
  function center() {
    fit = true;
    x = y = 0;
    queue();
  }
  function rotate() {
    angle = (angle + 90) % 360;
    center();
  }
  reset.onclick = center;
  minus.onclick = () => zoom(scale / 1.25);
  plus.onclick = () => zoom(scale * 1.25);
  $("#actualPhoto").onclick = () => {
    x = y = 0;
    zoom(1);
  };
  $("#rotatePhoto").onclick = rotate;
  canvas.classList.add("photoCanvas");
  img.draggable = false;
  img.style.width = width + "px";
  img.style.height = height + "px";
  canvas.replaceChildren(img);
  const events = new AbortController();
  const listen = (type, fn) =>
    canvas.addEventListener(type, fn, {
      signal: events.signal,
      passive: false,
    });
  listen("dblclick", (e) => {
    e.preventDefault();
    if (fit) zoom(Math.max(1, scale * 2), e);
    else center();
  });
  listen("wheel", (e) => {
    e.preventDefault();
    if (gesture) return;
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      x -= e.deltaX;
      queue();
      return;
    }
    const delta = e.deltaY * (e.deltaMode === 1 ? 16 : 1);
    zoom(
      scale * Math.exp(clamp(-delta * (e.ctrlKey ? 0.012 : 0.003), 0.55)),
      e,
    );
  });
  listen("gesturestart", (e) => {
    e.preventDefault();
    gesture = scale;
  });
  listen("gesturechange", (e) => {
    e.preventDefault();
    if (gesture) zoom(gesture * e.scale, e);
  });
  listen("gestureend", (e) => {
    e.preventDefault();
    gesture = null;
  });
  listen("pointerdown", (e) => {
    if (e.button !== 0 || !e.isPrimary) return;
    drag = { x: e.clientX - x, y: e.clientY - y };
    if (canvas.hasPointerCapture(e.pointerId) || e.isTrusted)
      canvas.setPointerCapture(e.pointerId);
    queue();
  });
  listen("pointermove", (e) => {
    if (!drag || !e.isPrimary) return;
    x = e.clientX - drag.x;
    y = e.clientY - drag.y;
    queue();
  });
  function endDrag() {
    drag = null;
    queue();
  }
  listen("lostpointercapture", endDrag);
  listen("pointerup", endDrag);
  listen("pointercancel", endDrag);
  const observer = new ResizeObserver(queue);
  observer.observe(canvas);
  paint();
  return {
    key(e) {
      const action = {
        "+": plus,
        "=": plus,
        "-": minus,
        _: minus,
        0: reset,
        1: $("#actualPhoto"),
        r: $("#rotatePhoto"),
        f: $("#expandPhoto"),
      }[e.key.toLowerCase()];
      if (!action || e.altKey || (e.ctrlKey && e.metaKey)) return false;
      e.preventDefault();
      action.click();
      return true;
    },
    dispose() {
      observer.disconnect();
      events.abort();
      cancelAnimationFrame(frame);
    },
  };
}
if (typeof module !== "undefined")
  module.exports = { photoBounds, zoomOffset, photoStrip, bufferedAhead, prepareVideo, videoKey, videoHistory, bufferPlan };
