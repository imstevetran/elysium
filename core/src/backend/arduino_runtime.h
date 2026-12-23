// The Elysium runtime for Arduino boards (`--target arduino`): ESP32,
// ESP8266, the Raspberry Pi Pico and other boards whose C++ has the
// standard library. The compiler writes a sketch that includes this file.
//
// Values, printing, numbers and errors follow the native runtime
// (core/elysium-rt/src/value.rs) so a program prints the same thing on a
// board as on a computer. `print` goes to Serial; `gpio` is the board's
// digitalWrite and friends; `wait` is delay().
//
// Built with ELYSIUM_HOST defined, the same sketch runs on a computer (the
// tests do this): the pins are simulated and written to stderr as the
// other targets write them with ELYSIUM_GPIO=sim.
#pragma once

#include <algorithm>
#include <cerrno>
#include <cstdlib>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#ifdef ELYSIUM_HOST
#include <chrono>
#include <iostream>
#include <thread>
#else
#include <Arduino.h>
#endif

// The sketch defines ELYSIUM_I2C when the program uses `i2c`.
#if defined(ELYSIUM_I2C) && !defined(ELYSIUM_HOST)
#include <Wire.h>
#endif

// The sketch defines ELYSIUM_SPI when the program uses `spi`.
#if defined(ELYSIUM_SPI) && !defined(ELYSIUM_HOST)
#include <SPI.h>
#endif

// The sketch defines ELYSIUM_NET when the program uses `wifi` or `http`.
#if defined(ELYSIUM_NET) && !defined(ELYSIUM_HOST)
#if defined(ARDUINO_ARCH_ESP32)
#include <HTTPClient.h>
#include <WiFi.h>
#include <WiFiClientSecure.h>
#else
#error "Wi-Fi and HTTP (the wifi and http modules) need an ESP32 board on --target arduino"
#endif
#endif

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif
#ifndef M_E
#define M_E 2.71828182845904523536
#endif

namespace ely {

// ---------- values ----------

enum class T : uint8_t { Nil, Bool, Int, Float, Str, List, Rec, Fun, Obj, Var, Res };

struct V;
using List = std::vector<V>;
using Rec = std::vector<std::pair<std::string, V>>;
using Fn = std::function<V(std::vector<V>&)>;
struct Obj;
struct Var;
struct Res;

struct V {
    T t = T::Nil;
    union {
        bool b;
        int64_t i;
        double f;
    };
    // A string, list, record or function: shared, as the other targets
    // share them (a list changed through one name is changed for all).
    std::shared_ptr<void> p;

    V() : i(0) {}
    static V boolean(bool x) { V v; v.t = T::Bool; v.b = x; return v; }
    static V integer(int64_t x) { V v; v.t = T::Int; v.i = x; return v; }
    static V number(double x) { V v; v.t = T::Float; v.f = x; return v; }
    static V str(std::string s) { V v; v.t = T::Str; v.p = std::make_shared<std::string>(std::move(s)); return v; }
    static V list(List l) { V v; v.t = T::List; v.p = std::make_shared<List>(std::move(l)); return v; }
    static V rec(Rec r) { V v; v.t = T::Rec; v.p = std::make_shared<Rec>(std::move(r)); return v; }
    static V fun(Fn f) { V v; v.t = T::Fun; v.p = std::make_shared<Fn>(std::move(f)); return v; }
    static V obj(const char* ty, Rec fields);
    static V var(const char* enum_name, const char* tag, std::vector<const char*> names, List values);
    static V res(bool ok, V value);

    const std::string& s() const { return *static_cast<std::string*>(p.get()); }
    List& l() const { return *static_cast<List*>(p.get()); }
    Rec& r() const { return *static_cast<Rec*>(p.get()); }
    Fn& fn() const { return *static_cast<Fn*>(p.get()); }
    Obj& o() const { return *static_cast<Obj*>(p.get()); }
    Var& var_() const { return *static_cast<Var*>(p.get()); }
    Res& res_() const { return *static_cast<Res*>(p.get()); }
    bool nil() const { return t == T::Nil; }
};

/// An instance of a class: its type and fields, in order.
struct Obj {
    const char* ty;
    Rec fields;
};
/// A value of an enum: `Circle(2.0)`, `Red`.
struct Var {
    const char* enum_name;
    const char* tag;
    std::vector<const char*> names;
    List values;
};
/// `ok(v)` / `err(e)`.
struct Res {
    bool ok;
    V value;
};

inline V V::obj(const char* ty, Rec fields) { V v; v.t = T::Obj; v.p = std::make_shared<Obj>(Obj{ty, std::move(fields)}); return v; }
inline V V::var(const char* enum_name, const char* tag, std::vector<const char*> names, List values) {
    V v; v.t = T::Var; v.p = std::make_shared<Var>(Var{enum_name, tag, std::move(names), std::move(values)}); return v;
}
inline V V::res(bool ok, V value) { V v; v.t = T::Res; v.p = std::make_shared<Res>(Res{ok, std::move(value)}); return v; }

inline V nil() { return V(); }
inline V b(bool x) { return V::boolean(x); }
inline V n(int64_t x) { return V::integer(x); }
inline V d(double x) { return V::number(x); }
inline V s(const char* x) { return V::str(x); }

// ---------- errors ----------

/// A bug found while running: the program stops (catch doesn't catch it).
struct Panic {
    std::string message;
};
/// An Elysium `throw`.
struct Thrown {
    V value;
};
/// `x?` on an err or nil: the enclosing function returns it.
struct Propagate {
    V value;
};

[[noreturn]] inline void panic(const std::string& m) { throw Panic{m}; }

// ---------- output ----------

inline void write_out(const std::string& text) {
#ifdef ELYSIUM_HOST
    std::cout << text << std::flush;
#else
    Serial.print(text.c_str());
#endif
}

inline void write_err(const std::string& text) {
#ifdef ELYSIUM_HOST
    std::cout << std::flush;
    std::cerr << text << std::flush;
#else
    Serial.print(text.c_str());
#endif
}

// ---------- showing values ----------

inline std::string json_quote(const std::string& t) {
    std::string out = "\"";
    for (unsigned char c : t) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            case '\b': out += "\\b"; break;
            case '\f': out += "\\f"; break;
            default:
                if (c < 0x20) {
                    char buf[8];
                    snprintf(buf, sizeof buf, "\\u%04x", c);
                    out += buf;
                } else {
                    out += static_cast<char>(c);
                }
        }
    }
    return out + "\"";
}

/// A decimal as the other targets show it: 2.0, 0.1, 1e+21, 1e-7.
inline std::string show_float(double f) {
    if (std::isnan(f)) return "NaN";
    if (std::isinf(f)) return f > 0 ? "Infinity" : "-Infinity";
    if (f == std::trunc(f) && std::fabs(f) < 1e21) {
        char buf[32];
        snprintf(buf, sizeof buf, "%.1f", f);
        return buf;
    }
    // The shortest digits that read back as the same number (to_chars
    // would do it, but older boards' compilers don't have it for decimals).
    char buf[64];
    for (int digits = 1; digits <= 17; digits++) {
        snprintf(buf, sizeof buf, "%.*e", digits - 1, f);
        if (strtod(buf, nullptr) == f) break;
    }
    std::string sci(buf);
    size_t e = sci.find('e');
    std::string mant = sci.substr(0, e);
    int exp = std::stoi(sci.substr(e + 1));
    bool neg = mant[0] == '-';
    if (neg) mant = mant.substr(1);
    std::string digits;
    for (char c : mant)
        if (c != '.') digits += c;
    if (std::fabs(f) >= 1e21 || std::fabs(f) < 1e-6) {
        std::string m = digits.substr(0, 1);
        if (digits.size() > 1) m += "." + digits.substr(1);
        return std::string(neg ? "-" : "") + m + "e" + (exp >= 0 ? "+" : "-") + std::to_string(std::abs(exp));
    }
    std::string out;
    if (exp < 0) {
        out = "0." + std::string(-exp - 1, '0') + digits;
    } else if (static_cast<size_t>(exp) + 1 >= digits.size()) {
        out = digits + std::string(exp + 1 - digits.size(), '0');
    } else {
        out = digits.substr(0, exp + 1) + "." + digits.substr(exp + 1);
    }
    return (neg ? "-" : "") + out;
}

inline std::string show_in(const V& v, bool nested);

inline std::string join_shown(const List& items) {
    std::string out;
    for (size_t k = 0; k < items.size(); k++) {
        if (k) out += ", ";
        out += show_in(items[k], true);
    }
    return out;
}

inline std::string show_in(const V& v, bool nested) {
    switch (v.t) {
        case T::Nil: return "nil";
        case T::Bool: return v.b ? "true" : "false";
        case T::Int: return std::to_string(v.i);
        case T::Float: return show_float(v.f);
        case T::Str: return nested ? json_quote(v.s()) : v.s();
        case T::List: return "[" + join_shown(v.l()) + "]";
        case T::Rec: {
            std::string out = "{";
            bool first = true;
            for (auto& kv : v.r()) {
                if (!first) out += ", ";
                first = false;
                out += json_quote(kv.first) + ": " + show_in(kv.second, true);
            }
            return out + "}";
        }
        case T::Fun: return "<function>";
        case T::Obj: {
            std::string out = std::string(v.o().ty) + "(";
            bool first = true;
            for (auto& kv : v.o().fields) {
                if (!first) out += ", ";
                first = false;
                out += kv.first + ": " + show_in(kv.second, true);
            }
            return out + ")";
        }
        case T::Var: return v.var_().values.empty() ? std::string(v.var_().tag) : std::string(v.var_().tag) + "(" + join_shown(v.var_().values) + ")";
        case T::Res: return std::string(v.res_().ok ? "ok(" : "err(") + show_in(v.res_().value, true) + ")";
    }
    return "";
}

inline std::string show(const V& v) { return show_in(v, false); }

inline std::string type_name(const V& v) {
    switch (v.t) {
        case T::Nil: return "Nil";
        case T::Bool: return "Bool";
        case T::Int: return "Int";
        case T::Float: return "Float";
        case T::Str: return "String";
        case T::List: return "Array";
        case T::Rec: return "Record";
        case T::Fun: return "Function";
        case T::Obj: return v.o().ty;
        case T::Var: return v.var_().enum_name;
        case T::Res: return "Result";
    }
    return "";
}

inline bool truthy(const V& v) {
    switch (v.t) {
        case T::Nil: return false;
        case T::Bool: return v.b;
        case T::Int: return v.i != 0;
        case T::Float: return v.f != 0.0 && !std::isnan(v.f);
        case T::Str: return !v.s().empty();
        default: return true;
    }
}

inline V print(std::vector<V> args) {
    std::string line;
    for (auto& a : args) line += show(a);
    write_out(line + "\n");
    return nil();
}

// ---------- numbers ----------

inline bool num_pair(const V& a, const V& c, double& x, double& y) {
    auto f = [](const V& v, double& out) {
        if (v.t == T::Int) { out = static_cast<double>(v.i); return true; }
        if (v.t == T::Float) { out = v.f; return true; }
        return false;
    };
    return f(a, x) && f(c, y);
}

