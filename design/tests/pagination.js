// Only loaded by qa.html. Run after the in-memory drive has opened.
async function nearEnd(container) {
  const scroll = $("#scroll");
  // Leave space below the viewport. A loader that waits for the bottom fails.
  const last = container.lastElementChild;
  scroll.scrollTop += last.getBoundingClientRect().top -
    scroll.getBoundingClientRect().bottom - 300;
  const before = scroll.scrollTop;
  const gap = last.getBoundingClientRect().top - scroll.getBoundingClientRect().bottom;
  if (gap < 250 || gap > 350) throw Error("Could not position the viewport");
  for (let i = 0; i < 30 && last === container.lastElementChild; i++)
    await new Promise(requestAnimationFrame);
  return before;
}

async function checkPagination() {
  const checks = [];
  function check(condition, label) {
    if (!condition) throw Error(label);
    checks.push(label);
  }
  const scroll = $("#scroll");
  const grid = $("#files");
  const folderGrid = $(".foldergrid");
  const frame = () =>
    new Promise((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(resolve)),
    );
  async function more(container, count, label) {
    const old = container.lastElementChild;
    const image = old.querySelector("img");
    const before = await nearEnd(container);
    await frame();
    check(before > 0 && before === scroll.scrollTop, label + " keeps position");
    check(
      container.childElementCount === count &&
        old.isConnected &&
        (!image || image.isConnected),
      label + " appends without replacing thumbnails",
    );
    check(!container.querySelector("i[data-lucide]"), label + " renders icons");
  }
  login.close();
  loadDrive({
    ...desktopFixture,
    files: fixtureFiles.slice(0, 213),
    folders: Array.from({ length: 218 }, (_, i) => "Album " + i),
  });
  go("My Drive");
  switchLayout(false);
  await frame();
  check(grid.childElementCount === 100 && folderGrid.childElementCount === 100, "Initial counts");
  check(!$("#moreFiles") && !$("#moreFolders"), "No manual paging controls");
  await more(folderGrid, 200, "Folders");
  check(grid.childElementCount === 100, "Folder limit independent of files");
  await more(folderGrid, 218, "Last folders");
  await more(grid, 200, "Grid");
  check(
    folderGrid.childElementCount === 218,
    "File limit independent of folders",
  );
  const row = grid.children[99];
  row.scrollIntoView({ block: "center" });
  const before = scroll.scrollTop;
  row.click();
  await frame();
  step(1);
  viewer.close();
  await frame();
  check(
    row.isConnected && scroll.scrollTop === before,
    "Close gallery without jumping",
  );
  $("#list").click();
  check(
    row.isConnected && grid.classList.contains("list"),
    "List keeps loaded rows",
  );
  $("#select").click();
  row.click();
  await more(grid, 213, "Final list page");
  check(
    row.classList.contains("checked") &&
      grid.querySelectorAll(".tick").length === 213,
    "Selection retained",
  );
  const top = scroll.scrollTop;
  render();
  check(scroll.scrollTop === top, "Background refresh");
  go(0);
  $("#back").click();
  check(
    scroll.scrollTop === top && grid.childElementCount === 213,
    "Back restores expanded list",
  );
  scroll.scrollTop = scroll.scrollHeight;
  await frame();
  check(grid.childElementCount === 213 && !nextPages.size, "Stop at the end");
  $("#forward").click();
  check(
    page === 0 && visible.every((f) => f.folder === 0),
    "Forward restores folder",
  );
  go("My Drive");
  query.value = "Photo 1";
  query.dispatchEvent(new Event("input"));
  await new Promise((resolve) => setTimeout(resolve, 130));
  check(
    visible.length === 111 && grid.childElementCount === 100,
    "Search resets limit",
  );
  await more(grid, 111, "Filtered list");
  go("My Drive");
  $("#fold").click();
  await frame();
  await more(grid, 200, "Collapsed folders");
  check(folderGrid.childElementCount === 100, "Hidden folders stay idle");
  scroll.scrollTop = 0;
  $("#fold").click();
  await more(folderGrid, 200, "Reopened folders");
  loadDrive(desktopFixture);
  go("My Drive");
  switchLayout(false);
  await more(grid, 200, "10,000 files");
  check(visible.length === 10000 && nextPages.size === 1, "Large folder count");
  await more(grid, 300, "Continuous scrolling");
  check(new Set([...grid.children].map(el => el.title)).size === 300, "No duplicates");
  scroll.scrollTop = scroll.scrollHeight;
  go("Transfers");
  await frame();
  check(!nextPages.size && grid.childElementCount === 300, "No stale loads on navigation");
  go("My Drive");
  scroll.scrollTop = scroll.scrollHeight;
  query.value = "absent";
  query.dispatchEvent(new Event("input"));
  await new Promise(resolve => setTimeout(resolve, 140));
  check(!nextPages.size && !visible.length && !grid.querySelector(".file"), "Empty search cancels pending loads");
  go("My Drive");
  scroll.scrollTop = scroll.scrollHeight;
  for (let i = 0; i < 30 && grid.childElementCount === 100; i++)
    await new Promise(requestAnimationFrame);
  check(grid.childElementCount === 200, "Fast scroll to the bottom");
  return checks;
}

