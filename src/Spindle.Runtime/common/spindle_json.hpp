#ifndef SPINDLE_JSON_HPP
#define SPINDLE_JSON_HPP

#include <stdint.h>

#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <string>
#include <string_view>
#include <utility>
#include <variant>
#include <vector>

namespace spindle::json {

class Value {
public:
    using Array = std::vector<Value>;
    using Object = std::vector<std::pair<std::string, Value>>;

    enum class Type { Null, Bool, Int, Double, String, Array, Object };

    Value() : data_(std::monostate{}) {}
    Value(std::nullptr_t) : data_(std::monostate{}) {}
    Value(bool v) : data_(v) {}
    Value(int v) : data_(static_cast<int64_t>(v)) {}
    Value(unsigned v) : data_(static_cast<int64_t>(v)) {}
    Value(long v) : data_(static_cast<int64_t>(v)) {}
    Value(unsigned long v) : data_(static_cast<int64_t>(v)) {}
    Value(long long v) : data_(static_cast<int64_t>(v)) {}
    Value(unsigned long long v) : data_(static_cast<int64_t>(v)) {}
    Value(double v) : data_(v) {}
    Value(const char* v) : data_(std::string(v != nullptr ? v : "")) {}
    Value(std::string v) : data_(std::move(v)) {}
    Value(Array v) : data_(std::move(v)) {}
    Value(Object v) : data_(std::move(v)) {}

    static Value MakeObject() { return Value(Object{}); }
    static Value MakeArray() { return Value(Array{}); }
    static Value MakeObject(std::initializer_list<std::pair<std::string, Value>> items) {
        Object obj;
        obj.reserve(items.size());
        for (const auto& item : items) {
            obj.emplace_back(item.first, item.second);
        }
        return Value(std::move(obj));
    }
    static Value MakeArray(std::initializer_list<Value> items) {
        Array arr(items.begin(), items.end());
        return Value(std::move(arr));
    }

    Type GetType() const {
        if (std::holds_alternative<std::monostate>(data_)) return Type::Null;
        if (std::holds_alternative<bool>(data_)) return Type::Bool;
        if (std::holds_alternative<int64_t>(data_)) return Type::Int;
        if (std::holds_alternative<double>(data_)) return Type::Double;
        if (std::holds_alternative<std::string>(data_)) return Type::String;
        if (std::holds_alternative<Array>(data_)) return Type::Array;
        return Type::Object;
    }

    bool IsNull() const { return GetType() == Type::Null; }
    bool IsBool() const { return GetType() == Type::Bool; }
    bool IsInt() const { return GetType() == Type::Int; }
    bool IsDouble() const { return GetType() == Type::Double; }
    bool IsNumber() const { return IsInt() || IsDouble(); }
    bool IsString() const { return GetType() == Type::String; }
    bool IsArray() const { return GetType() == Type::Array; }
    bool IsObject() const { return GetType() == Type::Object; }

    bool AsBool(bool fallback = false) const {
        if (auto* v = std::get_if<bool>(&data_)) return *v;
        if (auto* v = std::get_if<int64_t>(&data_)) return *v != 0;
        return fallback;
    }
    int64_t AsInt(int64_t fallback = 0) const {
        if (auto* v = std::get_if<int64_t>(&data_)) return *v;
        if (auto* v = std::get_if<double>(&data_)) return static_cast<int64_t>(*v);
        if (auto* v = std::get_if<bool>(&data_)) return *v ? 1 : 0;
        return fallback;
    }
    double AsDouble(double fallback = 0.0) const {
        if (auto* v = std::get_if<double>(&data_)) return *v;
        if (auto* v = std::get_if<int64_t>(&data_)) return static_cast<double>(*v);
        return fallback;
    }
    const std::string& AsString() const {
        static const std::string empty;
        if (auto* v = std::get_if<std::string>(&data_)) return *v;
        return empty;
    }
    const Array& AsArray() const {
        static const Array empty;
        if (auto* v = std::get_if<Array>(&data_)) return *v;
        return empty;
    }
    Array& AsArray() {
        if (!IsArray()) data_ = Array{};
        return std::get<Array>(data_);
    }
    const Object& AsObject() const {
        static const Object empty;
        if (auto* v = std::get_if<Object>(&data_)) return *v;
        return empty;
    }
    Object& AsObject() {
        if (!IsObject()) data_ = Object{};
        return std::get<Object>(data_);
    }