inline V add(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) {
        int64_t r;
        if (__builtin_add_overflow(a.i, c.i, &r)) panic("whole number too big: " + show(a) + " + " + show(c));
        return n(r);
    }
    if (a.t == T::Str || c.t == T::Str) return V::str(show(a) + show(c));
    if (a.t == T::List && c.t == T::List) {
        List items = a.l();
        items.insert(items.end(), c.l().begin(), c.l().end());
        return V::list(std::move(items));
    }
    double x, y;
    if (num_pair(a, c, x, y)) return d(x + y);
    panic("can't add " + type_name(a) + " and " + type_name(c));
}

inline V sub(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) {
        int64_t r;
        if (__builtin_sub_overflow(a.i, c.i, &r)) panic("whole number too big: " + show(a) + " - " + show(c));
        return n(r);
    }
    double x, y;
    if (num_pair(a, c, x, y)) return d(x - y);
    panic("can't subtract " + type_name(c) + " from " + type_name(a));
}

inline V mul(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) {
        int64_t r;
        if (__builtin_mul_overflow(a.i, c.i, &r)) panic("whole number too big: " + show(a) + " * " + show(c));
        return n(r);
    }
    double x, y;
    if (num_pair(a, c, x, y)) return d(x * y);
    panic("can't multiply " + type_name(a) + " by " + type_name(c));
}

/// `/`: whole numbers divide to a whole number, like the other targets.
inline V div(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) {
        if (c.i == 0) panic("division by zero");
        if (c.i == -1) return n(-a.i);
        return n(a.i / c.i);
    }
    double x, y;
    if (num_pair(a, c, x, y)) return d(x / y);
    panic("can't divide " + type_name(a) + " by " + type_name(c));
}

inline V rem(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) {
        if (c.i == 0) panic("division by zero");
        if (c.i == -1) return n(0);
        return n(a.i % c.i);
    }
    double x, y;
    if (num_pair(a, c, x, y)) return d(std::fmod(x, y));
    panic("can't take " + type_name(a) + " % " + type_name(c));
}

inline V neg(const V& a) {
    if (a.t == T::Int) {
        if (a.i == INT64_MIN) panic("whole number too big: -" + show(a));
        return n(-a.i);
    }
    if (a.t == T::Float) return d(-a.f);
    panic("can't negate a " + type_name(a));
}

inline V not_(const V& a) { return b(!truthy(a)); }

inline int64_t whole(double x) {
    if (std::isfinite(x) && std::fabs(x) < 9.223372036854775e18) return static_cast<int64_t>(x);
    panic("can't make a whole number of " + show_float(x));
}

/// Values from Float functions are decimals even when whole.
inline V to_d(const V& v) { return v.t == T::Int ? d(static_cast<double>(v.i)) : v; }

inline int cmp(const V& a, const V& c) {
    if (a.t == T::Int && c.t == T::Int) return a.i < c.i ? -1 : a.i > c.i ? 1 : 0;
    double x, y;
    if (num_pair(a, c, x, y)) return x < y ? -1 : x > y ? 1 : 0;
    if (a.t == T::Str && c.t == T::Str) {
        int k = a.s().compare(c.s());
        return k < 0 ? -1 : k > 0 ? 1 : 0;
    }
    panic("can't compare " + type_name(a) + " with " + type_name(c));
}

inline bool has_nan(const V& a, const V& c) {
    return (a.t == T::Float && std::isnan(a.f)) || (c.t == T::Float && std::isnan(c.f));
}
inline V lt(const V& a, const V& c) { return b(!has_nan(a, c) && cmp(a, c) < 0); }
inline V gt(const V& a, const V& c) { return b(!has_nan(a, c) && cmp(a, c) > 0); }
inline V le(const V& a, const V& c) { return b(!has_nan(a, c) && cmp(a, c) <= 0); }
inline V ge(const V& a, const V& c) { return b(!has_nan(a, c) && cmp(a, c) >= 0); }

inline bool eq(const V& a, const V& c) {
    if (a.t == T::Nil && c.t == T::Nil) return true;
    if (a.t == T::Bool && c.t == T::Bool) return a.b == c.b;
    if (a.t == T::Int && c.t == T::Int) return a.i == c.i;
    if (a.t == T::Str && c.t == T::Str) return a.s() == c.s();
    if (a.t == T::List && c.t == T::List) {
        if (a.p == c.p) return true;
        auto &x = a.l(), &y = c.l();
        if (x.size() != y.size()) return false;
        for (size_t k = 0; k < x.size(); k++)
            if (!eq(x[k], y[k])) return false;
        return true;
    }
    if (a.t == T::Rec && c.t == T::Rec) {
        if (a.p == c.p) return true;
        auto &x = a.r(), &y = c.r();
        if (x.size() != y.size()) return false;
        for (auto& kv : x) {
            bool found = false;
            for (auto& kv2 : y)
                if (kv.first == kv2.first && eq(kv.second, kv2.second)) { found = true; break; }
            if (!found) return false;
        }
        return true;
    }
    if (a.t == T::Fun && c.t == T::Fun) return a.p == c.p;
    if (a.t == T::Var && c.t == T::Var) {
        auto &x = a.var_(), &y = c.var_();
        if (strcmp(x.tag, y.tag) != 0 || x.values.size() != y.values.size()) return false;
        for (size_t k = 0; k < x.values.size(); k++)
            if (!eq(x.values[k], y.values[k])) return false;
        return true;
    }
    if (a.t == T::Res && c.t == T::Res) return a.res_().ok == c.res_().ok && eq(a.res_().value, c.res_().value);
    if (a.t == T::Obj && c.t == T::Obj) {
        if (a.p == c.p) return true;
        auto &x = a.o(), &y = c.o();
        if (strcmp(x.ty, y.ty) != 0 || x.fields.size() != y.fields.size()) return false;
        for (size_t k = 0; k < x.fields.size(); k++)
            if (x.fields[k].first != y.fields[k].first || !eq(x.fields[k].second, y.fields[k].second)) return false;
        return true;
    }
    double x, y;
    if (num_pair(a, c, x, y)) return x == y;
    return false;
}
inline V eqv(const V& a, const V& c) { return b(eq(a, c)); }
inline V nev(const V& a, const V& c) { return b(!eq(a, c)); }

inline bool is_type(const V& v, const std::string& t) {
    if (t == "Int") return v.t == T::Int;
    if (t == "Float" || t == "Number") return v.t == T::Int || v.t == T::Float;
    if (t == "String") return v.t == T::Str;
    if (t == "Bool") return v.t == T::Bool;
    if (t == "Nil") return v.t == T::Nil;
    if (t == "Array") return v.t == T::List;
    if (t == "Function") return v.t == T::Fun;
    if (t == "Record" || t == "Object") return v.t == T::Rec || v.t == T::Obj;
    if (v.t == T::Var) return t == v.var_().enum_name || t == v.var_().tag;
    if (v.t == T::Obj) return t == v.o().ty;
    return false;
}

// ---------- text ----------
// Lengths and positions count as JavaScript does (UTF-16 units), so text
// with letters beyond ASCII has the same length on every target.

inline std::vector<uint32_t> code_points(const std::string& t) {
    std::vector<uint32_t> out;
    for (size_t k = 0; k < t.size();) {
        unsigned char c = t[k];
        uint32_t cp;
        int len;
        if (c < 0x80) { cp = c; len = 1; }
        else if ((c >> 5) == 6) { cp = c & 0x1f; len = 2; }
        else if ((c >> 4) == 14) { cp = c & 0x0f; len = 3; }
        else { cp = c & 0x07; len = 4; }
        for (int j = 1; j < len && k + j < t.size(); j++) cp = (cp << 6) | (t[k + j] & 0x3f);
        out.push_back(cp);
        k += len;
    }
    return out;
}

inline std::string from_points(const std::vector<uint32_t>& cps, size_t from, size_t to) {
    std::string out;
    for (size_t k = from; k < to && k < cps.size(); k++) {
        uint32_t c = cps[k];
        if (c < 0x80) out += static_cast<char>(c);
        else if (c < 0x800) { out += static_cast<char>(0xc0 | (c >> 6)); out += static_cast<char>(0x80 | (c & 0x3f)); }
        else if (c < 0x10000) { out += static_cast<char>(0xe0 | (c >> 12)); out += static_cast<char>(0x80 | ((c >> 6) & 0x3f)); out += static_cast<char>(0x80 | (c & 0x3f)); }
        else { out += static_cast<char>(0xf0 | (c >> 18)); out += static_cast<char>(0x80 | ((c >> 12) & 0x3f)); out += static_cast<char>(0x80 | ((c >> 6) & 0x3f)); out += static_cast<char>(0x80 | (c & 0x3f)); }
    }
    return out;
}

inline int64_t char_count(const std::string& t) {
    int64_t k = 0;
    for (uint32_t c : code_points(t)) k += c >= 0x10000 ? 2 : 1;
    return k;
}

// ---------- collections ----------

inline int64_t length(const V& x) {
    switch (x.t) {
        case T::Nil: panic("can't take the length of nil");
        case T::Str: return char_count(x.s());
        case T::List: return static_cast<int64_t>(x.l().size());
        case T::Rec: return static_cast<int64_t>(x.r().size());
        case T::Obj: return static_cast<int64_t>(x.o().fields.size());
        default: panic("a " + type_name(x) + " has no length");
    }
}

inline V at(const V& t, const V& i) {
    if (t.t == T::Nil) panic("can't read [" + show_in(i, true) + "] of nil");
    if (t.t == T::List || t.t == T::Str) {
        if (i.t != T::Int) panic("a position must be a whole number, not " + show_in(i, true));
        int64_t len = length(t);
        if (i.i < 0 || i.i >= len) {
            if (t.t == T::Str) panic("position " + std::to_string(i.i) + " is outside the text (it has " + std::to_string(len) + " characters)");
            panic("position " + std::to_string(i.i) + " is outside the list (it has " + std::to_string(len) + " items)");
        }
        if (t.t == T::List) return t.l()[i.i];
        auto cps = code_points(t.s());
        return V::str(from_points(cps, i.i, i.i + 1));
    }
    if (t.t == T::Rec) {
        std::string key = i.t == T::Str ? i.s() : show(i);
        for (auto& kv : t.r())
            if (kv.first == key) return kv.second;
        return nil();
    }
    if (t.t == T::Obj) {
        std::string key = show(i);
        for (auto& kv : t.o().fields)
            if (kv.first == key) return kv.second;
        return nil();
    }
    panic("can't read [" + show_in(i, true) + "] of a " + type_name(t));
}

// `seal x`: x can't be changed after.
inline std::vector<const void*>& sealed() {
    static std::vector<const void*> s;
    return s;
}
inline V seal(const V& v) {
    if (v.p && (v.t == T::List || v.t == T::Rec || v.t == T::Obj)) sealed().push_back(v.p.get());
    return v;
}
inline void check_not_sealed(const V& v) {
    if (!v.p) return;
    for (auto s : sealed())
        if (s == v.p.get()) panic("this value is sealed, so it can't be changed");
}

inline V set_field(const V& t, const std::string& f, const V& v);

