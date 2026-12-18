const test = require("node:test");
const assert = require("node:assert/strict");
const { phoneTools, codeInstructions, deliveryName } = require("../phone");
const tools = phoneTools(require("libphonenumber-js/min"));

test("Local, country-prefixed and pasted Indonesian numbers normalize once", () => {
  for (const number of [
    "0812 3456 7890",
    "812-3456-7890",
    "6281234567890",
    "+62 81234567890",
    "0062 81234567890",
  ])
    assert.equal(tools.parse(number, "ID")?.number, "+6281234567890");
});
test("International numbers can override country defaults, with valid trunk prefixes", () => {
  assert.equal(tools.parse("+44 20 7946 0000", "ID").country, "GB");
  assert.equal(tools.parse("020 7946 0000", "GB").number, "+442079460000");
  assert.equal(tools.parse("06 6982 0000", "IT").number, "+390669820000");
  assert.ok(tools.countries().length > 230);
  assert.equal(tools.prefix("ID"), "+62");
  for (const value of ["+62", "0812", "text", "1-234 abc", "++62123456", ""])
    assert.equal(tools.parse(value, "ID"), undefined);
});
test("Code guidance follows the delivery type returned by TDLib", () => {
  const headings = {
    Sms: "Check your SMS",
    TelegramMessage: "Check Telegram",
    Call: "Answer the call",
    MissedCall: "Check missed calls",
    Fragment: "Check Fragment",
  };
  for (const [type, heading] of Object.entries(headings)) {
    const delivery = "authenticationCodeType" + type;
    assert.equal(codeInstructions({ delivery, length: 5 })[0], heading);
    assert.notEqual(deliveryName(delivery), "another method");
  }
  assert.match(
    codeInstructions({
      delivery: "authenticationCodeTypeSms",
      ending: "1234",
      length: 5,
    })[1],
    /1234/,
  );
});
