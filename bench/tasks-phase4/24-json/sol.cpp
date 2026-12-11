#include <algorithm>
#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <iterator>
#include <string>
#include <unordered_map>
#include <vector>

struct Parser {
    const std::string &s;
    size_t i = 0;
    uint64_t counts[7] = {0}; // objects arrays strings numbers true false null
    int64_t sum = 0;
    std::unordered_map<std::string, uint64_t> keys;
    uint64_t strings = 0, longest = 0, longest_at = 0;

    explicit Parser(const std::string &text) : s(text) {}

    void ws() {
        while (i < s.size() && (s[i] == ' ' || s[i] == '\t' || s[i] == '\n' || s[i] == '\r')) i++;
    }

    static void utf8(std::string &out, uint32_t c) {
        if (c < 0x80) {
            out += (char)c;
        } else if (c < 0x800) {
            out += (char)(0xc0 | (c >> 6));
            out += (char)(0x80 | (c & 0x3f));
        } else {
            out += (char)(0xe0 | (c >> 12));
            out += (char)(0x80 | ((c >> 6) & 0x3f));
            out += (char)(0x80 | (c & 0x3f));
        }
    }

    // A string starting at the opening quote: its length in characters, decoded into *text if given.
    uint64_t string(std::string *text) {
        i++;
        uint64_t chars = 0;
        for (;;) {
            unsigned char c = (unsigned char)s[i];
            if (c == '"') {
                i++;
                return chars;
            }
            if (c == '\\') {
                char e = s[i + 1];
                i += 2;
                uint32_t ch;
                switch (e) {
                case 'b': ch = 8; break;
                case 'f': ch = 12; break;
                case 'n': ch = '\n'; break;
                case 'r': ch = '\r'; break;
                case 't': ch = '\t'; break;
                case 'u': ch = (uint32_t)std::strtoul(s.substr(i, 4).c_str(), nullptr, 16); i += 4; break;
                default: ch = (unsigned char)e;
                }
                if (text) utf8(*text, ch);
                chars++;
            } else {
                if (text) *text += (char)c;
                chars += (c & 0xc0) != 0x80;
                i++;
            }
        }
    }

    unsigned value() {
        ws();
        char c = s[i];
        if (c == '{' || c == '[') {
            bool obj = c == '{';
            counts[obj ? 0 : 1]++;
            i++;
            ws();
            if (s[i] == (obj ? '}' : ']')) {
                i++;
                return 1;
            }
            unsigned depth = 0;
            for (;;) {
                if (obj) {
                    ws();
                    std::string key;
                    string(&key);
                    keys[key]++;
                    ws();
                    i++; // ':'
                }
                depth = std::max(depth, value());
                ws();
                char d = s[i++];
                if (d == '}' || d == ']') return depth + 1;
            }
        }
        if (c == '"') {
            counts[2]++;
            strings++;
            uint64_t n = string(nullptr);
            if (n > longest) {
                longest = n;
                longest_at = strings;
            }
        } else if (c == 't') {
            counts[4]++;
            i += 4;
        } else if (c == 'f') {
            counts[5]++;
            i += 5;
        } else if (c == 'n') {
            counts[6]++;
            i += 4;
        } else {
            counts[3]++;
            char *end;
            sum += std::strtoll(s.c_str() + i, &end, 10);
            i = (size_t)(end - s.c_str());
        }
        return 0;
    }
};

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    Parser p(input);
    unsigned depth = p.value();
    static const char *names[] = {"objects", "arrays", "strings", "numbers", "true", "false", "null"};
    std::string out;
    for (int k = 0; k < 7; k++) out += std::string(names[k]) + " " + std::to_string(p.counts[k]) + "\n";
    out += "sum " + std::to_string(p.sum) + "\ndepth " + std::to_string(depth) + "\nkeys " + std::to_string(p.keys.size()) + "\n";
    std::vector<std::pair<std::string, uint64_t>> ks(p.keys.begin(), p.keys.end());
    std::sort(ks.begin(), ks.end(), [](const auto &a, const auto &b) {
        return a.second != b.second ? a.second > b.second : a.first < b.first;
    });
    for (size_t k = 0; k < ks.size() && k < 5; k++) out += ks[k].first + " " + std::to_string(ks[k].second) + "\n";
    out += "longest " + std::to_string(p.longest) + " " + std::to_string(p.longest_at) + "\n";
    std::cout << out;
}
