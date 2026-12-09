const input = require("fs").readFileSync(0, "utf8");
const [first, ...lines] = input.replace(/\n$/, "").split("\n");
const shift = ((parseInt(first) % 26) + 26) % 26;
const result = lines.map((line) =>
  line.replace(/[a-z]/gi, (ch) => {
    const base = ch < "a" ? 65 : 97;
    return String.fromCharCode(((ch.charCodeAt(0) - base + shift) % 26) + base);
  }),
);
console.log(result.join("\n"));
