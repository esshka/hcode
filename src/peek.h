// The text of a C++ value, for `peek` and `eval`. It is in the code only while the tests run.
#pragma once
#pragma GCC system_header
#if __cplusplus < 201703L
#error "peek and eval need C++17 or later"
#endif
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <iterator>
#include <limits>
#include <sstream>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>

namespace hcode_peek {
struct Out {
    std::string text;
    int depth = 0;
    // `hcode` cuts a value much earlier.
    bool full() const { return text.size() > 2000 || depth > 6; }
};
template <class T> void show(Out& out, const T& v);

template <class T, class = void> struct Complete : std::false_type {};
template <class T> struct Complete<T, std::void_t<decltype(sizeof(T))>> : std::true_type {};
template <class T, class = void> struct Streams : std::false_type {};
template <class T>
struct Streams<T, std::void_t<decltype(std::declval<std::ostream&>() << std::declval<const T&>())>> : std::true_type {};
template <class T, class = void> struct Range : std::false_type {};
template <class T>
struct Range<T, std::void_t<decltype(std::begin(std::declval<const T&>()) != std::end(std::declval<const T&>()))>> : std::true_type {};
template <class T, class = void> struct Tuple : std::false_type {};
template <class T> struct Tuple<T, std::void_t<decltype(std::tuple_size<T>::value)>> : std::true_type {};
template <class T, class = void> struct Optional : std::false_type {};
template <class T>
struct Optional<T, std::void_t<decltype(std::declval<const T&>().has_value()), decltype(*std::declval<const T&>())>> : std::true_type {};
template <class T, class = void> struct Smart : std::false_type {};
template <class T>
struct Smart<T, std::void_t<typename T::element_type, decltype(std::declval<const T&>().get())>> : std::true_type {};

template <class T> std::string type_name() {
    std::string_view all = __PRETTY_FUNCTION__;
    const auto at = all.find("T = ");
    if (at == all.npos) return "value";
    all.remove_prefix(at + 4);
    return std::string(all.substr(0, all.find_first_of(";]")));
}

template <class T> void number(Out& out, T v) {
    // The shortest text that gives the same number.
    char text[64];
    for (int digits = 6; digits <= std::numeric_limits<T>::max_digits10; digits++) {
        std::snprintf(text, sizeof text, "%.*Lg", digits, static_cast<long double>(v));
        if (static_cast<T>(std::strtold(text, nullptr)) == v) break;
    }
    // `83886080`, and not `8.388608e+07`.
    if (std::strchr(text, 'e') && v == static_cast<T>(static_cast<long long>(v < 1e15 && v > -1e15 ? v : 0)))
        std::snprintf(text, sizeof text, "%.0Lf", static_cast<long double>(v));
    out.text += text;
}

inline void quoted(Out& out, std::string_view v, char mark) {
    out.text += mark;
    for (char c : v) {
        if (out.full()) break;
        if (c == '\n') out.text += "\\n";
        else if (c == mark || c == '\\') (out.text += '\\') += c;
        else out.text += c;
    }
    out.text += mark;
}

#if defined(__clang__) && __has_builtin(__builtin_dump_struct)
// `__builtin_dump_struct` calls it for each field, also a private one.
struct Fields {
    Out& out;
    void name(const char* n) const {
        if (out.text.back() != '{') out.text += ", ";
        (out.text += n) += ": ";
    }
    void operator()(const char* form) const {
        if (std::strchr(form, '{')) out.text += '{';
        if (std::strchr(form, '}')) out.text += '}';
    }
    void operator()(const char* form, const char*) const {
        if (std::strchr(form, '}')) out.text += '}';
    }
    void operator()(const char*, const char*, const char* base) const { name(base); }
    void operator()(const char*, const char*, const char*, const char* n) const { name(n); }
    template <class T>
    void operator()(const char* form, const char*, const char*, const char* n, const T& v) const {
        if (out.full()) return;
        name(n);
        if constexpr (std::is_pointer_v<T>)
            if constexpr (Complete<std::remove_pointer_t<T>>::value)
                if (std::strstr(form, "*%p")) return show(out, *v);
        show(out, v);
    }
    template <class T>
    void operator()(const char*, const char*, const char*, const char* n, std::size_t, const T& v) const {
        name(n), show(out, v);
    }
};
#endif

template <class T, std::size_t... I> void tuple(Out& out, const T& v, std::index_sequence<I...>) {
    using std::get;
    out.text += '(';
    ((out.text += I ? ", " : "", show(out, get<I>(v))), ...);
    out.text += ')';
}

template <class T> void show(Out& out, const T& v) {
    if (out.full()) return void(out.text += "..");
    out.depth++;
    if constexpr (std::is_function_v<T> || std::is_member_pointer_v<T>) out.text += '<' + type_name<T>() + '>';
    else if constexpr (std::is_same_v<T, bool>) out.text += v ? "true" : "false";
    else if constexpr (std::is_same_v<T, char>) quoted(out, {&v, 1}, '\'');
    else if constexpr (std::is_enum_v<T>) show(out, static_cast<std::underlying_type_t<T>>(v));
    else if constexpr (std::is_floating_point_v<T>) number(out, v);
    else if constexpr (std::is_integral_v<T> && sizeof(T) <= 8) out.text += std::to_string(v);
    else if constexpr (std::is_null_pointer_v<T>) out.text += "nullptr";
    else if constexpr (std::is_convertible_v<const T&, const char*>) {
        const char* text = v;
        if (text) quoted(out, text, '"');
        else out.text += "nullptr";
    } else if constexpr (std::is_convertible_v<const T&, std::string_view>) quoted(out, v, '"');
    else if constexpr (std::is_pointer_v<T>) {
        char text[32];
        std::snprintf(text, sizeof text, "%p", reinterpret_cast<const void*>(v));
        out.text += v ? text : "nullptr";
    } else if constexpr (Optional<T>::value) {
        if (v.has_value()) show(out, *v);
        else out.text += "nullopt";
    } else if constexpr (Smart<T>::value) {
        using E = typename T::element_type;
        if (!v.get()) out.text += "nullptr";
        else if constexpr (Complete<E>::value && !std::is_array_v<E>) show(out, *v.get());
        else show(out, static_cast<const void*>(v.get()));
    } else if constexpr (std::is_class_v<T> && Streams<T>::value) {
        std::ostringstream text;
        text << v;
        out.text += text.str();
    } else if constexpr (Range<T>::value) {
        out.text += '[';
        bool first = true;
        for (const auto& one : v) {
            if (!first) out.text += ", ";
            first = false;
            show(out, one);
            if (out.full()) break;
        }
        out.text += ']';
    } else if constexpr (Tuple<T>::value) tuple(out, v, std::make_index_sequence<std::tuple_size<T>::value>());
#if defined(__clang__) && __has_builtin(__builtin_dump_struct)
    else if constexpr (std::is_class_v<T>) __builtin_dump_struct(&v, Fields{out});
#endif
    else out.text += '<' + type_name<T>() + '>';
    out.depth--;
}

inline void write(int id, const std::string& text) {
    static std::atomic<int> count{0};
    constexpr int MAX = 10000;
    const char* path = std::getenv("HCODE_PEEK");
    const int n = path ? count++ : MAX + 1;
    if (n > MAX) return;
    const std::string row = std::to_string(id) + '\x1f' + (n == MAX ? "(no more values after 10000)" : text) + '\x1e';
    if (std::FILE* f = std::fopen(path, "ab")) std::fwrite(row.data(), 1, row.size(), f), std::fclose(f);
}

// `(At(1), (f(x)))` has the value of `f(x)`. For `void`, the comma of the language runs, and not
// the one below.
struct Row {
    int id;
    bool done = false;
    int thrown = std::uncaught_exceptions();
    explicit Row(int id) : id(id) {}
    Row(const Row&) = delete;
    ~Row() {
        if (!done && std::uncaught_exceptions() == thrown) write(id, "()");
    }
    template <class T> void take(const T& v) {
        Out out;
        done = true, show(out, v), write(id, out.text);
    }
};
struct At : Row {
    using Row::Row;
};
template <class T> T operator,(At&& at, T&& v) {
    at.take(v);
    return static_cast<T&&>(v);
}
// It only looks at the value, so the value does not need a copy or a move.
struct Show : Row {
    using Row::Row;
};
template <class T> void operator,(Show&& at, const T& v) { at.take(v); }

[[noreturn]] inline void end() {
    std::fflush(nullptr);
    std::_Exit(0);
}
}  // namespace hcode_peek
