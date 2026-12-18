// The numbering plan is shipped locally. No lookup sends digits to a web service.
function phoneTools(lib) {
  const codes = lib.getCountries();
  function parse(raw, region) {
    const input = raw.trim().replace(/^00/, "+");
    if (!/^\+?[\d\s().-]+$/.test(input)) return;
    const parsed = lib.parsePhoneNumberFromString(input, {
      defaultCountry: region,
      extract: false,
    });
    if (
      parsed &&
      parsed.isPossible() &&
      /^\+[1-9]\d{3,14}$/.test(parsed.number)
    )
      return parsed;
  }
  function countries() {
    const names = new Intl.DisplayNames(["en"], { type: "region" });
    return codes
      .map((iso) => ({
        iso,
        name: names.of(iso),
        flag: String.fromCodePoint(
          ...Array.from(iso, (c) => c.charCodeAt(0) + 127397),
        ),
        prefix: "+" + lib.getCountryCallingCode(iso),
      }))
      .sort((a, b) => a.name.localeCompare(b.name, "en"));
  }
  return {
    parse,
    countries,
    prefix: (region) => "+" + lib.getCountryCallingCode(region),
  };
}
function deliveryName(type) {
  return (
    {
      authenticationCodeTypeTelegramMessage: "Telegram",
      authenticationCodeTypeSms: "SMS",
      authenticationCodeTypeSmsWord: "SMS",
      authenticationCodeTypeSmsPhrase: "SMS",
      authenticationCodeTypeCall: "phone call",
      authenticationCodeTypeFlashCall: "missed call",
      authenticationCodeTypeMissedCall: "missed call",
      authenticationCodeTypeFragment: "Fragment",
    }[type] || "another method"
  );
}
function codeInstructions({ delivery, length, ending }) {
  const target = ending ? " for the number ending in " + ending : "";
  const code = length ? length + "-digit code" : "login code";
  switch (delivery) {
    case "authenticationCodeTypeTelegramMessage":
      return [
        "Check Telegram",
        "Open the Telegram service chat on a device already signed in" +
          target +
          ". Enter the latest " +
          code +
          " here.",
      ];
    case "authenticationCodeTypeSms":
      return [
        "Check your SMS",
        "Check your text messages" + target + " and enter the " + code + ".",
      ];
    case "authenticationCodeTypeSmsWord":
    case "authenticationCodeTypeSmsPhrase":
      return [
        "Check your SMS",
        "Enter the word or phrase from the text message" + target + ".",
      ];
    case "authenticationCodeTypeCall":
      return [
        "Answer the call",
        "Listen for the " + code + " in the Telegram phone call" + target + ".",
      ];
    case "authenticationCodeTypeMissedCall":
      return [
        "Check missed calls",
        "Enter the last " +
          (length || "") +
          " digits of the incoming caller’s number.",
      ];
    case "authenticationCodeTypeFlashCall":
      return [
        "Check missed calls",
        "Enter the full phone number that called you.",
      ];
    case "authenticationCodeTypeFragment":
      return [
        "Check Fragment",
        "Open Fragment with the wallet that owns your Telegram number and enter the " +
          code +
          ".",
      ];
    case "authenticationCodeTypeFirebaseIos":
    case "authenticationCodeTypeFirebaseAndroid":
      return [
        "Use another method",
        "Telegram requires its official mobile app for this SMS method. Use QR sign-in or an available alternative below.",
      ];
    default:
      return [
        "Verify your number",
        "Enter the latest " + code + " sent by Telegram" + target + ".",
      ];
  }
}
if (typeof module !== "undefined")
  module.exports = { phoneTools, codeInstructions, deliveryName };