// Walk every row of a large library. The DOM should stay bounded even
// when the scroll thumb jumps directly between distant positions.
async function checkFullScroll() {
  login.close();
  loadDrive(desktopFixture);
  go("My Drive");
  switchLayout(false);
  const grid = $("#files"), scroll = $("#scroll");
  const frame = () => new Promise(requestAnimationFrame);
  const mounted = () => Array.from(grid.children);
  let max = 0;
  try {
    for (let i = 0; i < 3; i++) {
      const before = await nearEnd(grid);
      await frame();
      if (Math.abs(scroll.scrollTop - before) > 1) throw Error("Jump on page " + i);
    }
    const seen = new Set();
    const height = scroll.scrollHeight;
    for (let y = 0; y < height + 1; y += 1700) {
      scroll.scrollTop = y;
      const before = scroll.scrollTop;
      virtualFiles.update();
      const cards = mounted();
      max = Math.max(max, cards.length);
      if (scroll.scrollTop !== before || cards.length > 280)
        throw Error("Window jumped or grew at " + before);
      for (const card of cards) seen.add(card.fileItem);
      if (seen.size % 40 === 0) await frame();
    }
    scroll.scrollTop = height;
    await frame();
    await frame();
    mounted().forEach(card => seen.add(card.fileItem));
    if (seen.size !== visible.length || grid.lastElementChild.fileItem !== visible.at(-1))
      throw Error("Window missed items " + seen.size);
    scroll.scrollTop = Math.floor(height / 2);
    await frame();
    await frame();
    const item = mounted().find(card => card.getBoundingClientRect().bottom >
      scroll.getBoundingClientRect().top).fileItem;
    switchLayout(true);
    await frame();
    if (!fileCards.has(item)) throw Error("Lost position switching to list");
    const before = scroll.scrollTop;
    go("Transfers");
    followHistory(-1);
    await frame();
    if (!fileCards.has(item) || Math.abs(scroll.scrollTop - before) > 1)
      throw Error("Lost history position");
    $("#select").click();
    fileCards.get(item).el.click();
    if (!selected.has(item)) throw Error("Wrong selection");
    selectAll();
    if (selected.size !== visible.length) throw Error("Selection truncated");
    return { visited: seen.size, max };
  } finally {
    go("My Drive");
    switchLayout(false);
  }
}

async function checkLargeLibrary() {
  const scroll = $("#scroll"), grid = $("#files");
  const settle = async () => {
    for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
  };
  const firstVisible = () => [...grid.children].find(el =>
    el.getBoundingClientRect().bottom > scroll.getBoundingClientRect().top);
  const check = (condition, label) => { if (!condition) throw Error(label); };
  const data = Array.from({ length: 100000 }, (_, i) => ({
    ...fixtureFiles[0], id: i + 1, path: "", name: "Large " + i + ".jpg",
    added: 1800000000000 - i * 1000,
  }));
  const width = scroll.style.width;
  // A separate chat prevents in-place updates to the shared photo fixture.
  const chat = -810;
  const key = "folders" + chat;
  const original = localStorage.getItem(key);
  const core = window.__TAURI__.core;
  const invokeFixture = core.invoke;
  const result = [];
  try {
    login.close();
    localStorage.setItem(key, "{broken");
    loadDrive({ ...desktopFixture, chat, files: data });
    go("My Drive");
    switchLayout(false);
    check(visible.length === data.length, "Load with damaged folder preferences");
    for (let i = 0; i < 3; i++) await nearEnd(grid);
    for (const layout of [false, true]) {
      switchLayout(layout);
      scroll.scrollTop = scroll.scrollHeight * 0.6;
      await settle();
      const item = firstVisible().fileItem;
      for (const size of ["64%", "84%", "70%", width]) {
        scroll.style.width = size;
        await settle();
        const top = scroll.getBoundingClientRect().top;
        const rect = fileCards.get(item)?.el.getBoundingClientRect();
        check(rect && rect.bottom > top && rect.top < top + 25 &&
          Math.abs(firstVisible().getBoundingClientRect().top - rect.top) < 1,
          "Resize lost " + item.name + " at " + size + " in " + (layout ? "list" : "grid"));
      }
      for (const position of [0, 0.33, 0.97, 0.12, 1]) {
        scroll.scrollTop = scroll.scrollHeight * position;
        await settle();
        check(grid.childElementCount < 300, "DOM grew without bound");
        check(firstVisible(), "Blank viewport");
      }
      check(grid.lastElementChild.fileItem === visible.at(-1), "Last file inaccessible");
      result.push([layout ? "list" : "grid", item.name, grid.lastElementChild.title]);
    }
    let finish;
    core.invoke = (cmd, args) => args.op === "cachedFiles" ?
      new Promise(resolve => { finish = resolve; }) : invokeFixture(cmd, args);
    const pick = label => {
      $("#filter").click();
      [...menu.querySelectorAll("button")].find(el => el.textContent === label).click();
    };
    pick("Available offline");
    pick("Images");
    finish([1]);
    await settle();
    check(filter === "Images" && visible.length === data.length, "Late response changed the filter");
    return result;
  } finally {
    core.invoke = invokeFixture;
    if (original == null) localStorage.removeItem(key);
    else localStorage.setItem(key, original);
    scroll.style.width = width;
    loadDrive(desktopFixture);
    go("My Drive");
    switchLayout(false);
  }
}
