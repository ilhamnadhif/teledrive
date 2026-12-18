// Only the desktop app uses the binary thumbnail bridge. Keep decoded images
// near the viewport and a small working set of compressed blobs for backtracking.
function createThumbnails(scroll, viewer) {
  const nearby = new Set();
  const active = new Map();
  const recent = new Map();
  let bytes = 0, ticket = 0, generation = 0;
  let frame = 0, lastTop = 0, direction = 1, settle, fast = false;

  function remember(key, data) {
    const binary = Array.isArray(data) ? new Uint8Array(data) : data;
    const blob = new Blob([binary], { type: "image/jpeg" });
    const item = { url: URL.createObjectURL(blob), size: blob.size };
    recent.set(key, item);
    bytes += item.size;
    while (recent.size > 128 || bytes > 16 * 1024 * 1024) {
      const [oldKey, old] = recent.entries().next().value;
      URL.revokeObjectURL(old.url);
      bytes -= old.size;
      recent.delete(oldKey);
    }
  }

  function schedule() {
    if (!frame) frame = requestAnimationFrame(pump);
  }
  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const img = entry.target;
      if (!img.isConnected) continue;
      if (entry.isIntersecting) nearby.add(img);
      else {
        nearby.delete(img);
        delete img.dataset.unavailable;
        img.removeAttribute("src");
      }
    }
    schedule();
  }, { root: scroll, rootMargin: "520px 0px" });

  function watch(root) {
    for (const img of root.querySelectorAll("img[data-thumb-id]")) {
      delete img.dataset.unavailable;
      observer.observe(img);
    }
  }
  function unwatch(root) {
    for (const img of root.querySelectorAll("img[data-thumb-id]")) {
      observer.unobserve(img);
      nearby.delete(img);
    }
  }
  function reset() {
    observer.disconnect();
    nearby.clear();
    // Give the observer time to report reused cards after a background refresh.
    requestAnimationFrame(schedule);
  }
  function cancel(job) {
    if (job.cancelled) return;
    job.cancelled = true;
    invoke("cancelThumbnail", { ticket: job.ticket }).catch(() => {});
  }
  function clear() {
    observer.disconnect();
    nearby.clear();
    generation++;
    for (const job of active.values()) cancel(job);
    for (const img of document.querySelectorAll("img[data-thumb-id][src]"))
      img.removeAttribute("src");
    for (const item of recent.values()) URL.revokeObjectURL(item.url);
    recent.clear();
    bytes = 0;
  }

  async function load(key, id) {
    const job = { ticket: ++ticket, generation };
    active.set(key, job);
    try {
      const data = await window.__TAURI__.core.invoke("thumbnail", {
        chat: activeChat, id, ticket: job.ticket,
      });
      if (job.generation !== generation || job.cancelled) return;
      if (!data?.byteLength && !data?.length) throw Error("Empty thumbnail");
      remember(key, data);
    } catch {
      if (!job.cancelled && job.generation === generation) {
        // A conversion failure must not spin a retry loop. Re-entering the
        // viewport or rendering a new page permits one fresh attempt.
        for (const img of candidates())
          if (+img.dataset.thumbId === id) {
            img.dataset.unavailable = "true";
            img.alt = "No thumbnail";
          }
      }
    } finally {
      active.delete(key);
      schedule();
    }
  }
  function candidates() {
    if (document.hidden || offlinePreview()) return [];
    if (viewer.open) return viewer.querySelectorAll(".filmstrip img[data-thumb-id]");
    return nearby;
  }

  function pump() {
    frame = 0;
    const bounds = scroll.getBoundingClientRect();
    const wanted = new Map();
    const ready = [];
    for (const img of candidates()) {
      if (!img.isConnected || img.hasAttribute("src") || img.dataset.unavailable) continue;
      const id = +img.dataset.thumbId;
      const key = activeChat + "/" + id;
      const cached = recent.get(key);
      if (cached) {
        recent.delete(key);
        recent.set(key, cached);
        ready.push([img, cached.url]);
        continue;
      }
      const rect = img.getBoundingClientRect();
      if (!rect.width || !rect.height) continue;
      let priority;
      if (viewer.open) {
        priority = Math.abs(id === current.id ? 0 :
          rect.left + rect.width / 2 - innerWidth / 2);
      } else {
        const ahead = rect.top - bounds.bottom;
        const behind = bounds.top - rect.bottom;
        const distance = Math.max(ahead, behind);
        if (distance > 0) {
          // Only prefetch in the direction of travel. An expensive fallback
          // without a Telegram thumbnail waits until much closer to the edge.
          if ((direction > 0 ? ahead : behind) < 0 ||
              distance > (img.dataset.small ? 520 : 110)) continue;
          priority = 10000 + distance;
        } else priority = Math.abs(rect.top - bounds.top);
      }
      if (!wanted.has(key) || priority < wanted.get(key).priority)
        wanted.set(key, { id, priority });
    }
    for (const [img, url] of ready) {
      img.alt = "";
      img.src = url;
    }
    for (const [key, job] of active)
      if (!wanted.has(key)) cancel(job);
    if (fast && !viewer.open) return;
    const limit = viewer.open ? 2 : 3;
    for (const [key, item] of [...wanted].sort((a,b) => a[1].priority - b[1].priority)) {
      if (active.size >= limit) break;
      if (active.has(key)) continue;
      if (item.priority >= 10000 && active.size) break;
      load(key, item.id);
    }
  }

  scroll.addEventListener("scroll", () => {
    const delta = scroll.scrollTop - lastTop;
    lastTop = scroll.scrollTop;
    if (delta) direction = Math.sign(delta);
    if (Math.abs(delta) > 75) fast = true;
    if (fast) {
      clearTimeout(settle);
      settle = setTimeout(() => { fast = false; schedule(); }, 75);
    }
    schedule();
  }, { passive: true });
  viewer.addEventListener("close", schedule);
  document.addEventListener("visibilitychange", schedule);
  const resize = new ResizeObserver(schedule);
  resize.observe(scroll);
  resize.observe(document.querySelector("#files"));
  function peek(id) {
    return recent.get(activeChat + "/" + id)?.url;
  }
  return { watch, unwatch, reset, schedule, clear, peek };
}
