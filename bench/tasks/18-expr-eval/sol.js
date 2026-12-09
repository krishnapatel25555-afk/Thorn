const input = require("fs").readFileSync(0, "utf8");
const parse = (line) => {
  const tokens = line.match(/\d+|[-+*/()]/g);
  let pos = 0;

  const parseBinary = (ops, parseOperand) => {
    let node = parseOperand();
    while (ops.includes(tokens[pos])) {
      const op = tokens[pos++];
      node = { op, args: [node, parseOperand()] };
    }
    return node;
  };

  const parseUnary = () => {
    const token = tokens[pos++];
    if (token === "-") return { op: "neg", args: [parseUnary()] };
    if (token === "(") {
      const node = parseSum();
      pos++;
      return node;
    }
    return token;
  };

  const parseProduct = () => parseBinary("*/", parseUnary);
  const parseSum = () => parseBinary("+-", parseProduct);
  return parseSum();
};

const format = (node) => {
  if (typeof node === "string") return node;
  return `(${[node.op, ...node.args.map(format)].join(" ")})`;
};

const evaluate = (node) => {
  if (typeof node === "string") return BigInt(node);
  const [a, b] = node.args.map(evaluate);
  switch (node.op) {
    case "neg":
      return -a;
    case "+":
      return a + b;
    case "-":
      return a - b;
    case "*":
      return a * b;
    default:
      return a / b;
  }
};

const lines = input.split("\n").filter((line) => line.trim());
const result = lines.map((line) => {
  const tree = parse(line);
  try {
    return `${format(tree)} = ${evaluate(tree)}`;
  } catch {
    return `${format(tree)} = error`;
  }
});
console.log(result.join("\n"));