inline V set_at(const V& t, const V& i, const V& v) {
    check_not_sealed(t);
    if (t.t == T::List) {
        int64_t len = static_cast<int64_t>(t.l().size());
        if (i.t != T::Int || i.i < 0 || i.i >= len) panic("position " + show(i) + " is outside the list (it has " + std::to_string(len) + " items)");
        t.l()[i.i] = v;
        return v;
    }
    if (t.t == T::Rec) return set_field(t, show(i), v);
    if (t.t == T::Nil) panic("can't set [" + show_in(i, true) + "] of nil");
    panic("can't set [" + show_in(i, true) + "] of a " + type_name(t));
}

// A class's methods, by "Type.name" ("Type.get:area" for a getter).
using Method = V (*)(V, std::vector<V>&);
inline std::map<std::string, Method>& methods() {
    static std::map<std::string, Method> m;
    return m;
}
inline void register_method(const char* ty, const char* name, Method m) { methods()[std::string(ty) + "." + name] = m; }
inline Method find_method(const char* ty, const std::string& name) {
    auto it = methods().find(std::string(ty) + "." + name);
    return it == methods().end() ? nullptr : it->second;
}

inline V get_field(const V& t, const std::string& f) {
    if (t.t == T::Rec) {
        for (auto& kv : t.r())
            if (kv.first == f) return kv.second;
        return nil();
    }
    if (t.t == T::Obj) {
        for (auto& kv : t.o().fields)
            if (kv.first == f) return kv.second;
        if (Method m = find_method(t.o().ty, "get:" + f)) {
            std::vector<V> none;
            return m(t, none);
        }
        panic("a " + type_name(t) + " has no `" + f + "`");
    }
    if (t.t == T::Var) {
        auto& x = t.var_();
        for (size_t k = 0; k < x.names.size(); k++)
            if (f == x.names[k]) return x.values[k];
        panic("a " + type_name(t) + " has no `" + f + "`");
    }
    if (t.t == T::Res && f == "value") return t.res_().ok ? t.res_().value : nil();
    if (t.t == T::Res && f == "error") return t.res_().ok ? nil() : t.res_().value;
    if ((t.t == T::Str || t.t == T::List) && f == "length") return n(length(t));
    if (t.t == T::Nil) panic("can't read `" + f + "` of nil");
    panic("a " + type_name(t) + " has no `" + f + "`");
}

inline V set_field(const V& t, const std::string& f, const V& v) {
    check_not_sealed(t);
    if (t.t == T::Rec) {
        for (auto& kv : t.r())
            if (kv.first == f) { kv.second = v; return v; }
        t.r().push_back({f, v});
        return v;
    }
    if (t.t == T::Obj) {
        for (auto& kv : t.o().fields)
            if (kv.first == f) { kv.second = v; return v; }
        if (Method m = find_method(t.o().ty, "set:" + f)) {
            std::vector<V> one{v};
            m(t, one);
            return v;
        }
        panic("a " + type_name(t) + " has no `" + f + "`");
    }
    if (t.t == T::Nil) panic("can't set `" + f + "` of nil");
    panic("can't set `" + f + "` of a " + type_name(t));
}

inline V range(const V& a, const V& c, bool inclusive) {
    if (a.t != T::Int || c.t != T::Int) panic("a range needs whole numbers, not " + type_name(a) + " and " + type_name(c));
    List out;
    int64_t end = inclusive ? c.i + 1 : c.i;
    for (int64_t k = a.i; k < end; k++) out.push_back(n(k));
    return V::list(std::move(out));
}

/// What `for x in v` walks over.
inline List iter(const V& x) {
    switch (x.t) {
        case T::Nil: panic("can't loop over nil");
        case T::List: return x.l();
        case T::Str: {
            List out;
            auto cps = code_points(x.s());
            for (size_t k = 0; k < cps.size(); k++) out.push_back(V::str(from_points(cps, k, k + 1)));
            return out;
        }
        case T::Rec: {
            List out;
            for (auto& kv : x.r()) out.push_back(V::str(kv.first));
            return out;
        }
        case T::Int: {
            List out;
            for (int64_t k = 0; k < x.i; k++) out.push_back(n(k));
            return out;
        }
        case T::Obj: {
            List out;
            for (auto& kv : x.o().fields) out.push_back(V::str(kv.first));
            return out;
        }
        default: panic("can't loop over a " + type_name(x));
    }
}

inline V call(const V& f, std::vector<V> args) {
    if (f.t != T::Fun) panic("a " + type_name(f) + " isn't a function");
    return f.fn()(args);
}

inline V arg(const std::vector<V>& a, size_t k) { return k < a.size() ? a[k] : nil(); }

// ---------- match, Result ----------

inline bool tag_is(const V& v, const char* tag) { return v.t == T::Var && strcmp(v.var_().tag, tag) == 0; }
inline V variant_field(const V& v, size_t k) { return v.t == T::Var && k < v.var_().values.size() ? v.var_().values[k] : nil(); }
inline bool is_ok(const V& v) { return v.t == T::Res && v.res_().ok; }
inline bool is_err(const V& v) { return v.t == T::Res && !v.res_().ok; }
inline V res_value(const V& v) { return v.t == T::Res ? v.res_().value : nil(); }
inline V ok(V v) { return V::res(true, std::move(v)); }
inline V err(V v) { return V::res(false, std::move(v)); }
[[noreturn]] inline void no_match(const V& v) { panic("no case matched " + show_in(v, true)); }

/// `x?`: an err or nil returns from the enclosing function.
inline V propagate(const V& r) {
    if (r.t == T::Nil) throw Propagate{nil()};
    if (r.t == T::Res) {
        if (!r.res_().ok) throw Propagate{r};
        return r.res_().value;
    }
    return r;
}

// ---------- conversions ----------

inline V to_int(const V& v) {
    switch (v.t) {
        case T::Int: return v;
        case T::Float: return n(whole(std::trunc(v.f)));
        case T::Bool: return n(v.b ? 1 : 0);
        case T::Str: {
            const std::string& t = v.s();
            if (t.empty()) return nil();
            char* end = nullptr;
            long long x = strtoll(t.c_str(), &end, 10);
            if (end && *end == '\0') return n(x);
            return nil();
        }
        default: return nil();
    }
}

inline V to_float(const V& v) {
    switch (v.t) {
        case T::Int: return d(static_cast<double>(v.i));
        case T::Float: return v;
        case T::Str: {
            const std::string& t = v.s();
            if (t.empty()) return nil();
            char* end = nullptr;
            double x = strtod(t.c_str(), &end);
            if (end && *end == '\0') return d(x);
            return nil();
        }
        default: return nil();
    }
}

inline double num(const V& v, const char* what) {
    if (v.t == T::Int) return static_cast<double>(v.i);
    if (v.t == T::Float) return v.f;
    panic(std::string(what) + " needs a number, not " + type_name(v));
}

// ---------- methods ----------

inline std::string lower(std::string t) {
    for (auto& c : t) c = static_cast<char>(tolower(static_cast<unsigned char>(c)));
    return t;
}
inline std::string upper(std::string t) {
    for (auto& c : t) c = static_cast<char>(toupper(static_cast<unsigned char>(c)));
    return t;
}
inline std::string trim(const std::string& t, bool start, bool end) {
    size_t a = 0, z = t.size();
    while (start && a < z && isspace(static_cast<unsigned char>(t[a]))) a++;
    while (end && z > a && isspace(static_cast<unsigned char>(t[z - 1]))) z--;
    return t.substr(a, z - a);
}

inline bool string_method(const V& o, const std::string& name, std::vector<V>& a, V& out) {
    const std::string& t = o.s();
    auto text = [&](size_t k) { return show(arg(a, k)); };
    if (name == "length") { out = n(char_count(t)); return true; }
    if (name == "isEmpty") { out = b(t.empty()); return true; }
    if (name == "toUpperCase" || name == "toUpper") { out = V::str(upper(t)); return true; }
    if (name == "toLowerCase" || name == "toLower") { out = V::str(lower(t)); return true; }
    if (name == "trim") { out = V::str(trim(t, true, true)); return true; }
    if (name == "trimStart") { out = V::str(trim(t, true, false)); return true; }
    if (name == "trimEnd") { out = V::str(trim(t, false, true)); return true; }
    if (name == "contains" || name == "includes") { out = b(t.find(text(0)) != std::string::npos); return true; }
    if (name == "startsWith") { auto p = text(0); out = b(t.compare(0, p.size(), p) == 0); return true; }
    if (name == "endsWith") { auto p = text(0); out = b(t.size() >= p.size() && t.compare(t.size() - p.size(), p.size(), p) == 0); return true; }
    if (name == "toInt") { out = to_int(o); return true; }
    if (name == "toFloat") { out = to_float(o); return true; }
    if (name == "toString") { out = o; return true; }
    if (name == "repeat") {
        std::string r;
        int64_t k = static_cast<int64_t>(num(arg(a, 0), "repeat"));
        for (int64_t j = 0; j < k; j++) r += t;
        out = V::str(r);
        return true;
    }
    if (name == "replaceAll" || name == "replace") {
        std::string from = text(0), to = text(1), r = t;
        if (from.empty()) { out = o; return true; }
        size_t pos = 0;
        while ((pos = r.find(from, pos)) != std::string::npos) {
            r.replace(pos, from.size(), to);
            pos += to.size();
            if (name == "replace") break;
        }
        out = V::str(r);
        return true;
    }
    if (name == "split") {
        std::string sep = text(0);
        List parts;
        if (sep.empty()) {
            auto cps = code_points(t);
            for (size_t k = 0; k < cps.size(); k++) parts.push_back(V::str(from_points(cps, k, k + 1)));
        } else {
            size_t start = 0, pos;
            while ((pos = t.find(sep, start)) != std::string::npos) {
                parts.push_back(V::str(t.substr(start, pos - start)));
                start = pos + sep.size();
            }
            parts.push_back(V::str(t.substr(start)));
        }
        out = V::list(std::move(parts));
        return true;
    }
    if (name == "charAt") {
        auto cps = code_points(t);
        int64_t k = static_cast<int64_t>(num(arg(a, 0), "charAt"));
        out = V::str(k >= 0 && k < static_cast<int64_t>(cps.size()) ? from_points(cps, k, k + 1) : "");
        return true;
    }
    if (name == "charCodeAt") {
        auto cps = code_points(t);
        int64_t k = static_cast<int64_t>(num(arg(a, 0), "charCodeAt"));
        out = k >= 0 && k < static_cast<int64_t>(cps.size()) ? n(cps[k]) : d(NAN);
        return true;
    }
    if (name == "concat") {
        std::string r = t;
        for (auto& x : a) r += show(x);
        out = V::str(r);
        return true;
    }
    if (name == "lastIndexOf") {
        auto pos = t.rfind(text(0));
        out = n(pos == std::string::npos ? -1 : char_count(t.substr(0, pos)));
        return true;
    }
    if (name == "indexOf") {
        auto pos = t.find(text(0));
        out = n(pos == std::string::npos ? -1 : char_count(t.substr(0, pos)));
        return true;
    }
    if (name == "substring" || name == "slice") {
        auto cps = code_points(t);
        int64_t len = static_cast<int64_t>(cps.size());
        int64_t from = a.size() > 0 ? static_cast<int64_t>(num(a[0], name.c_str())) : 0;
        int64_t to = a.size() > 1 && !a[1].nil() ? static_cast<int64_t>(num(a[1], name.c_str())) : len;
        if (name == "slice") {
            if (from < 0) from += len;
            if (to < 0) to += len;
        }
        from = std::max<int64_t>(0, std::min(from, len));
        to = std::max<int64_t>(0, std::min(to, len));
        if (name == "substring" && from > to) std::swap(from, to);
        out = V::str(from < to ? from_points(cps, from, to) : "");
        return true;
    }
    if (name == "padStart" || name == "padEnd") {
        int64_t width = static_cast<int64_t>(num(arg(a, 0), name.c_str()));
        std::string fill = a.size() > 1 ? text(1) : " ", r = t, pad;
        int64_t need = width - char_count(t);
        while (need > 0 && !fill.empty() && static_cast<int64_t>(pad.size()) < need) pad += fill;
        if (need > 0) pad = pad.substr(0, need);
        out = V::str(name == "padStart" ? pad + r : r + pad);
        return true;
    }
    return false;
}

