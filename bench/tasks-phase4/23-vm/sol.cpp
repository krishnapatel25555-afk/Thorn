#include <cstdint>
#include <iostream>
#include <iterator>
#include <sstream>
#include <string>
#include <unordered_map>
#include <vector>

enum Code { PUSH, POP, DUP, SWAP, OVER, ADD, SUB, MUL, DIV, MOD, LT, GT, EQ, LOAD, STORE, JMP, JZ, JNZ, CALL, RET, PRINT, HALT };

struct Op {
    Code code;
    int64_t arg;
};

static int64_t floor_div(int64_t a, int64_t b) {
    int64_t q = a / b;
    return (a % b != 0 && ((a < 0) != (b < 0))) ? q - 1 : q;
}

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    std::istringstream in(input);
    std::unordered_map<std::string, int64_t> labels;
    std::vector<std::pair<std::string, std::string>> lines;
    std::string line;
    while (std::getline(in, line)) {
        size_t a = line.find_first_not_of(" \t\r");
        if (a == std::string::npos) continue;
        size_t b = line.find_last_not_of(" \t\r");
        line = line.substr(a, b - a + 1);
        if (line[0] == '#') continue;
        if (line.back() == ':') {
            labels[line.substr(0, line.size() - 1)] = (int64_t)lines.size();
            continue;
        }
        size_t sp = line.find(' ');
        if (sp == std::string::npos) lines.emplace_back(line, "");
        else lines.emplace_back(line.substr(0, sp), line.substr(sp + 1));
    }
    static const std::unordered_map<std::string, Code> codes = {
        {"push", PUSH}, {"pop", POP}, {"dup", DUP}, {"swap", SWAP}, {"over", OVER}, {"add", ADD},
        {"sub", SUB}, {"mul", MUL}, {"div", DIV}, {"mod", MOD}, {"lt", LT}, {"gt", GT}, {"eq", EQ},
        {"load", LOAD}, {"store", STORE}, {"jmp", JMP}, {"jz", JZ}, {"jnz", JNZ}, {"call", CALL},
        {"ret", RET}, {"print", PRINT}, {"halt", HALT}};
    std::vector<Op> prog;
    prog.reserve(lines.size());
    for (auto &[op, a] : lines) {
        Code c = codes.at(op);
        int64_t arg = 0;
        if (c == PUSH) arg = std::stoll(a);
        else if (c == LOAD || c == STORE) arg = std::stoll(a.substr(1));
        else if (c == JMP || c == JZ || c == JNZ || c == CALL) arg = labels.at(a);
        prog.push_back({c, arg});
    }

    std::vector<int64_t> st;
    st.reserve(64);
    std::vector<int64_t> calls;
    int64_t regs[16] = {0};
    std::string out;
    size_t pc = 0, n = prog.size();
    uint64_t steps = 0;
    while (pc < n) {
        const Op op = prog[pc++];
        steps++;
        int64_t b;
        switch (op.code) {
        case PUSH: st.push_back(op.arg); break;
        case POP: st.pop_back(); break;
        case DUP: st.push_back(st.back()); break;
        case SWAP: std::swap(st[st.size() - 1], st[st.size() - 2]); break;
        case OVER: st.push_back(st[st.size() - 2]); break;
        case ADD: b = st.back(); st.pop_back(); st.back() += b; break;
        case SUB: b = st.back(); st.pop_back(); st.back() -= b; break;
        case MUL: b = st.back(); st.pop_back(); st.back() *= b; break;
        case DIV: b = st.back(); st.pop_back(); st.back() = floor_div(st.back(), b); break;
        case MOD: b = st.back(); st.pop_back(); st.back() = st.back() - floor_div(st.back(), b) * b; break;
        case LT: b = st.back(); st.pop_back(); st.back() = st.back() < b; break;
        case GT: b = st.back(); st.pop_back(); st.back() = st.back() > b; break;
        case EQ: b = st.back(); st.pop_back(); st.back() = st.back() == b; break;
        case LOAD: st.push_back(regs[op.arg]); break;
        case STORE: regs[op.arg] = st.back(); st.pop_back(); break;
        case JMP: pc = (size_t)op.arg; break;
        case JZ: b = st.back(); st.pop_back(); if (b == 0) pc = (size_t)op.arg; break;
        case JNZ: b = st.back(); st.pop_back(); if (b != 0) pc = (size_t)op.arg; break;
        case CALL: calls.push_back((int64_t)pc); pc = (size_t)op.arg; break;
        case RET: pc = (size_t)calls.back(); calls.pop_back(); break;
        case PRINT: out += std::to_string(st.back()); out += '\n'; st.pop_back(); break;
        case HALT: pc = n; break;
        }
    }
    out += "steps " + std::to_string(steps) + "\n";
    std::cout << out;
}
