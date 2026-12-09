const DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz";

const parse = (text, base) => {
  let value = 0n;
  for (const ch of text) {
    value = value * BigInt(base) + BigInt(DIGITS.indexOf(ch));
  }
  return value;
};

const format = (value, base) => {
  if (value === 0n) return "0";
  let text = "";
  for (; value > 0n; value /= BigInt(base)) {
    text = DIGITS[Number(value % BigInt(base))] + text;
  }
  return text;
};

const lines = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const result = lines.map((line) => {
  const [value, from, to] = line.split(" ");
  return format(parse(value, Number(from)), Number(to));
});
console.log(result.join("\n"));