inline bool list_method(const V& o, const std::string& name, std::vector<V>& a, V& out) {
    List& l = o.l();
    if (name == "length" || name == "count") { out = n(static_cast<int64_t>(l.size())); return true; }
    if (name == "isEmpty") { out = b(l.empty()); return true; }
    if (name == "push" || name == "append") {
        check_not_sealed(o);
        l.insert(l.end(), a.begin(), a.end());
        out = nil();
        return true;
    }
    if (name == "pop") {
        check_not_sealed(o);
        if (l.empty()) { out = nil(); return true; }
        out = l.back();
        l.pop_back();
        return true;
    }
    if (name == "first") { out = l.empty() ? nil() : l.front(); return true; }
    if (name == "last") { out = l.empty() ? nil() : l.back(); return true; }
    if (name == "contains" || name == "includes") {
        out = b(false);
        for (auto& x : l)
            if (eq(x, arg(a, 0))) { out = b(true); break; }
        return true;
    }
    if (name == "indexOf") {
        out = n(-1);
        for (size_t k = 0; k < l.size(); k++)
            if (eq(l[k], arg(a, 0))) { out = n(static_cast<int64_t>(k)); break; }
        return true;
    }
    if (name == "map") {
        List r;
        for (auto& x : l) r.push_back(call(arg(a, 0), {x}));
        out = V::list(std::move(r));
        return true;
    }
    if (name == "filter") {
        List r;
        for (auto& x : l)
            if (truthy(call(arg(a, 0), {x}))) r.push_back(x);
        out = V::list(std::move(r));
        return true;
    }
    if (name == "forEach") {
        List copy = l;
        for (auto& x : copy) call(arg(a, 0), {x});
        out = nil();
        return true;
    }
    if (name == "find") {
        out = nil();
        for (auto& x : l)
            if (truthy(call(arg(a, 0), {x}))) { out = x; break; }
        return true;
    }
    if (name == "any" || name == "all") {
        bool want = name == "any";
        out = b(!want);
        for (auto& x : l)
            if (truthy(call(arg(a, 0), {x})) == want) { out = b(want); break; }
        return true;
    }
    if (name == "reduce") {
        V acc = arg(a, 1);
        for (auto& x : l) acc = call(arg(a, 0), {acc, x});
        out = acc;
        return true;
    }
    if (name == "reversed" || name == "reverse") {
        List r(l.rbegin(), l.rend());
        if (name == "reverse") { check_not_sealed(o); l = r; out = o; }
        else out = V::list(std::move(r));
        return true;
    }
    if (name == "sorted" || name == "sort") {
        // Stable, as on the other targets; a function gives the order (below 0: first one first).
        List r = l;
        V by = arg(a, 0);
        std::stable_sort(r.begin(), r.end(), [&](const V& x, const V& y) {
            if (by.nil()) return truthy(lt(x, y));
            V c = call(by, {x, y});
            return c.t == T::Int ? c.i < 0 : c.t == T::Float && c.f < 0;
        });
        if (name == "sort") { check_not_sealed(o); l = r; out = o; }
        else out = V::list(std::move(r));
        return true;
    }
    if (name == "slice") {
        int64_t len = static_cast<int64_t>(l.size());
        int64_t from = a.size() > 0 && !a[0].nil() ? static_cast<int64_t>(num(a[0], "slice")) : 0;
        int64_t to = a.size() > 1 && !a[1].nil() ? static_cast<int64_t>(num(a[1], "slice")) : len;
        if (from < 0) from += len;
        if (to < 0) to += len;
        from = std::max<int64_t>(0, std::min(from, len));
        to = std::max<int64_t>(from, std::min(to, len));
        out = V::list(List(l.begin() + from, l.begin() + to));
        return true;
    }
    if (name == "concat") {
        List r = l;
        for (auto& x : a) {
            if (x.t == T::List) r.insert(r.end(), x.l().begin(), x.l().end());
            else r.push_back(x);
        }
        out = V::list(std::move(r));
        return true;
    }
    if (name == "insert") {
        check_not_sealed(o);
        int64_t k = static_cast<int64_t>(num(arg(a, 0), "insert"));
        k = std::max<int64_t>(0, std::min<int64_t>(k, static_cast<int64_t>(l.size())));
        l.insert(l.begin() + k, arg(a, 1));
        out = nil();
        return true;
    }
    if (name == "remove") {
        check_not_sealed(o);
        out = at(o, arg(a, 0));
        l.erase(l.begin() + static_cast<int64_t>(num(arg(a, 0), "remove")));
        return true;
    }
    if (name == "join") {
        std::string sep = a.empty() ? "," : show(a[0]), r;
        for (size_t k = 0; k < l.size(); k++) {
            if (k) r += sep;
            r += show(l[k]);
        }
        out = V::str(r);
        return true;
    }
    return false;
}

inline bool number_method(const V& o, const std::string& name, std::vector<V>& a, V& out) {
    if (o.t == T::Int && name == "toFloat") { out = d(static_cast<double>(o.i)); return true; }
    if (name == "abs") { out = o.t == T::Int ? (o.i == INT64_MIN ? (panic("whole number too big: abs of " + show(o)), nil()) : n(o.i < 0 ? -o.i : o.i)) : d(std::fabs(o.f)); return true; }
    if (o.t == T::Float && name == "toInt") { out = n(whole(std::trunc(o.f))); return true; }
    if (o.t == T::Float && name == "round") { out = n(whole(std::round(o.f))); return true; }
    if (o.t == T::Float && name == "floor") { out = n(whole(std::floor(o.f))); return true; }
    if (o.t == T::Float && name == "ceil") { out = n(whole(std::ceil(o.f))); return true; }
    if (o.t == T::Float && name == "isNaN") { out = b(std::isnan(o.f)); return true; }
    if (name == "min") { V c = arg(a, 0); out = truthy(lt(c, o)) ? c : o; return true; }
    if (name == "max") { V c = arg(a, 0); out = truthy(gt(c, o)) ? c : o; return true; }
    if (name == "toString") { out = V::str(show(o)); return true; }
    return false;
}

inline V call_method(const V& o, const std::string& name, std::vector<V> a) {
    V out;
    if (o.t == T::Str && string_method(o, name, a, out)) return out;
    if (o.t == T::Str) {
        for (const char* m : {"sha256", "md5", "hmac", "base64Encode", "base64Decode", "base64urlEncode", "base64urlDecode", "hexEncode", "hexDecode", "uuid", "pbkdf2", "search", "match"})
            if (name == m) panic("`string." + name + "` isn't available on --target arduino yet");
    }
    if (o.t == T::List && list_method(o, name, a, out)) return out;
    if ((o.t == T::Int || o.t == T::Float) && number_method(o, name, a, out)) return out;
    if (o.t == T::Nil) panic("can't call `" + name + "` on nil");
    if (o.t == T::Rec) {
        V f = get_field(o, name);
        if (f.t == T::Fun) return call(f, a);
    }
    if (o.t == T::Obj) {
        if (Method m = find_method(o.o().ty, name)) return m(o, a);
        for (auto& kv : o.o().fields)
            if (kv.first == name && kv.second.t == T::Fun) return call(kv.second, a);
    }
    if (name == "toString") return V::str(show(o));
    if (name == "length" || name == "count") return n(length(o));
    panic("a " + type_name(o) + " has no `" + name + "`");
}

// ---------- built-in functions ----------

inline V builtin(const std::string& name, std::vector<V> a) {
    V x = arg(a, 0);
    if (name == "print") return print(a);
    if (name == "len" || name == "length") return n(length(x));
    if (name == "str" || name == "toString") return V::str(show(x));
    if (name == "toInt" || name == "int" || name == "parseInt") return to_int(x);
    if (name == "toFloat" || name == "float" || name == "parseFloat") return to_float(x);
    if (name == "abs") { V out; std::vector<V> none; number_method(x, "abs", none, out); return out; }
    if (name == "sqrt") return d(std::sqrt(num(x, "sqrt")));
    if (name == "floor") return n(whole(std::floor(num(x, "floor"))));
    if (name == "ceil") return n(whole(std::ceil(num(x, "ceil"))));
    if (name == "round") return n(whole(std::round(num(x, "round"))));
    if (name == "min") return truthy(lt(arg(a, 1), x)) ? arg(a, 1) : x;
    if (name == "max") return truthy(gt(arg(a, 1), x)) ? arg(a, 1) : x;
    if (name == "typeOf" || name == "typeof") return V::str(type_name(x));
    if (name == "sum") {
        V acc = n(0);
        for (auto& v : iter(x)) acc = add(acc, v);
        return acc;
    }
    if (name == "assert") {
        if (!truthy(x)) panic(a.size() > 1 ? show(a[1]) : "assertion failed");
        return nil();
    }
    if (name == "panic") panic(show(x));
    panic("`" + name + "` isn't available on --target arduino yet");
}

// ---------- the board ----------

#ifdef ELYSIUM_HOST
inline std::chrono::steady_clock::time_point started() {
    static auto t = std::chrono::steady_clock::now();
    return t;
}
inline int64_t now_ms() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - started()).count();
}
inline void sleep_ms(int64_t ms) {
    if (ms > 0) std::this_thread::sleep_for(std::chrono::milliseconds(ms));
}
#else
inline int64_t now_ms() { return static_cast<int64_t>(millis()); }
inline void sleep_ms(int64_t ms) {
    if (ms > 0) delay(static_cast<unsigned long>(ms));
}
#endif

inline V wait(int64_t ms) {
    sleep_ms(ms);
    return nil();
}

inline int pin_of(const V& v) {
    if (v.t == T::Int && v.i >= 0) return static_cast<int>(v.i);
    if (v.t == T::Float && v.f >= 0 && v.f == std::trunc(v.f)) return static_cast<int>(v.f);
    panic("a pin is a number from 0 up, not " + show(v));
}

/// Pins set up so far: whether each is an output, and (on a computer) its level.
inline std::map<int, std::pair<bool, bool>>& pins() {
    static std::map<int, std::pair<bool, bool>> p;
    return p;
}

#ifdef ELYSIUM_HOST
inline void note(const std::string& line) { write_err("gpio: " + line + "\n"); }
#endif

