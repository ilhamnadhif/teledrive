// Run from qa.html only. Exercise production UI handlers with an isolated
// bridge that returns new objects, just like JSON responses from Tauri.
async function checkRefresh() {
  const checks = [];
  function check(condition, label) {
    if (!condition) throw Error(label);
    checks.push(label);
  }
  const bridge = window.__TAURI__.core;
  const original = bridge.invoke;
  const snapshot = {
    ...desktopFixture, chat: -777, folders: ["Alpha", "Bravo"],
    files: structuredClone(fixtureFiles.slice(0, 214)),
  };
  snapshot.files.forEach((f, i) => {
    f.path = i === 0 ? "Alpha" : "Bravo";
    f.fav = false;
  });
  const tick = () => new Promise(resolve => setTimeout(resolve, 0));
  let job = 0, failRead = false, failEdit, onRead, reads = 0;
  async function complete() {
    job++;
    await refreshJobs();
  }
  bridge.invoke = async (_, { op, p }) => {
    if (op === "jobs")
      return [{id: job, kind: "Upload", state: "Completed", done: 1,
        file: structuredClone(snapshot.files[0])}];
    if (op === "library") {
      reads++;
      if (failRead) throw Error("Simulated read failure");
      const data = structuredClone(snapshot);
      const callback = onRead;
      onRead = null;
      if (callback) await callback();
      return data;
    }
    if (op === "edit") {
      if (p.id === failEdit) throw Error("Simulated edit failure");
      const f = snapshot.files.find(item => item.id === p.id);
      if (p.fv !== undefined) f.fav = p.fv;
      if (p.name !== undefined) f.name = p.name;
      if (p.folder !== undefined) f.path = p.folder;
      if (p.trash !== undefined) f.trash = p.trash;
      return structuredClone(f);
    }
    throw Error("Unexpected operation " + op);
  };
  try {
    login.close();
    loadDrive(structuredClone(snapshot));
    allowWrite = true;
    order = "Date added";
    go("My Drive");
    go(1);
    await nearEnd($("#files"));
    $("#select").click();
    $("#files").children[3].click();
    $("#files").children[105].click();
    const chosen = [...selected];
    const scroll = $("#scroll");
    scroll.scrollTop = 520;
    const top = scroll.scrollTop;
    snapshot.folders.unshift("Aardvark");
    snapshot.files.unshift({...snapshot.files[0], id: 50000, name: "New.jpg"});
    await complete();
    check(page === 2 && folders[page] === "Bravo" &&
      visible.every(f => f.path === "Bravo"), "Keep active folder");
    check(chosen.every(f => selected.has(f)) &&
      document.querySelectorAll(".file.checked").length === 2, "Keep multi-page selection");
    check(top > 0 && scroll.scrollTop === top &&
      $("#files").children.length === 200, "Keep expanded list and scroll");
    go("Favorites");
    snapshot.folders.unshift("001");
    await complete();
    $("#back").click();
    check(folders[page] === "Bravo" && scroll.scrollTop === top, "Remap Back history");
    $("#back").click();
    snapshot.folders.shift();
    await complete();
    $("#forward").click();
    check(folders[page] === "Bravo", "Remap Forward history");
    await preview(visible[3]);
    const image = current;
    const canvas = $(".canvas");
    await complete();
    check(current === image && canvas.isConnected, "Keep active preview mounted");
    $("#mark").click();
    await tick();
    check($("#mark").getAttribute("aria-pressed") === "true", "Show confirmed star");
    viewer.close();
    go("Favorites");
    check(visible.length === 1 && visible[0] === image, "Star reaches Favorites");
    const start = reads;
    onRead = () => updateEntry(image, {name: "Renamed.jpg"});
    await complete();
    check(reads === start + 2 && visible[0].name === "Renamed.jpg",
      "Late snapshot cannot undo an edit");
    failRead = true;
    let failed = false;
    try { await complete(); } catch { failed = true; }
    check(failed && jobs[0].id !== job, "Failed read does not acknowledge completion");
    failRead = false;
    const retry = reads;
    await Promise.all([refreshJobs(), refreshJobs()]);
    check(jobs[0].id === job && reads === retry + 1, "Retry completion exactly once");
    go("My Drive");
    $("#select").click();
    selectAll();
    await complete();
    check(selected.size === visible.length, "Keep Select all including unloaded files");
    snapshot.files.pop();
    await complete();
    check(selected.size === visible.length, "Drop deleted selection");
    stopSelect();
    const targets = visible.slice(0, 3);
    selecting = true;
    for (const f of targets) selected.add(f);
    failEdit = targets[1].id;
    try { await updateEntries(targets, {fv: true}); }
    catch (e) { if (e.message !== "Simulated edit failure") throw e; }
    check(targets[0].fav && selected.size === 2 && !selected.has(targets[0]),
      "Partial bulk failure keeps unfinished entries");
    failEdit = null;
    await updateEntries([...selected], {fv: true});
    check(!selecting && targets.every(f => f.fav), "Retry remaining entries");
    order = "Size";
    render();
    const ids = visible.map(f => f.id).join();
    snapshot.files.reverse();
    await complete();
    check(visible.map(f => f.id).join() === ids, "Stable sort for equal sizes");
    go(folders.indexOf("Bravo"));
    snapshot.files = snapshot.files.filter(f => f.path !== "Bravo");
    snapshot.folders = ["Alpha", "New", "Other"];
    await complete();
    check(page === "My Drive", "Removed folder returns to root");
    order = "Date added";
    snapshot.files = structuredClone(fixtureFiles.slice(0, 4));
    Object.assign(snapshot.files[1], {type: 1, name: "Video.mp4", url: "assets/ocean.mp4"});
    await complete();
    const video = visible[1];
    await preview(video);
    $(".stage > button:last-child").click();
    check(current.type === 0 && galleryItems.length === 4, "Mixed gallery stays mixed");
    $(".stage > button:first-child").click();
    check(current === video, "Previous returns to video");
    viewer.close();
    await preview(visible[0]);
    step(1);
    check(galleryItems.length === 3 && current === visible[2], "Direct photo opens photo-only gallery");
    snapshot.files = [snapshot.files[2]];
    await complete();
    check(galleryItems.length === 1 && galleryIndex === 0 &&
      $(".stage > button").disabled && $(".filmstrip").hidden, "Remove stale neighbors");
    snapshot.files = [];
    await complete();
    check(!viewer.open, "Close removed preview");
    onRead = () => loadDrive(structuredClone(desktopFixture));
    await complete();
    check(activeChat === desktopFixture.chat && files.length === 10000 &&
      !allowWrite && !jobs.length && !selected.size, "Ignore previous channel response");
    return checks;
  } finally {
    bridge.invoke = original;
    if (viewer.open) viewer.close();
    order = "Date added";
    loadDrive(structuredClone(desktopFixture));
    go("My Drive");
  }
}

