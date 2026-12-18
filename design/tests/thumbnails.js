// Only qa.html loads this file. Simulate slow native responses without using
// Telegram and exercise the real viewport observers, Blob URLs and gallery.
async function checkThumbnails() {
  const passed = [];
  const check = (value, label) => {
    if (!value) throw Error(label);
    passed.push(label);
  };
  const wait = (ms) => new Promise(resolve => setTimeout(resolve, ms));
  async function until(predicate, label) {
    for (let i = 0; i < 150 && !predicate(); i++) await wait(20);
    check(predicate(), label);
  }
  const bridge = window.__TAURI__.core;
  const original = bridge.invoke;
  const data = await (await fetch("assets/alps.jpg")).arrayBuffer();
  const requests = [], cancelled = [];
  const scroll = $("#scroll");
  const rows = $("#files");
  const img = i => rows.children[i].querySelector(".thumb img");
  let running = 0, peak = 0, delay = 130;
  const drive = {
    ...desktopFixture, chat: -790,
    files: structuredClone(fixtureFiles.slice(0, 400)).map(f => ({...f, hasThumb: true})),
  };
  bridge.invoke = async (cmd, args) => {
    if (cmd === "thumbnail" && args.chat === drive.chat) {
      requests.push({ ...args, top: scroll.scrollTop });
      peak = Math.max(peak, ++running);
      await wait(delay);
      running--;
      return data;
    }
    if (args.op === "cancelThumbnail") cancelled.push(args.p.ticket);
    return original(cmd, args);
  };
  try {
    login.close();
    loadDrive(structuredClone(drive));
    go("Images");
    switchLayout(false);
    await until(() => requests.length >= 3, "Start visible cards");
    check(requests.slice(0,3).every(r => r.id <= 5), "Top row priority");
    scroll.scrollTop = scroll.scrollHeight;
    await until(() => cancelled.includes(requests[0].ticket), "Cancel stale requests");
    delay = 5;
    await until(() => img(99)?.naturalWidth > 0, "Finish at fast scroll destination");
    check(peak <= 3 && requests.length < 50, "Bound concurrency and skip distant rows");
    check(!img(0).hasAttribute("src"), "Release offscreen images");
    scroll.scrollTop = 0;
    await until(() => img(0).naturalWidth > 0, "Load first visible row again");
    const loaded = img(0);
    const url = loaded.getAttribute("src");
    check(url.startsWith("blob:"), "Decode from local binary data");
    const count = requests.filter(r => r.id === 1).length;
    const first = rows.firstElementChild;
    loadDrive(structuredClone(drive));
    render();
    check(rows.firstElementChild === first && img(0) === loaded, "Keep cards on refresh");
    $("#select").click();
    first.click();
    check(first.classList.contains("checked"), "Select reused card");
    $("#select").click();
    check(!first.classList.contains("checked") && !first.querySelector(".tick"), "Clear reused selection");
    const added = {...drive.files[0], id: 8000, name: "new.jpg", added: Date.now() + 9999};
    loadDrive({...drive, files:[added,...structuredClone(drive.files)]});
    render();
    check(rows.children[1] === first && rows.firstElementChild.title === added.name,
      "Reuse after sorted insertion");
    order = "Name";
    render();
    check([...rows.children].every((el,i) => el.title === visible[i].name), "Correct sorted order");
    order = "Date added";
    go("Videos");
    go("Images");
    await until(() => img(1).naturalWidth > 0, "Restore cached thumbnail");
    check(img(1).src === url && requests.filter(r => r.id === 1).length === count,
      "No new request on warm revisit");
    await preview(visible[1]);
    await until(() => $(".filmstrip img[alt]")?.naturalWidth > 0, "Gallery strip loads");
    await until(() => !!photoView, "Original replaces temporary image");
    viewer.close();
    await wait(60);
    loadDrive({...structuredClone(drive), chat: -791});
    check(!thumbnails.peek(1) && !$("#files img[src]"), "Clear thumbnails on channel change");
    return passed;
  } finally {
    bridge.invoke = original;
    if (viewer.open) viewer.close();
    order = "Date added";
    loadDrive(structuredClone(desktopFixture));
    go("My Drive");
  }
}