inline V gpio(const std::string& name, std::vector<V> a) {
    int pin = pin_of(arg(a, 0));
    if (name == "output") {
        pins()[pin] = {true, false};
#ifdef ELYSIUM_HOST
        note("pin " + std::to_string(pin) + " output");
#else
        pinMode(pin, OUTPUT);
#endif
        return nil();
    }
    if (name == "input") {
        V given = arg(a, 1);
        std::string pull = given.nil() ? "none" : show(given);
        if (pull.empty()) pull = "none";
        if (pull != "up" && pull != "down" && pull != "none") panic("a pull is \"up\", \"down\" or \"none\", not \"" + pull + "\"");
        pins()[pin] = {false, pull == "up"};
#ifdef ELYSIUM_HOST
        note("pin " + std::to_string(pin) + " input" + (pull == "up" ? " (pull up)" : pull == "down" ? " (pull down)" : ""));
#else
#ifdef INPUT_PULLDOWN
        pinMode(pin, pull == "up" ? INPUT_PULLUP : pull == "down" ? INPUT_PULLDOWN : INPUT);
#else
        if (pull == "down") panic("this board's pins have no pull-down: wire a resistor to ground and use \"none\"");
        pinMode(pin, pull == "up" ? INPUT_PULLUP : INPUT);
#endif
#endif
        return nil();
    }
    if (name == "write") {
        auto it = pins().find(pin);
        if (it == pins().end() || !it->second.first) panic("pin " + std::to_string(pin) + " isn't an output: call gpio.output(" + std::to_string(pin) + ") first");
        V on = arg(a, 1);
        bool level = on.t == T::Bool ? on.b : on.t == T::Int ? on.i != 0 : on.t == T::Float ? on.f != 0.0 : false;
        it->second.second = level;
#ifdef ELYSIUM_HOST
        note("pin " + std::to_string(pin) + (level ? " on" : " off"));
#else
        digitalWrite(pin, level ? HIGH : LOW);
#endif
        return nil();
    }
    if (name == "read") {
        auto it = pins().find(pin);
        if (it == pins().end()) panic("pin " + std::to_string(pin) + " isn't set up: call gpio.input(" + std::to_string(pin) + ") first");
#ifdef ELYSIUM_HOST
        return b(it->second.second);
#else
        return b(digitalRead(pin) == HIGH);
#endif
    }
    if (name == "analogRead") {
#ifdef ELYSIUM_HOST
        return n(0);
#else
        return n(analogRead(pin));
#endif
    }
    if (name == "pwm") {
        V given = arg(a, 1);
        double duty = given.t == T::Int ? static_cast<double>(given.i) : given.t == T::Float ? given.f : 0.0;
        duty = duty < 0 ? 0 : duty > 1 ? 1 : duty;
#ifdef ELYSIUM_HOST
        note("pin " + std::to_string(pin) + " pwm " + std::to_string(static_cast<int64_t>(std::llround(duty * 100))) + "%");
#else
        analogWrite(pin, static_cast<int>(std::lround(duty * 255)));
#endif
        return nil();
    }
    panic("gpio." + name + " isn't available");
}

inline V math(const std::string& name, std::vector<V> a) {
    V x = arg(a, 0);
    if (name == "sqrt") return d(std::sqrt(num(x, "math.sqrt")));
    if (name == "pow") return d(std::pow(num(x, "math.pow"), num(arg(a, 1), "math.pow")));
    if (name == "abs") return builtin("abs", a);
    if (name == "floor") return n(whole(std::floor(num(x, "math.floor"))));
    if (name == "ceil") return n(whole(std::ceil(num(x, "math.ceil"))));
    if (name == "round") return n(whole(std::round(num(x, "math.round"))));
    if (name == "min") return builtin("min", a);
    if (name == "max") return builtin("max", a);
    if (name == "sin") return d(std::sin(num(x, "math.sin")));
    if (name == "cos") return d(std::cos(num(x, "math.cos")));
    if (name == "tan") return d(std::tan(num(x, "math.tan")));
    if (name == "asin") return d(std::asin(num(x, "math.asin")));
    if (name == "acos") return d(std::acos(num(x, "math.acos")));
    if (name == "atan") return d(std::atan(num(x, "math.atan")));
    if (name == "atan2") return d(std::atan2(num(x, "math.atan2"), num(arg(a, 1), "math.atan2")));
    if (name == "hypot") return d(std::hypot(num(x, "math.hypot"), num(arg(a, 1), "math.hypot")));
    if (name == "log") return d(std::log(num(x, "math.log")));
    if (name == "log2") return d(std::log2(num(x, "math.log2")));
    if (name == "log10") return d(std::log10(num(x, "math.log10")));
    if (name == "exp") return d(std::exp(num(x, "math.exp")));
    if (name == "random") return d(static_cast<double>(rand()) / (static_cast<double>(RAND_MAX) + 1.0));
    if (name == "square") return mul(x, x);
    panic("math." + name + " isn't available on --target arduino yet");
}

// ---------- json ----------

inline std::string json_stringify(const V& v) {
    switch (v.t) {
        case T::Nil: return "null";
        case T::Bool: return v.b ? "true" : "false";
        case T::Int: return std::to_string(v.i);
        case T::Float:
            if (!std::isfinite(v.f)) return "null";
            if (v.f == std::trunc(v.f) && std::fabs(v.f) < 1e21) return std::to_string(static_cast<int64_t>(v.f));
            return show_float(v.f);
        case T::Str: return json_quote(v.s());
        case T::List: {
            std::string out = "[";
            for (size_t k = 0; k < v.l().size(); k++) out += (k ? "," : "") + json_stringify(v.l()[k]);
            return out + "]";
        }
        case T::Rec:
        case T::Obj: {
            const Rec& fields = v.t == T::Rec ? v.r() : v.o().fields;
            std::string out = "{";
            bool first = true;
            for (auto& kv : fields) {
                out += (first ? "" : ",") + json_quote(kv.first) + ":" + json_stringify(kv.second);
                first = false;
            }
            return out + "}";
        }
        case T::Res:
            return v.res_().ok ? "{\"$result\":\"ok\",\"value\":" + json_stringify(v.res_().value) + "}"
                               : "{\"$result\":\"err\",\"error\":" + json_stringify(v.res_().value) + "}";
        case T::Var: return "{\"$enum\":" + json_quote(v.var_().enum_name) + ",\"$tag\":" + json_quote(v.var_().tag) + "}";
        default: return "null";
    }
}

struct JsonParser {
    const std::string& t;
    size_t i = 0;
    struct Bad {};

    void ws() {
        while (i < t.size() && (t[i] == ' ' || t[i] == '\n' || t[i] == '\r' || t[i] == '\t')) i++;
    }
    bool eat(const char* w) {
        size_t len = strlen(w);
        if (t.compare(i, len, w) == 0) { i += len; return true; }
        return false;
    }
    unsigned hex4() {
        if (i + 4 > t.size()) throw Bad{};
        unsigned code = 0;
        for (int k = 0; k < 4; k++) {
            char c = t[i++];
            code <<= 4;
            if (c >= '0' && c <= '9') code |= c - '0';
            else if (c >= 'a' && c <= 'f') code |= c - 'a' + 10;
            else if (c >= 'A' && c <= 'F') code |= c - 'A' + 10;
            else throw Bad{};
        }
        return code;
    }
    std::string str() {
        if (!eat("\"")) throw Bad{};
        std::string out;
        while (true) {
            if (i >= t.size()) throw Bad{};
            char c = t[i];
            if (c == '"') { i++; return out; }
            if (c != '\\') { out += c; i++; continue; }
            if (i + 1 >= t.size()) throw Bad{};
            char e = t[i + 1];
            i += 2;
            switch (e) {
                case '"': out += '"'; break;
                case '\\': out += '\\'; break;
                case '/': out += '/'; break;
                case 'b': out += '\b'; break;
                case 'f': out += '\f'; break;
                case 'n': out += '\n'; break;
                case 'r': out += '\r'; break;
                case 't': out += '\t'; break;
                case 'u': {
                    uint32_t code = hex4();
                    if (code >= 0xD800 && code < 0xDC00 && eat("\\u")) {
                        uint32_t low = hex4();
                        code = 0x10000 + ((code - 0xD800) << 10) + ((low - 0xDC00) & 0x3ff);
                    }
                    out += from_points({code}, 0, 1);
                    break;
                }
                default: throw Bad{};
            }
        }
    }
    V value() {
        ws();
        if (i >= t.size()) throw Bad{};
        char c = t[i];
        if (c == '{') {
            i++;
            Rec fields;
            ws();
            if (!eat("}")) {
                while (true) {
                    ws();
                    std::string k = str();
                    ws();
                    if (!eat(":")) throw Bad{};
                    V v = value();
                    bool found = false;
                    for (auto& kv : fields)
                        if (kv.first == k) { kv.second = v; found = true; }
                    if (!found) fields.push_back({k, v});
                    ws();
                    if (eat(",")) continue;
                    if (eat("}")) break;
                    throw Bad{};
                }
            }
            return V::rec(std::move(fields));
        }
        if (c == '[') {
            i++;
            List items;
            ws();
            if (!eat("]")) {
                while (true) {
                    items.push_back(value());
                    ws();
                    if (eat(",")) continue;
                    if (eat("]")) break;
                    throw Bad{};
                }
            }
            return V::list(std::move(items));
        }
        if (c == '"') return V::str(str());
        if (eat("true")) return b(true);
        if (eat("false")) return b(false);
        if (eat("null")) return nil();
        size_t start = i;
        while (i < t.size() && strchr("-+.eE0123456789", t[i])) i++;
        std::string num = t.substr(start, i - start);
        if (num.empty()) throw Bad{};
        char* end = nullptr;
        if (num.find_first_of(".eE") == std::string::npos) {
            errno = 0;
            long long x = strtoll(num.c_str(), &end, 10);
            if (*end == '\0' && errno == 0) return n(x);
        }
        double f = strtod(num.c_str(), &end);
        if (*end != '\0') throw Bad{};
        return d(f);
    }
};

inline V json_parse(const std::string& text) {
    JsonParser p{text};
    try {
        V v = p.value();
        p.ws();
        return p.i == text.size() ? v : nil();
    } catch (JsonParser::Bad&) {
        return nil();
    }
}

// ---------- i2c ----------

#ifdef ELYSIUM_I2C
inline std::string i2c_hex(int address) {
    char buf[8];
    snprintf(buf, sizeof buf, "0x%02x", address);
    return buf;
}

inline int i2c_address(const V& a) {
    if (a.t != T::Int || a.i < 0 || a.i > 0x7f) panic("an I2C address is a number from 0 to 127 (0x00 to 0x7f), not " + show(a));
    return static_cast<int>(a.i);
}

inline uint8_t i2c_byte(const V& b) {
    if (b.t != T::Int || b.i < 0 || b.i > 255) panic("a byte is a number from 0 to 255, not " + show(b));
    return static_cast<uint8_t>(b.i);
}

inline size_t i2c_count(const V& n) {
    if (n.t != T::Int || n.i < 0 || n.i > 4096) panic("how many bytes to read is a number from 0 up, not " + show(n));
    return static_cast<size_t>(n.i);
}