    const Value* Find(std::string_view key) const {
        if (!IsObject()) return nullptr;
        for (const auto& item : AsObject()) {
            if (item.first == key) return &item.second;
        }
        return nullptr;
    }
    Value* Find(std::string_view key) {
        if (!IsObject()) return nullptr;
        for (auto& item : AsObject()) {
            if (item.first == key) return &item.second;
        }
        return nullptr;
    }
    std::string GetString(std::string_view key, const std::string& fallback = std::string()) const {
        const Value* v = Find(key);
        return (v != nullptr && v->IsString()) ? v->AsString() : fallback;
    }
    int64_t GetInt(std::string_view key, int64_t fallback = 0) const {
        const Value* v = Find(key);
        return (v != nullptr && v->IsNumber()) ? v->AsInt(fallback) : fallback;
    }
    bool GetBool(std::string_view key, bool fallback = false) const {
        const Value* v = Find(key);
        return (v != nullptr && v->IsBool()) ? v->AsBool(fallback) : fallback;
    }

    Value& Set(std::string key, Value value) {
        if (!IsObject()) data_ = Object{};
        auto& obj = std::get<Object>(data_);
        for (auto& item : obj) {
            if (item.first == key) {
                item.second = std::move(value);
                return item.second;
            }
        }
        obj.emplace_back(std::move(key), std::move(value));
        return obj.back().second;
    }
    Value& Push(Value value) {
        if (!IsArray()) data_ = Array{};
        auto& arr = std::get<Array>(data_);
        arr.push_back(std::move(value));
        return arr.back();
    }

private:
    std::variant<std::monostate, bool, int64_t, double, std::string, Array, Object> data_;
};

namespace detail {

inline void AppendEscaped(std::string& out, const std::string& s) {
    out.push_back('"');
    for (unsigned char c : s) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\b': out += "\\b"; break;
            case '\f': out += "\\f"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default:
                if (c < 0x20) {
                    char buf[8];
                    std::snprintf(buf, sizeof(buf), "\\u%04x", c);
                    out += buf;
                } else {
                    out.push_back(static_cast<char>(c));
                }
                break;
        }
    }
    out.push_back('"');
}

inline void AppendIndent(std::string& out, int indent) {
    out.append(static_cast<size_t>(indent), ' ');
}

inline void DumpTo(const Value& value, std::string& out, int indent, int depth) {
    switch (value.GetType()) {
        case Value::Type::Null:
            out += "null";
            break;
        case Value::Type::Bool:
            out += value.AsBool() ? "true" : "false";
            break;
        case Value::Type::Int:
            out += std::to_string(value.AsInt());
            break;
        case Value::Type::Double: {
            char buf[64];
            double d = value.AsDouble();
            if (!std::isfinite(d)) {
                out += "null";
            } else {
                std::snprintf(buf, sizeof(buf), "%.17g", d);
                out += buf;
            }
            break;
        }
        case Value::Type::String:
            AppendEscaped(out, value.AsString());
            break;
        case Value::Type::Array: {
            const auto& arr = value.AsArray();
            if (arr.empty()) {
                out += "[]";
                break;
            }
            out += "[\n";
            for (size_t i = 0; i < arr.size(); ++i) {
                AppendIndent(out, (depth + 1) * indent);
                DumpTo(arr[i], out, indent, depth + 1);
                if (i + 1 < arr.size()) out.push_back(',');
                out.push_back('\n');
            }
            AppendIndent(out, depth * indent);
            out.push_back(']');
            break;
        }
        case Value::Type::Object: {
            const auto& obj = value.AsObject();
            if (obj.empty()) {
                out += "{}";
                break;
            }
            out += "{\n";
            for (size_t i = 0; i < obj.size(); ++i) {
                AppendIndent(out, (depth + 1) * indent);
                AppendEscaped(out, obj[i].first);
                out += ": ";
                DumpTo(obj[i].second, out, indent, depth + 1);
                if (i + 1 < obj.size()) out.push_back(',');
                out.push_back('\n');
            }
            AppendIndent(out, depth * indent);
            out.push_back('}');
            break;
        }
    }
}

