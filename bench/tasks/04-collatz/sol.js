const n = parseInt(require("fs").readFileSync(0, "utf8"));
const length = new Uint32Array(n);
length[1] = 1;
let best = 1;
let bestLength = 1;
for (let start = 2; start < n; start++) {
  let x = start;
  let steps = 0;
  while (x >= start) {
    x = x % 2 === 0 ? x / 2 : 3 * x + 1;
    steps++;
  }
  length[start] = steps + length[x];
  if (length[start] > bestLength) {
    best = start;
    bestLength = length[start];
  }
}
console.log(`${best} ${bestLength}`);