inline std::string i2c_shown(const std::vector<uint8_t>& bytes) {
    std::string out = "[";
    for (size_t k = 0; k < bytes.size(); k++) out += (k ? ", " : "") + std::to_string(bytes[k]);
    return out + "]";
}

/// Send `out` (if any), then read `n` bytes (if any): one transfer, as on Linux.
inline std::vector<uint8_t> i2c_transfer(int address, const std::vector<uint8_t>& out, size_t n) {
    std::vector<uint8_t> got(n, 0);
#ifndef ELYSIUM_HOST
    static bool started = false;
    if (!started) {
        Wire.begin();
        started = true;
    }
    if (!out.empty() || n == 0) {
        Wire.beginTransmission(address);
        for (uint8_t b : out) Wire.write(b);
        if (Wire.endTransmission(n == 0) != 0)
            panic("nothing answered at " + i2c_hex(address) + " on the I2C bus: check the wiring and the address");
    }
    if (n > 0) {
        size_t have = Wire.requestFrom(static_cast<uint8_t>(address), static_cast<size_t>(n));
        if (have < n) panic("nothing answered at " + i2c_hex(address) + " on the I2C bus: check the wiring and the address");
        for (size_t k = 0; k < n; k++) got[k] = static_cast<uint8_t>(Wire.read());
    }
#else
    (void)address;
    (void)out;
#endif
    return got;
}

inline V i2c_list(const std::vector<uint8_t>& bytes) {
    List out;
    for (uint8_t b : bytes) out.push_back(n(b));
    return V::list(std::move(out));
}

inline V i2c(const std::string& name, std::vector<V> a) {
    int address = i2c_address(arg(a, 0));
    auto note = [&](const std::string& line) {
#ifdef ELYSIUM_HOST
        write_err("i2c: " + i2c_hex(address) + " " + line + "\n");
#else
        (void)line;
#endif
    };
    if (name == "write") {
        std::vector<uint8_t> data;
        V given = arg(a, 1);
        if (given.t == T::List) {
            for (auto& b : given.l()) data.push_back(i2c_byte(b));
        } else if (given.t == T::Int) {
            data.push_back(i2c_byte(given));
        } else {
            panic("i2c.write sends a list of bytes, not " + show(given));
        }
        note("write " + i2c_shown(data));
        i2c_transfer(address, data, 0);
        return nil();
    }
    if (name == "read") {
        size_t count = i2c_count(arg(a, 1));
        note("read " + std::to_string(count));
        return i2c_list(i2c_transfer(address, {}, count));
    }
    if (name == "readRegister") {
        uint8_t reg = i2c_byte(arg(a, 1));
        size_t count = i2c_count(arg(a, 2));
        note("read " + std::to_string(count) + " from register " + std::to_string(reg));
        return i2c_list(i2c_transfer(address, {reg}, count));
    }
    panic("i2c." + name + " isn't available");
}
#endif

// ---------- bits ----------

inline V bits(const std::string& name, std::vector<V> a) {
    auto num = [&](size_t k) -> int64_t {
        const V& v = arg(a, k);
        if (v.t != T::Int) panic("bits." + name + " works on Ints, not " + (v.t == T::Nil ? std::string("nothing") : show(v)));
        return v.i;
    };
    auto places = [&](size_t k, int64_t high, const std::string& what) -> int {
        int64_t p = num(k);
        if (p < 0 || p > high) panic(what + " is from 0 to " + std::to_string(high) + ", not " + std::to_string(p));
        return static_cast<int>(p);
    };
    if (name == "and") return n(num(0) & num(1));
    if (name == "or") return n(num(0) | num(1));
    if (name == "xor") return n(num(0) ^ num(1));
    if (name == "not") return n(~num(0));
    if (name == "shiftLeft") return n(static_cast<int64_t>(static_cast<uint64_t>(num(0)) << places(1, 63, "a shift")));
    if (name == "shiftRight") return n(num(0) >> places(1, 63, "a shift"));
    if (name == "signed") {
        int w = places(1, 64, "a width in bits");
        if (w == 0) panic("a width in bits is from 1 to 64, not 0");
        int shift = 64 - w;
        return n(static_cast<int64_t>(static_cast<uint64_t>(num(0)) << shift) >> shift);
    }
    panic("bits." + name + " isn't available");
}

// ---------- spi ----------

#ifdef ELYSIUM_SPI
inline int64_t spi_int(const V& v, int64_t low, int64_t high, const std::string& what) {
    if (v.t != T::Int || v.i < low || v.i > high)
        panic(what + " is a number from " + std::to_string(low) + " to " + std::to_string(high) + ", not " + (v.t == T::Nil ? std::string("nothing") : show(v)));
    return v.i;
}

/// Select the chip (its CS pin, low), send each byte and keep the one that comes back.
inline V spi(const std::string& name, std::vector<V> a) {
    if (name != "transfer") panic("spi." + name + " isn't available");
    int chip = static_cast<int>(spi_int(arg(a, 0), 0, 63, "the chip select"));
    V given = arg(a, 1);
    if (given.t != T::List) panic("spi.transfer sends a list of bytes, not " + (given.t == T::Nil ? std::string("nothing") : show(given)));
    std::vector<uint8_t> data;
    for (auto& b : given.l()) {
        if (b.t != T::Int || b.i < 0 || b.i > 255) panic("a byte is a number from 0 to 255, not " + show(b));
        data.push_back(static_cast<uint8_t>(b.i));
    }
    uint32_t speed = arg(a, 2).t == T::Nil ? 1000000 : static_cast<uint32_t>(spi_int(arg(a, 2), 1000, 80000000, "the SPI speed in Hz"));
    int mode = arg(a, 3).t == T::Nil ? 0 : static_cast<int>(spi_int(arg(a, 3), 0, 3, "the SPI mode"));
    std::vector<uint8_t> got(data.size(), 0);
#ifdef ELYSIUM_HOST
    (void)speed;
    (void)mode;
    std::string shown = "[";
    for (size_t k = 0; k < data.size(); k++) shown += (k ? ", " : "") + std::to_string(data[k]);
    write_err("spi: chip " + std::to_string(chip) + " transfer " + shown + "]\n");
#else
    static bool started = false;
    if (!started) {
        SPI.begin();
        started = true;
    }
    static const uint8_t modes[] = {SPI_MODE0, SPI_MODE1, SPI_MODE2, SPI_MODE3};
    pinMode(chip, OUTPUT);
    SPI.beginTransaction(SPISettings(speed, MSBFIRST, modes[mode]));
    digitalWrite(chip, LOW);
    for (size_t k = 0; k < data.size(); k++) got[k] = SPI.transfer(data[k]);
    digitalWrite(chip, HIGH);
    SPI.endTransaction();
#endif
    List out;
    for (uint8_t b : got) out.push_back(n(b));
    return V::list(std::move(out));
}
#endif

// ---------- wifi, http ----------

#ifdef ELYSIUM_NET
/// Join a Wi-Fi network (an ESP32); a computer is on its own already.
inline V wifi(const std::string& name, std::vector<V> a) {
#ifdef ELYSIUM_HOST
    (void)a;
    if (name == "connect" || name == "connected") return b(true);
#else
    if (name == "connected") return b(WiFi.status() == WL_CONNECTED);
    if (name == "connect") {
        if (WiFi.status() == WL_CONNECTED) return b(true);
        WiFi.mode(WIFI_STA);
        std::string ssid = show(arg(a, 0)), password = arg(a, 1).nil() ? "" : show(arg(a, 1));
        WiFi.begin(ssid.c_str(), password.empty() ? nullptr : password.c_str());
        // Up to 20 seconds: a network that doesn't answer is a false, not a hang.
        for (int k = 0; k < 200 && WiFi.status() != WL_CONNECTED; k++) delay(100);
        return b(WiFi.status() == WL_CONNECTED);
    }
#endif
    panic("wifi." + name + " isn't available");
}

#ifdef ELYSIUM_HOST
inline std::string shell_quote(const std::string& t) {
    std::string out = "'";
    for (char c : t) {
        if (c == '\'') out += "'\\''";
        else out += c;
    }
    return out + "'";
}
#endif

/// A request: the reply's body, or nil (and a note why) when there's none.
inline V http_request(const std::string& method, const std::string& url, const V& body, const V& headers) {
    auto failed = [&](const std::string& why) {
        write_err("http " + method + " " + url + " failed: " + why + "\n");
        return nil();
    };
#ifdef ELYSIUM_HOST
    // As the native target does: with curl.
    std::string cmd = "curl -sS -X " + shell_quote(method) + " " + shell_quote(url);
    if (headers.t == T::Rec)
        for (auto& kv : headers.r()) cmd += " -H " + shell_quote(kv.first + ": " + show(kv.second));
    std::string file;
    if (!body.nil()) {
        char name[] = "/tmp/elysium-body-XXXXXX";
        int fd = mkstemp(name);
        if (fd < 0) return failed("couldn't write the body");
        std::string text = show(body);
        FILE* f = fdopen(fd, "w");
        fwrite(text.data(), 1, text.size(), f);
        fclose(f);
        file = name;
        cmd += " --data-binary @" + shell_quote(file);
    }
    cmd += " 2>&1";
    FILE* p = popen(cmd.c_str(), "r");
    if (!p) return failed("couldn't start curl");
    std::string out;
    char buf[4096];
    size_t got;
    while ((got = fread(buf, 1, sizeof buf, p)) > 0) out.append(buf, got);
    int status = pclose(p);
    if (!file.empty()) remove(file.c_str());
    if (status != 0) {
        while (!out.empty() && (out.back() == '\n' || out.back() == ' ')) out.pop_back();
        return failed(out);
    }
    return V::str(out);
#else
    if (WiFi.status() != WL_CONNECTED) return failed("not on a Wi-Fi network (call wifi.connect first)");
    HTTPClient client;
    // HTTPS is checked against the board's own list of certificate authorities.
    if (url.rfind("https://", 0) == 0) client.useBuiltinCACertBundle();
    if (!client.begin(String(url.c_str()))) return failed("not a URL it can reach");
    if (headers.t == T::Rec)
        for (auto& kv : headers.r()) client.addHeader(String(kv.first.c_str()), String(show(kv.second).c_str()));
    int code = body.nil() ? client.sendRequest(method.c_str()) : client.sendRequest(method.c_str(), String(show(body).c_str()));
    if (code <= 0) {
        std::string why = client.errorToString(code).c_str();
        client.end();
        return failed(why);
    }
    String reply = client.getString();
    client.end();
    return V::str(std::string(reply.c_str(), reply.length()));
#endif
}

inline V http(const std::string& name, std::vector<V> a) {
    if (name == "get") return http_request("GET", show(arg(a, 0)), nil(), arg(a, 1));
    if (name == "post") return http_request("POST", show(arg(a, 0)), arg(a, 1), arg(a, 2));
    if (name == "request") {
        std::string m = show(arg(a, 0));
        for (auto& c : m) c = static_cast<char>(toupper(static_cast<unsigned char>(c)));
        return http_request(m, show(arg(a, 1)), arg(a, 2), arg(a, 3));
    }
    panic("http." + name + " isn't available");
}

// ---------- mqtt (the same protocol as elysium-rt/src/mqtt.rs) ----------