inline bool IsHex(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

inline uint32_t ParseHex4(const char* p, bool& ok) {
    uint32_t value = 0;
    for (int i = 0; i < 4; ++i) {
        char c = p[i];
        uint32_t digit = 0;
        if (c >= '0' && c <= '9') digit = static_cast<uint32_t>(c - '0');
        else if (c >= 'a' && c <= 'f') digit = static_cast<uint32_t>(c - 'a' + 10);
        else if (c >= 'A' && c <= 'F') digit = static_cast<uint32_t>(c - 'A' + 10);
        else { ok = false; return 0; }
        value = (value << 4) | digit;
    }
    ok = true;
    return value;
}

inline void AppendUtf8(std::string& out, uint32_t cp) {
    if (cp <= 0x7F) {
        out.push_back(static_cast<char>(cp));
    } else if (cp <= 0x7FF) {
        out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else if (cp <= 0xFFFF) {
        out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    } else {
        out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
    }
}

class Parser {
public:
    explicit Parser(std::string_view text) : text_(text) {}

    bool Parse(Value& out, std::string& error) {
        SkipWhitespace();
        if (!ParseValue(out, 0)) {
            error = error_;
            return false;
        }
        SkipWhitespace();
        if (pos_ != text_.size()) {
            error_ = "unexpected trailing data at byte " + std::to_string(pos_);
            error = error_;
            return false;
        }
        return true;
    }

private:
    std::string_view text_;
    size_t pos_ = 0;
    std::string error_;

    void SkipWhitespace() {
        while (pos_ < text_.size()) {
            char c = text_[pos_];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') ++pos_;
            else break;
        }
    }

    bool Fail(const std::string& msg) {
        if (error_.empty()) error_ = msg + " at byte " + std::to_string(pos_);
        return false;
    }

    bool ParseValue(Value& out, int depth) {
        if (depth > 128) return Fail("nesting too deep");
        SkipWhitespace();
        if (pos_ >= text_.size()) return Fail("unexpected end of input");
        char c = text_[pos_];
        if (c == '{') return ParseObject(out, depth);
        if (c == '[') return ParseArray(out, depth);
        if (c == '"') {
            std::string s;
            if (!ParseString(s)) return false;
            out = Value(std::move(s));
            return true;
        }
        if (c == 't' && text_.substr(pos_, 4) == "true") { pos_ += 4; out = Value(true); return true; }
        if (c == 'f' && text_.substr(pos_, 5) == "false") { pos_ += 5; out = Value(false); return true; }
        if (c == 'n' && text_.substr(pos_, 4) == "null") { pos_ += 4; out = Value(nullptr); return true; }
        if (c == '-' || (c >= '0' && c <= '9')) return ParseNumber(out);
        return Fail("unexpected character");
    }

    bool ParseObject(Value& out, int depth) {
        ++pos_;  // {
        Value::Object obj;
        SkipWhitespace();
        if (pos_ < text_.size() && text_[pos_] == '}') {
            ++pos_;
            out = Value(std::move(obj));
            return true;
        }
        while (true) {
            SkipWhitespace();
            if (pos_ >= text_.size() || text_[pos_] != '"') return Fail("expected object key");
            std::string key;
            if (!ParseString(key)) return false;
            SkipWhitespace();
            if (pos_ >= text_.size() || text_[pos_] != ':') return Fail("expected ':'");
            ++pos_;
            Value value;
            if (!ParseValue(value, depth + 1)) return false;
            bool replaced = false;
            for (auto& item : obj) {
                if (item.first == key) { item.second = std::move(value); replaced = true; break; }
            }
            if (!replaced) obj.emplace_back(std::move(key), std::move(value));
            SkipWhitespace();
            if (pos_ >= text_.size()) return Fail("unterminated object");
            if (text_[pos_] == ',') { ++pos_; continue; }
            if (text_[pos_] == '}') { ++pos_; break; }
            return Fail("expected ',' or '}'");
        }
        out = Value(std::move(obj));
        return true;
    }

    bool ParseArray(Value& out, int depth) {
        ++pos_;  // [
        Value::Array arr;
        SkipWhitespace();
        if (pos_ < text_.size() && text_[pos_] == ']') {
            ++pos_;
            out = Value(std::move(arr));
            return true;
        }
        while (true) {
            Value value;
            if (!ParseValue(value, depth + 1)) return false;
            arr.push_back(std::move(value));
            SkipWhitespace();
            if (pos_ >= text_.size()) return Fail("unterminated array");
            if (text_[pos_] == ',') { ++pos_; continue; }
            if (text_[pos_] == ']') { ++pos_; break; }
            return Fail("expected ',' or ']'");
        }
        out = Value(std::move(arr));
        return true;
    }

    bool ParseString(std::string& out) {
        if (pos_ >= text_.size() || text_[pos_] != '"') return Fail("expected string");
        ++pos_;
        out.clear();
        while (pos_ < text_.size()) {
            unsigned char c = static_cast<unsigned char>(text_[pos_++]);
            if (c == '"') return true;
            if (c < 0x20) return Fail("control character in string");
            if (c != '\\') {
                out.push_back(static_cast<char>(c));
                continue;
            }
            if (pos_ >= text_.size()) return Fail("unterminated escape");
            char esc = text_[pos_++];
            switch (esc) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case '/': out.push_back('/'); break;
                case 'b': out.push_back('\b'); break;
                case 'f': out.push_back('\f'); break;
                case 'n': out.push_back('\n'); break;
                case 'r': out.push_back('\r'); break;
                case 't': out.push_back('\t'); break;
                case 'u': {
                    if (pos_ + 4 > text_.size()) return Fail("short unicode escape");
                    bool ok = false;
                    uint32_t cp = ParseHex4(text_.data() + pos_, ok);
                    if (!ok) return Fail("invalid unicode escape");
                    pos_ += 4;
                    if (cp >= 0xD800 && cp <= 0xDBFF) {
                        if (pos_ + 6 > text_.size() || text_[pos_] != '\\' || text_[pos_ + 1] != 'u') {
                            return Fail("missing low surrogate");
                        }
                        pos_ += 2;
                        bool ok2 = false;
                        uint32_t low = ParseHex4(text_.data() + pos_, ok2);
                        if (!ok2 || low < 0xDC00 || low > 0xDFFF) return Fail("invalid low surrogate");
                        pos_ += 4;
                        cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                    }
                    AppendUtf8(out, cp);
                    break;
                }
                default: return Fail("invalid escape");
            }
        }
        return Fail("unterminated string");
    }

    bool ParseNumber(Value& out) {
        size_t start = pos_;
        if (text_[pos_] == '-') ++pos_;
        if (pos_ >= text_.size()) return Fail("invalid number");
        if (text_[pos_] == '0') {
            ++pos_;
        } else if (text_[pos_] >= '1' && text_[pos_] <= '9') {
            while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
        } else {
            return Fail("invalid number");
        }
        bool is_float = false;
        if (pos_ < text_.size() && text_[pos_] == '.') {
            is_float = true;
            ++pos_;
            if (pos_ >= text_.size() || text_[pos_] < '0' || text_[pos_] > '9') return Fail("invalid fraction");
            while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
        }
        if (pos_ < text_.size() && (text_[pos_] == 'e' || text_[pos_] == 'E')) {
            is_float = true;
            ++pos_;
            if (pos_ < text_.size() && (text_[pos_] == '+' || text_[pos_] == '-')) ++pos_;
            if (pos_ >= text_.size() || text_[pos_] < '0' || text_[pos_] > '9') return Fail("invalid exponent");
            while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
        }
        std::string token(text_.substr(start, pos_ - start));
        if (is_float) {
            char* end = nullptr;
            double value = std::strtod(token.c_str(), &end);
            if (end == nullptr || *end != '\0') return Fail("invalid number");
            out = Value(value);
        } else {
            char* end = nullptr;
            errno = 0;
            long long value = std::strtoll(token.c_str(), &end, 10);
            if (errno != 0 || end == nullptr || *end != '\0') return Fail("integer out of range");
            out = Value(static_cast<int64_t>(value));
        }
        return true;
    }
};

}  // namespace detail

inline bool Parse(std::string_view text, Value& out, std::string& error) {
    detail::Parser parser(text);
    return parser.Parse(out, error);
}

inline std::string Dump(const Value& value, int indent = 0) {
    std::string out;
    detail::DumpTo(value, out, indent, 0);
    return out;
}

}  // namespace spindle::json

#endif  // SPINDLE_JSON_HPP
