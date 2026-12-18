// In-memory UI fixture for reviewing the desktop shell in a browser.
// The packaging script never copies this file into the macOS app.
const fixtureFiles = Array.from({ length: 10000 }, (_, id) => ({
  id: id + 1,
  name: "Photo " + id + ".jpg",
  path: "Album " + (id % 36),
  type: 0,
  added: Date.now() - id * 60000,
  size: 1240000,
  url: "assets/alps.jpg",
  thumb: "assets/alps.jpg",
}));
const desktopFixture = {
  chat: -555,
  files: fixtureFiles,
  folders: [],
  locked: 0,
  broken: 0,
};
window.__TAURI__ = {
  event: { listen() {} },
  core: {
    async invoke(_, { op, p }) {
      switch (op) {
        case "shown":
          return null;
        case "auth":
          return { state: "authorizationStateReady" };
        case "stats":
          return {
            version: "UI fixture",
            cache: 1000000,
            free: 50000000000,
            settings: { parallel: 2, gb: 5, days: 7 },
          };
        case "chats":
          return [{ id: -555, title: "Fixture · 10,000 files" }];
        case "edit":
          return { ...fixtureFiles[p.id - 1], fav: p.fv };
        case "index":
          if (p.chat !== -555) throw Error("Invalid fixture");
          return desktopFixture;
        case "scan":
        case "library":
          return desktopFixture;
        case "profiles":
        case "jobs":
          return [];
        case "check":
          return { current: "UI fixture", next: null };
        default:
          throw Error("Unsupported fixture operation " + op);
      }
    },
  },
};
