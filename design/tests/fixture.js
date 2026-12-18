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
const setupFixture = new URLSearchParams(location.search).has("login");
let fixtureAuth = {
  state: setupFixture
    ? "authorizationStateWaitPhoneNumber"
    : "authorizationStateReady",
};
window.__TAURI__ = {
  event: { listen() {} },
  core: {
    async invoke(command, { op, p }) {
      if (command === "thumbnail")
        return (await fetch("assets/alps.jpg")).arrayBuffer();
      switch (op) {
        case "cancelThumbnail":
        case "diskUsage":
          return { previews: 2000000, telegram: 3000000 };
        case "cachedFiles":
          return [1, 2, 3];
        case "streamStats":
          return { bytes: 0 };
        case "warmPhotos":
        case "playback":
        case "shown":
          return null;
        case "myProfile":
          return { name: "Dewi Putri", photo: "assets/portrait.jpg" };
        case "auth":
          return fixtureAuth;
        case "phone":
          if (!/^\+[1-9]\d{4,14}$/.test(p.value))
            throw Error("PHONE_NUMBER_INVALID");
          fixtureAuth = {
            state: "authorizationStateWaitCode",
            delivery: "authenticationCodeTypeTelegramMessage",
            ending: p.value.slice(-4),
            length: 5,
            next: "authenticationCodeTypeSms",
            timeout: 3,
          };
          break;
        case "resend":
          fixtureAuth = {
            ...fixtureAuth,
            delivery: "authenticationCodeTypeSms",
            next: null,
            timeout: 0,
          };
          break;
        case "qr":
          fixtureAuth = {
            state: "authorizationStateWaitOtherDeviceConfirmation",
          };
          break;
        case "leaveQr":
          fixtureAuth = { state: "authorizationStateWaitPhoneNumber" };
          return fixtureAuth;
        case "code":
          if (p.value !== "demo") throw Error("PHONE_CODE_INVALID");
          fixtureAuth = { state: "authorizationStateReady" };
          break;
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