async function checkTransferControls() {
  const checks = [];
  function check(ok, name) {
    if (!ok) throw Error(name);
    checks.push(name);
  }
  const bridge = window.__TAURI__.core, original = bridge.invoke;
  const tick = () => new Promise(resolve => setTimeout(resolve, 0));
  let row = {id: 12, kind: "Upload", state: "Pending", done: 0,
    file: {...fixtureFiles[0], id: -1}};
  let lastAction, finish, fail = false;
  bridge.invoke = async (_, {op, p}) => {
    if (op === "jobs") return [structuredClone(row)];
    if (op === "control") {
      lastAction = p.action;
      row.state = p.action === "pause" ? "Paused" : "Pending";
      return;
    }
    if (op === "install") {
      if (fail) throw Error("Simulated download error");
      await new Promise(resolve => { finish = resolve; });
      return;
    }
    throw Error("Unexpected operation " + op);
  };
  try {
    login.close();
    loadDrive({...desktopFixture, chat: -778, files: fixtureFiles.slice(0, 8)});
    allowWrite = true;
    go("My Drive");
    const card = $(".file");
    await refreshJobs();
    check(card.isConnected, "Queue updates keep thumbnails mounted");
    tab = "Pending";
    go("Transfers");
    const single = () => $('[data-do="toggle:12"]');
    const all = () => $('#workspace [data-do="toggleAll"]');
    check(single().title === "Pause" && all().title === "Pause all", "Pending controls match action");
    single().click();
    await tick();
    check(lastAction === "pause" && single().title === "Resume", "Pause single");
    all().click();
    await tick();
    check(lastAction === "resume" && row.state === "Pending", "Resume all");
    all().click();
    await tick();
    check(lastAction === "pause" && row.state === "Paused", "Pause all");
    allowWrite = false;
    row = {...row, kind: "Download", id: 13};
    tab = "All";
    await refreshJobs();
    all().click();
    await tick();
    check(!sheet.open && lastAction === "resume", "Download-only resume needs no channel writes");
    const installation = installUpdate("1.2.3");
    sheet.click();
    check(sheet.open && !sheet.dispatchEvent(new Event("cancel", {cancelable:true})),
      "Keep update progress open until completion");
    finish();
    await installation;
    check(sheet.open && $("#sheet .primary").textContent === "Restart now",
      "Offer restart after update");
    $("#sheet .actions button").click();
    check(!sheet.open, "Allow later restart");
    fail = true;
    await installUpdate("1.2.3");
    check(sheet.open && $("#sheet h2").textContent === "Update failed" &&
      !sheet.dataset.installing, "Allow recovery after update failure");
  } finally {
    bridge.invoke = original;
    if (sheet.open) sheet.close();
    loadDrive(structuredClone(desktopFixture));
    go("My Drive");
  }
  return checks;
}
