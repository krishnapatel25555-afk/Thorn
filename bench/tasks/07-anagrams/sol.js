const words = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const groups = new Map();
for (const word of words) {
  const key = [...word].sort().join("");
  if (!groups.has(key)) groups.set(key, []);
  groups.get(key).push(word);
}
const result = [...groups.values()]
  .filter((group) => group.length >= 2)
  .map((group) => group.sort())
  .sort((a, b) => (a[0] < b[0] ? -1 : 1))
  .map((group) => group.join(" "));
console.log(result.join("\n"));
