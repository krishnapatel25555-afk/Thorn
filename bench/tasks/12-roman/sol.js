const NUMERALS = [
  [1000, "M"],
  [900, "CM"],
  [500, "D"],
  [400, "CD"],
  [100, "C"],
  [90, "XC"],
  [50, "L"],
  [40, "XL"],
  [10, "X"],
  [9, "IX"],
  [5, "V"],
  [4, "IV"],
  [1, "I"],
];

const toRoman = (n) => {
  let result = "";
  for (const [value, symbol] of NUMERALS) {
    result += symbol.repeat(Math.floor(n / value));
    n %= value;
  }
  return result;
};

const lines = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
console.log(lines.map((line) => toRoman(parseInt(line))).join("\n"));
