#include <cctype>
#include <cstdint>
#include <iostream>
#include <memory>
#include <string>

namespace {

struct Node {
  char op;
  std::int64_t literal = 0;
  std::unique_ptr<Node> left;
  std::unique_ptr<Node> right;
};

using NodePtr = std::unique_ptr<Node>;

NodePtr makeNode(char op, NodePtr left, NodePtr right = nullptr) {
  auto node = std::make_unique<Node>();
  node->op = op;
  node->left = std::move(left);
  node->right = std::move(right);
  return node;
}

class Parser {
public:
  explicit Parser(const std::string &text) : text_(text) {}

  NodePtr parse() { return parseSum(); }

private:
  char peek() {
    while (pos_ < text_.size() && std::isspace(static_cast<unsigned char>(text_[pos_])))
      ++pos_;
    return pos_ < text_.size() ? text_[pos_] : '\0';
  }

  NodePtr parseSum() {
    NodePtr left = parseProduct();
    for (char c = peek(); c == '+' || c == '-'; c = peek()) {
      ++pos_;
      left = makeNode(c, std::move(left), parseProduct());
    }
    return left;
  }

  NodePtr parseProduct() {
    NodePtr left = parseUnary();
    for (char c = peek(); c == '*' || c == '/'; c = peek()) {
      ++pos_;
      left = makeNode(c, std::move(left), parseUnary());
    }
    return left;
  }

  NodePtr parseUnary() {
    char c = peek();
    if (c == '-') {
      ++pos_;
      return makeNode('n', parseUnary());
    }
    if (c == '(') {
      ++pos_;
      NodePtr inner = parseSum();
      peek();
      ++pos_;
      return inner;
    }
    auto node = std::make_unique<Node>();
    node->op = '#';
    while (pos_ < text_.size() && std::isdigit(static_cast<unsigned char>(text_[pos_])))
      node->literal = node->literal * 10 + (text_[pos_++] - '0');
    return node;
  }

  const std::string &text_;
  std::size_t pos_ = 0;
};

void print(const Node &node, std::string &out) {
  switch (node.op) {
  case '#':
    out += std::to_string(node.literal);
    return;
  case 'n':
    out += "(neg ";
    print(*node.left, out);
    out += ')';
    return;
  default:
    out += '(';
    out += node.op;
    out += ' ';
    print(*node.left, out);
    out += ' ';
    print(*node.right, out);
    out += ')';
  }
}

std::int64_t evaluate(const Node &node, bool &divisionByZero) {
  if (node.op == '#')
    return node.literal;
  std::int64_t a = evaluate(*node.left, divisionByZero);
  if (node.op == 'n')
    return -a;
  std::int64_t b = evaluate(*node.right, divisionByZero);
  switch (node.op) {
  case '+':
    return a + b;
  case '-':
    return a - b;
  case '*':
    return a * b;
  default:
    if (b == 0) {
      divisionByZero = true;
      return 0;
    }
    return a / b;
  }
}

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string line, out;
  while (std::getline(std::cin, line)) {
    NodePtr tree = Parser(line).parse();
    bool divisionByZero = false;
    std::int64_t value = evaluate(*tree, divisionByZero);
    print(*tree, out);
    out += " = ";
    out += divisionByZero ? "error" : std::to_string(value);
    out += '\n';
  }
  std::cout << out;
}
