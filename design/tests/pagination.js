// Only loaded by qa.html. Run after the in-memory drive has opened.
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
  async function more(button, container, count, label) {
    button.scrollIntoView({ block: "center" });
    const before = scroll.scrollTop;
    const old = container.lastElementChild;
    const image = old.querySelector("img");
    button.click();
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
  check($("#moreFiles").textContent.includes("113 remaining"), "Initial count");
  await more($("#moreFolders"), folderGrid, 200, "Folders");
  check(grid.childElementCount === 100, "Folder limit independent of files");
  await more($("#moreFiles"), grid, 200, "Grid");
  check(
    folderGrid.childElementCount === 200,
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
  await more($("#moreFiles"), grid, 213, "Final list page");
  check(
    row.classList.contains("checked") &&
      grid.querySelectorAll(".tick").length === 213,
    "Selection retained",
  );
  check(!$("#moreFiles"), "No redundant next page");
  const top = scroll.scrollTop;
  render();
  check(scroll.scrollTop === top, "Background refresh");
  go(0);
  $("#back").click();
  check(
    scroll.scrollTop === top && grid.childElementCount === 213,
    "Back restores expanded list",
  );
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
  await more($("#moreFiles"), grid, 111, "Filtered list");
  loadDrive(desktopFixture);
  go("My Drive");
  switchLayout(false);
  await more($("#moreFiles"), grid, 200, "10,000 files");
  check(
    $("#moreFiles").textContent.includes("9800 remaining"),
    "Large folder count",
  );
  return checks;
}