#ifdef ELYSIUM_HOST
}  // namespace ely
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>
namespace ely {
#endif

struct MqttConn {
#ifdef ELYSIUM_HOST
    // A socket (fd for both ways), or for mqtts:// the pipes to and from an
    // `openssl s_client` that makes the TLS connection (pid).
    int fd = -1, wfd = -1;
    pid_t pid = -1;
    ~MqttConn() {
        if (wfd >= 0 && wfd != fd) close(wfd);
        if (fd >= 0) close(fd);
        if (pid > 0) {
            kill(pid, SIGTERM);
            waitpid(pid, nullptr, 0);
        }
    }
#else
    WiFiClient plain;
    WiFiClientSecure secure;
    bool tls = false;
    Client& io() { return tls ? static_cast<Client&>(secure) : static_cast<Client&>(plain); }
#endif
};

inline std::map<std::string, std::shared_ptr<MqttConn>>& mqtt_conns() {
    static std::map<std::string, std::shared_ptr<MqttConn>> conns;
    return conns;
}

struct MqttError {
    std::string why;
};

inline void mqtt_send(MqttConn& c, const std::string& bytes) {
#ifdef ELYSIUM_HOST
    size_t sent = 0;
    while (sent < bytes.size()) {
        ssize_t n = ::write(c.wfd, bytes.data() + sent, bytes.size() - sent);
        if (n <= 0) throw MqttError{c.pid > 0 ? "the TLS connection closed (is the broker's certificate trusted? ELYSIUM_CA_FILE names one)" : strerror(errno)};
        sent += static_cast<size_t>(n);
    }
#else
    if (!c.io().connected() || c.io().write(reinterpret_cast<const uint8_t*>(bytes.data()), bytes.size()) != bytes.size()) throw MqttError{"the connection dropped"};
#endif
}

/// The next byte, or -1 when `until` (now_ms) has passed.
inline int mqtt_byte(MqttConn& c, int64_t until) {
    for (;;) {
        int64_t left = until - now_ms();
        if (left <= 0) return -1;
#ifdef ELYSIUM_HOST
        struct pollfd p = {c.fd, POLLIN, 0};
        int r = poll(&p, 1, static_cast<int>(left));
        if (r == 0) return -1;
        if (r < 0) throw MqttError{strerror(errno)};
        unsigned char ch;
        ssize_t n = ::read(c.fd, &ch, 1);
        if (n <= 0) throw MqttError{c.pid > 0 ? "the TLS connection closed (is the broker's certificate trusted? ELYSIUM_CA_FILE names one)" : "the broker closed the connection"};
        return ch;
#else
        if (c.io().available() > 0) return c.io().read();
        if (!c.io().connected()) throw MqttError{"the broker closed the connection"};
        delay(5);
#endif
    }
}

inline std::string mqtt_str(const std::string& s) {
    std::string out;
    out += static_cast<char>((s.size() >> 8) & 0xff);
    out += static_cast<char>(s.size() & 0xff);
    return out + s;
}

inline std::string mqtt_packet(uint8_t first, const std::string& body) {
    std::string out(1, static_cast<char>(first));
    size_t n = body.size();
    do {
        uint8_t b = n % 128;
        n /= 128;
        if (n > 0) b |= 0x80;
        out += static_cast<char>(b);
    } while (n > 0);
    return out + body;
}

/// One packet (first byte, body), or false when the time's up.
inline bool mqtt_read(MqttConn& c, int64_t until, uint8_t& first, std::string& body) {
    int f = mqtt_byte(c, until);
    if (f < 0) return false;
    first = static_cast<uint8_t>(f);
    int64_t rest = now_ms() + 10000;
    size_t len = 0;
    for (int shift = 0; shift <= 21; shift += 7) {
        int b = mqtt_byte(c, rest);
        if (b < 0) throw MqttError{"the broker stopped mid-message"};
        len |= static_cast<size_t>(b & 0x7f) << shift;
        if (!(b & 0x80)) break;
    }
    body.clear();
    for (size_t k = 0; k < len; k++) {
        int b = mqtt_byte(c, rest);
        if (b < 0) throw MqttError{"the broker stopped mid-message"};
        body += static_cast<char>(b);
    }
    return true;
}

inline bool mqtt_matches(const std::string& filter, const std::string& topic) {
    size_t f = 0, t = 0;
    for (;;) {
        size_t fe = filter.find('/', f), te = topic.find('/', t);
        std::string a = filter.substr(f, fe == std::string::npos ? std::string::npos : fe - f);
        bool tend = t > topic.size();
        std::string b = tend ? "" : topic.substr(t, te == std::string::npos ? std::string::npos : te - t);
        if (a == "#") return true;
        if (tend) return false;
        if (a != "+" && a != b) return false;
        bool fdone = fe == std::string::npos, tdone = te == std::string::npos;
        if (fdone || tdone) return fdone && tdone;
        f = fe + 1;
        t = te + 1;
    }
}

struct MqttBroker {
    std::string host;
    int port = 1883;
    bool secure = false;
    bool login = false;
    std::string user, password;
};

inline MqttBroker mqtt_broker(std::string b) {
    MqttBroker out;
    if (b.rfind("mqtts://", 0) == 0) {
        out.secure = true;
        out.port = 8883;
        b = b.substr(8);
    } else if (b.rfind("mqtt://", 0) == 0) {
        b = b.substr(7);
    }
    while (!b.empty() && b.back() == '/') b.pop_back();
    size_t at = b.rfind('@');
    if (at != std::string::npos) {
        std::string l = b.substr(0, at);
        size_t c = l.find(':');
        out.login = true;
        out.user = l.substr(0, c);
        out.password = c == std::string::npos ? "" : l.substr(c + 1);
        b = b.substr(at + 1);
    }
    size_t colon = b.rfind(':');
    out.host = colon == std::string::npos ? b : b.substr(0, colon);
    if (colon != std::string::npos) out.port = atoi(b.c_str() + colon + 1);
    return out;
}

#ifdef ELYSIUM_HOST
/// mqtts:// on the computer: `openssl s_client` makes the TLS connection
/// and checks the broker's certificate (against ELYSIUM_CA, the one named
/// when the sketch was built, or else the computer's own), and the sketch
/// talks MQTT through its input and output. (Linking a TLS library into the
/// sketch would differ on every computer; the openssl command doesn't.)
inline void mqtt_tls(MqttConn& c, const MqttBroker& br) {
    signal(SIGPIPE, SIG_IGN);
    std::string ca;
#ifdef ELYSIUM_CA
    char path[] = "/tmp/elysium-ca-XXXXXX";
    int cafd = mkstemp(path);
    if (cafd < 0) throw MqttError{strerror(errno)};
    const char* pem = ELYSIUM_CA;
    if (::write(cafd, pem, strlen(pem)) < 0) throw MqttError{strerror(errno)};
    close(cafd);
    ca = path;
#endif
    int to[2], from[2];
    if (pipe(to) != 0 || pipe(from) != 0) throw MqttError{strerror(errno)};
    std::string at = br.host + ":" + std::to_string(br.port);
    pid_t pid = fork();
    if (pid < 0) throw MqttError{strerror(errno)};
    if (pid == 0) {
        dup2(to[0], 0);
        dup2(from[1], 1);
        int null = open("/dev/null", O_WRONLY);
        if (null >= 0) dup2(null, 2);
        close(to[1]);
        close(from[0]);
        std::vector<const char*> args = {"openssl", "s_client", "-quiet", "-no_ign_eof", "-verify_return_error", "-connect", at.c_str(), "-servername", br.host.c_str(), "-verify_hostname", br.host.c_str()};
        if (!ca.empty()) {
            args.push_back("-CAfile");
            args.push_back(ca.c_str());
        }
        args.push_back(nullptr);
        execvp("openssl", const_cast<char* const*>(args.data()));
        _exit(127);
    }
    close(to[0]);
    close(from[1]);
    c.pid = pid;
    c.wfd = to[1];
    c.fd = from[0];
    if (!ca.empty()) {
        // openssl has read it once the broker's first bytes come; it's gone
        // when the sketch ends either way.
        static std::vector<std::string> made;
        made.push_back(ca);
        static bool registered = false;
        if (!registered) {
            registered = true;
            atexit([] {
                for (auto& f : made) unlink(f.c_str());
            });
        }
    }
}
#endif

inline std::shared_ptr<MqttConn> mqtt_open(const MqttBroker& br) {
    auto c = std::make_shared<MqttConn>();
#ifdef ELYSIUM_HOST
    if (br.secure) {
        mqtt_tls(*c, br);
    } else {
    struct addrinfo hints = {}, *res = nullptr;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(br.host.c_str(), std::to_string(br.port).c_str(), &hints, &res) != 0 || !res) throw MqttError{"can't find " + br.host};
    c->fd = socket(res->ai_family, res->ai_socktype, res->ai_protocol);
    int ok = c->fd >= 0 ? ::connect(c->fd, res->ai_addr, res->ai_addrlen) : -1;
    freeaddrinfo(res);
    if (ok != 0) throw MqttError{strerror(errno)};
    c->wfd = c->fd;
    }
#else
    if (WiFi.status() != WL_CONNECTED) throw MqttError{"not connected to Wi-Fi (call wifi.connect first)"};
    c->tls = br.secure;
    if (br.secure) {
#ifdef ELYSIUM_CA
        // The broker's own certificate, from ELYSIUM_CA_FILE at build time.
        c->secure.setCACert(ELYSIUM_CA);
#else
        c->secure.useBuiltinCACertBundle();
#endif
        if (!c->secure.connect(br.host.c_str(), static_cast<uint16_t>(br.port))) throw MqttError{"can't connect, or the broker's certificate isn't trusted"};
    } else {
        if (!c->plain.connect(br.host.c_str(), static_cast<uint16_t>(br.port))) throw MqttError{"can't connect"};
        c->plain.setNoDelay(true);
    }
#endif
    char client[40];
    snprintf(client, sizeof client, "elysium-%lu", static_cast<unsigned long>(now_ms() % 1000000 + rand() % 1000));
    std::string body = mqtt_str("MQTT");
    body += static_cast<char>(4);
    body += static_cast<char>(0x02 | (br.login ? 0xC0 : 0));
    body += std::string(2, '\0');
    body += mqtt_str(client);
    if (br.login) body += mqtt_str(br.user) + mqtt_str(br.password);
    mqtt_send(*c, mqtt_packet(0x10, body));
    uint8_t first;
    std::string reply;
    if (!mqtt_read(*c, now_ms() + 10000, first, reply) || first != 0x20 || reply.size() < 2) throw MqttError{"the broker didn't answer"};
    if (reply[1] == 4 || reply[1] == 5) throw MqttError{"the broker refused the user and password"};
    if (reply[1] != 0) throw MqttError{"the broker refused the connection (code " + std::to_string(static_cast<int>(reply[1])) + ")"};
    return c;
}

