const input = require("fs").readFileSync(0, "utf8");
const pairs = { ")": "(", "]": "[", "}": "{" };

const isBalanced = (line) => {
  const stack = [];
  for (const ch of line) {
    if ("([{".includes(ch)) stack.push(ch);
    else if (ch in pairs && stack.pop() !== pairs[ch]) return false;
  }
  return stack.length === 0;
};

const lines = input.replace(/\n$/, "").split("\n");
const result = lines.map((line) =>
  isBalanced(line) ? "balanced" : "unbalanced",
);
console.log(result.join("\n"));
