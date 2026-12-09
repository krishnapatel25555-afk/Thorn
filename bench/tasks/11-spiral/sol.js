const input = require("fs").readFileSync(0, "utf8");
const tokens = input.split(/\s+/).filter(Boolean);
const rows = parseInt(tokens[0]);
const cols = parseInt(tokens[1]);
const cell = (r, c) => tokens[2 + r * cols + c];

const out = [];
let top = 0;
let bottom = rows - 1;
let left = 0;
let right = cols - 1;
while (top <= bottom && left <= right) {
  for (let c = left; c <= right; c++) out.push(cell(top, c));
  for (let r = top + 1; r <= bottom; r++) out.push(cell(r, right));
  if (top < bottom) {
    for (let c = right - 1; c >= left; c--) out.push(cell(bottom, c));
  }
  if (left < right) {
    for (let r = bottom - 1; r > top; r--) out.push(cell(r, left));
  }
  top++;
  bottom--;
  left++;
  right--;
}
console.log(out.join(" "));