/// Do `f` with the connection to `broker`, opening it (again) as needed.
template <typename F>
auto mqtt_with(const std::string& broker, F f) -> decltype(f(std::declval<MqttConn&>())) {
    MqttBroker br = mqtt_broker(broker);
    std::string key = br.host + ":" + std::to_string(br.port);
    for (int attempt = 0;; attempt++) {
        auto& conns = mqtt_conns();
        std::shared_ptr<MqttConn> c = conns.count(key) ? conns[key] : nullptr;
        conns.erase(key);
        try {
            if (!c) c = mqtt_open(br);
            auto out = f(*c);
            mqtt_conns()[key] = c;
            return out;
        } catch (MqttError&) {
            // A kept connection may have dropped: once more on a new one.
            if (attempt > 0) throw;
        }
    }
}

inline uint16_t& mqtt_next_id() {
    static uint16_t id = 1;
    return id;
}

inline std::string mqtt_id() {
    uint16_t id = mqtt_next_id();
    mqtt_next_id() = id == 0xffff ? 1 : id + 1;
    std::string out;
    out += static_cast<char>(id >> 8);
    out += static_cast<char>(id & 0xff);
    return out;
}

inline V mqtt(const std::string& name, std::vector<V> a) {
    std::string broker = show(arg(a, 0)), topic = show(arg(a, 1));
    if (name == "publish") {
        std::string message = show(arg(a, 2));
        bool retain = arg(a, 3).t == T::Bool && arg(a, 3).b;
        V q = arg(a, 4);
        int64_t qos = q.t == T::Int ? q.i : q.t == T::Float ? static_cast<int64_t>(q.f) : 0;
        if (qos < 0 || qos > 2) {
            write_err("mqtt publish to " + broker + " failed: QoS " + std::to_string(qos) + " isn't one (0, 1 or 2)\n");
            return b(false);
        }
        try {
            V sent = mqtt_with(broker, [&](MqttConn& c) {
                if (qos == 0) {
                    mqtt_send(c, mqtt_packet(0x30 | (retain ? 1 : 0), mqtt_str(topic) + message));
                    return b(true);
                }
                // QoS 1: wait for the PUBACK with the packet's number. QoS 2:
                // for its PUBREC, then send PUBREL and wait for the PUBCOMP.
                // Without an answer in 3 seconds, a packet is sent once more
                // (a PUBLISH, marked DUP).
                std::string id = mqtt_id();
                auto answered = [&](const std::string& p, const std::string& again, uint8_t reply) {
                    for (int n = 0; n < 2; n++) {
                        mqtt_send(c, n == 0 ? p : again);
                        int64_t until = now_ms() + 3000;
                        uint8_t first;
                        std::string body;
                        while (mqtt_read(c, until, first, body))
                            if ((first & 0xF0) == reply && body.size() >= 2 && body.substr(0, 2) == id) return true;
                    }
                    return false;
                };
                auto pub = [&](bool again) { return mqtt_packet(0x30 | (qos << 1) | (retain ? 1 : 0) | (again ? 8 : 0), mqtt_str(topic) + id + message); };
                if (qos == 1) return b(answered(pub(false), pub(true), 0x40));
                if (!answered(pub(false), pub(true), 0x50)) return b(false);
                std::string release = mqtt_packet(0x62, id);
                return b(answered(release, release, 0x70));
            });
            if (!sent.b) write_err("mqtt publish to " + broker + " failed: the broker didn't confirm the message (QoS " + std::to_string(qos) + ")\n");
            return sent;
        } catch (MqttError& e) {
            write_err("mqtt publish to " + broker + " failed: " + e.why + "\n");
            return b(false);
        }
    }
    if (name == "receive") {
        V w = arg(a, 2);
        int64_t wait = w.t == T::Int ? w.i : w.t == T::Float ? static_cast<int64_t>(w.f) : 5000;
        if (wait < 0) wait = 0;
        try {
            return mqtt_with(broker, [&](MqttConn& c) {
                mqtt_send(c, mqtt_packet(0x82, mqtt_id() + mqtt_str(topic) + std::string(1, '\0')));
                int64_t until = now_ms() + wait;
                V got = nil();
                uint8_t first;
                std::string body;
                while (mqtt_read(c, until, first, body)) {
                    if ((first & 0xF0) != 0x30 || body.size() < 2) continue;
                    size_t n = (static_cast<uint8_t>(body[0]) << 8) | static_cast<uint8_t>(body[1]);
                    std::string name_ = body.substr(2, n);
                    size_t skip = 2 + n + ((first & 0x06) ? 2 : 0);
                    if (mqtt_matches(topic, name_) && skip <= body.size()) {
                        got = V::str(body.substr(skip));
                        break;
                    }
                }
                mqtt_send(c, mqtt_packet(0xA2, mqtt_id() + mqtt_str(topic)));
                // Up to the UNSUBACK, so a message sent meanwhile isn't left for the next call.
                int64_t done = now_ms() + 5000;
                while (mqtt_read(c, done, first, body))
                    if (first == 0xB0) break;
                return got;
            });
        } catch (MqttError& e) {
            write_err("mqtt receive from " + broker + " failed: " + e.why + "\n");
            return nil();
        }
    }
    panic("mqtt." + name + " isn't available");
}
#endif

inline V module(const std::string& mod, const std::string& name, std::vector<V> a) {
    if (mod == "gpio") return gpio(name, std::move(a));
    if (mod == "bits") return bits(name, std::move(a));
#ifdef ELYSIUM_I2C
    if (mod == "i2c") return i2c(name, std::move(a));
#endif
#ifdef ELYSIUM_SPI
    if (mod == "spi") return spi(name, std::move(a));
#endif
#ifdef ELYSIUM_NET
    if (mod == "wifi") return wifi(name, std::move(a));
    if (mod == "http") return http(name, std::move(a));
    if (mod == "mqtt") return mqtt(name, std::move(a));
#endif
    if (mod == "math") return math(name, std::move(a));
    if (mod == "datetime" && (name == "nowMs" || name == "now")) return n(now_ms());
    if (mod == "string") {
        V o = arg(a, 0);
        std::vector<V> rest(a.size() > 1 ? a.begin() + 1 : a.end(), a.end());
        if (name == "toInt") return to_int(o);
        if (name == "toFloat") return to_float(o);
        if (o.t == T::Str) return call_method(o, name, rest);
    }
    if (mod == "console") {
        if (name == "log" || name == "print" || name == "info" || name == "debug") return print(a);
        std::string line;
        for (auto& x : a) line += show(x);
        if (name == "write") { write_out(line); return nil(); }
        if (name == "warn" || name == "error") { write_err(line + "\n"); return nil(); }
    }
    if (mod == "dict") {
        static std::map<std::string, std::vector<std::pair<V, V>>> dicts;
        static int64_t count = 0;
        if (name == "create") {
            std::string id = "dict_" + std::to_string(++count);
            dicts[id] = {};
            return V::str(id);
        }
        V h = arg(a, 0), k = arg(a, 1);
        if (name == "free") { dicts.erase(show(h)); return nil(); }
        auto it = dicts.find(show(h));
        if (it == dicts.end()) panic("no dict " + show_in(h, true) + " (it was freed or never created)");
        auto& d = it->second;
        if (name == "set") {
            for (auto& kv : d)
                if (eq(kv.first, k)) { kv.second = arg(a, 2); return nil(); }
            d.push_back({k, arg(a, 2)});
            return nil();
        }
        if (name == "get") {
            for (auto& kv : d)
                if (eq(kv.first, k)) return kv.second;
            return nil();
        }
        if (name == "has") {
            for (auto& kv : d)
                if (eq(kv.first, k)) return b(true);
            return b(false);
        }
        if (name == "delete") {
            for (size_t j = 0; j < d.size(); j++)
                if (eq(d[j].first, k)) { d.erase(d.begin() + j); return b(true); }
            return b(false);
        }
        if (name == "keys" || name == "values") {
            List out;
            for (auto& kv : d) out.push_back(name == "keys" ? kv.first : kv.second);
            return V::list(std::move(out));
        }
        if (name == "length") return n(static_cast<int64_t>(d.size()));
        if (name == "clear") { d.clear(); return nil(); }
    }
    if (mod == "env") {
        // A board has no environment: values a program sets, and on a
        // computer (--board host) its environment and `--` arguments.
        static std::map<std::string, std::string> own;
        std::string k = show(arg(a, 0));
        auto found = own.find(k);
        const char* outside = nullptr;
#ifdef ELYSIUM_HOST
        outside = getenv(k.c_str());
#endif
        if (name == "get") return found != own.end() ? V::str(found->second) : outside ? V::str(outside) : nil();
        if (name == "has") return b(found != own.end() || outside);
        if (name == "set") { own[k] = show(arg(a, 1)); return nil(); }
        if (name == "args") {
#ifdef ELYSIUM_HOST
            if (const char* given = getenv("ELYSIUM_ARGS")) {
                V l = json_parse(given);
                if (l.t == T::List) return l;
            }
#endif
            return V::list({});
        }
    }
    if (mod == "json") {
        if (name == "stringify") return V::str(json_stringify(arg(a, 0)));
        if (name == "parse") return json_parse(show(arg(a, 0)));
        if (name == "buildArray") return V::list(a);
        if (name == "free") return nil();
        if (name == "buildObject") {
            Rec fields;
            for (size_t k = 0; k + 1 < a.size(); k += 2) fields.push_back({show(a[k]), a[k + 1]});
            return V::rec(std::move(fields));
        }
        if (name == "get") {
            V o = arg(a, 0).t == T::Str ? json_parse(arg(a, 0).s()) : arg(a, 0);
            std::string path = show(arg(a, 1));
            size_t start = 0;
            while (true) {
                size_t dot = path.find('.', start);
                std::string key = path.substr(start, dot == std::string::npos ? std::string::npos : dot - start);
                if (o.t == T::Rec) {
                    V next;
                    bool found = false;
                    for (auto& kv : o.r())
                        if (kv.first == key) { next = kv.second; found = true; break; }
                    if (!found) return nil();
                    o = next;
                } else if (o.t == T::List) {
                    char* end = nullptr;
                    unsigned long k = strtoul(key.c_str(), &end, 10);
                    if (key.empty() || *end != '\0' || k >= o.l().size()) return nil();
                    o = o.l()[k];
                } else {
                    return nil();
                }
                if (dot == std::string::npos) return o;
                start = dot + 1;
            }
        }
    }
    panic(mod + "." + name + " isn't available on --target arduino yet");
}

inline V module_value(const std::string& mod, const std::string& name) {
    if (mod == "math" && (name == "pi" || name == "PI")) return d(M_PI);
    if (mod == "math" && (name == "e" || name == "E")) return d(M_E);
    panic(mod + "." + name + " isn't available on --target arduino yet");
}

inline std::string message_of(const V& v) {
    if (v.t == T::Rec) {
        V m = get_field(v, "message");
        if (!m.nil()) return show(m);
    }
    return show(v);
}

/// Run the program; an error stops it with its message, as on a computer.
inline void run(void (*init)(), V (*main_fn)()) {
    try {
        init();
        if (main_fn) main_fn();
    } catch (Panic& p) {
        write_err("error: " + p.message + "\n");
#ifdef ELYSIUM_HOST
        std::exit(1);
#endif
    } catch (Thrown& t) {
        write_err("Uncaught: " + message_of(t.value) + "\n");
#ifdef ELYSIUM_HOST
        std::exit(1);
#endif
    }
}

}  // namespace ely
