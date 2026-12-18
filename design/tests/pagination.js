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

// Optional longer run. Scroll through the entire sample library and verify
// that the existing cards are mounted until the last batch is displayed.
async function checkFullScroll() {
  login.close();
  loadDrive(desktopFixture);
  go("My Drive");
  switchLayout(false);
  const grid = $("#files");
  const first = grid.firstElementChild;
  try {
    for (let count = 200; count <= 10000; count += 100) {
      const top = await nearEnd(grid);
      if (
        grid.childElementCount !== count ||
        $("#scroll").scrollTop !== top ||
        !first.isConnected
      )
        throw Error("Unexpected count or scroll position at " + count);
    }
    const unique = new Set([...grid.children].map((card) => card.title));
    if (unique.size !== 10000 || nextPages.size)
      throw Error("Duplicate cards or active observer after the last file");
    return unique.size;
  } finally {
    go("My Drive");
  }
}
