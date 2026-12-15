/*
 * almanac_libc.c: the C functions Duktape needs on the device, where native apps have no C
 * library (crates/js/README.md). Our own code. Compiled for the device only; the simulator's
 * build uses the PC's C library. memcpy, memmove, memset and memcmp come from Rust's
 * compiler_builtins; the maths functions and the allocator from src/libc.rs.
 */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

extern void *almanac_js_alloc(size_t n);
extern void *almanac_js_realloc(void *p, size_t n);
extern void almanac_js_free(void *p);

void *malloc(size_t n) { return almanac_js_alloc(n); }
void *realloc(void *p, size_t n) { return almanac_js_realloc(p, n); }
void free(void *p) { almanac_js_free(p); }

size_t strlen(const char *s)
{
    const char *p = s;
    while (*p) {
        p++;
    }
    return (size_t)(p - s);
}

int strcmp(const char *a, const char *b)
{
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return (unsigned char)*a - (unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n)
{
    for (; n > 0; n--, a++, b++) {
        if (*a != *b || !*a) {
            return (unsigned char)*a - (unsigned char)*b;
        }
    }
    return 0;
}

/* ---- printf: flags - 0 + space, width and precision (or *), hh h l ll z, d i u x X o c s p %
 * (no floating point: Duktape formats its numbers itself). */

typedef struct {
    char *buf;
    size_t size, len;
} out_t;

static void put(out_t *o, char c)
{
    if (o->len + 1 < o->size) {
        o->buf[o->len] = c;
    }
    o->len++;
}

static void put_num(out_t *o, unsigned long long v, int base, int upper, int neg, int plus, int space,
                    int left, int zero, int width, int prec)
{
    char tmp[24];
    int n = 0;
    const char *digits = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    if (v == 0 && prec != 0) {
        tmp[n++] = '0';
    }
    while (v) {
        tmp[n++] = digits[v % (unsigned)base];
        v /= (unsigned)base;
    }
    char sign = neg ? '-' : plus ? '+' : space ? ' ' : 0;
    int digits_n = n > prec ? n : prec;
    int total = digits_n + (sign != 0);
    int pad = width > total ? width - total : 0;
    if (!left && !(zero && prec < 0)) {
        while (pad-- > 0) {
            put(o, ' ');
        }
    }
    if (sign) {
        put(o, sign);
    }
    if (!left && zero && prec < 0) {
        while (pad-- > 0) {
            put(o, '0');
        }
    }
    for (int i = n; i < digits_n; i++) {
        put(o, '0');
    }
    while (n > 0) {
        put(o, tmp[--n]);
    }
    if (left) {
        while (pad-- > 0) {
            put(o, ' ');
        }
    }
}

int vsnprintf(char *buf, size_t size, const char *fmt, va_list ap)
{
    out_t o = {buf, size, 0};
    for (const char *f = fmt; *f; f++) {
        if (*f != '%') {
            put(&o, *f);
            continue;
        }
        f++;
        int left = 0, zero = 0, plus = 0, space = 0;
        for (;; f++) {
            if (*f == '-') {
                left = 1;
            } else if (*f == '0') {
                zero = 1;
            } else if (*f == '+') {
                plus = 1;
            } else if (*f == ' ') {
                space = 1;
            } else if (*f != '#') {
                break;
            }
        }
        int width = 0, prec = -1;
        if (*f == '*') {
            width = va_arg(ap, int);
            if (width < 0) {
                left = 1;
                width = -width;
            }
            f++;
        } else {
            while (*f >= '0' && *f <= '9') {
                width = width * 10 + (*f++ - '0');
            }
        }
        if (*f == '.') {
            f++;
            prec = 0;
            if (*f == '*') {
                prec = va_arg(ap, int);
                f++;
            } else {
                while (*f >= '0' && *f <= '9') {
                    prec = prec * 10 + (*f++ - '0');
                }
            }
        }
        int lng = 0; /* 1 long, 2 long long, -1 size_t */
        while (*f == 'l' || *f == 'h' || *f == 'z' || *f == 'j' || *f == 't') {
            if (*f == 'l') {
                lng++;
            } else if (*f == 'z' || *f == 't') {
                lng = -1;
            } else if (*f == 'j') {
                lng = 2;
            }
            f++;
        }
        switch (*f) {
        case 'd':
        case 'i': {
            long long v = lng >= 2 ? va_arg(ap, long long) : lng == 1 ? va_arg(ap, long) : lng < 0 ? (long long)va_arg(ap, ptrdiff_t) : va_arg(ap, int);
            unsigned long long u = v < 0 ? 0ULL - (unsigned long long)v : (unsigned long long)v;
            put_num(&o, u, 10, 0, v < 0, plus, space, left, zero, width, prec);
            break;
        }
        case 'u':
        case 'x':
        case 'X':
        case 'o': {
            unsigned long long v = lng >= 2 ? va_arg(ap, unsigned long long) : lng == 1 ? va_arg(ap, unsigned long) : lng < 0 ? va_arg(ap, size_t) : va_arg(ap, unsigned);
            int base = *f == 'u' ? 10 : *f == 'o' ? 8 : 16;
            put_num(&o, v, base, *f == 'X', 0, 0, 0, left, zero, width, prec);
            break;
        }
        case 'p':
            put(&o, '0');
            put(&o, 'x');
            put_num(&o, (uintptr_t)va_arg(ap, void *), 16, 0, 0, 0, 0, left, zero, width, -1);
            break;
        case 'c': {
            int pad = width > 1 ? width - 1 : 0;
            while (!left && pad-- > 0) {
                put(&o, ' ');
            }
            put(&o, (char)va_arg(ap, int));
            while (left && pad-- > 0) {
                put(&o, ' ');
            }
            break;
        }
        case 's': {
            const char *s = va_arg(ap, const char *);
            if (!s) {
                s = "(null)";
            }
            int n = 0;
            while (s[n] && (prec < 0 || n < prec)) {
                n++;
            }
            int pad = width > n ? width - n : 0;
            while (!left && pad-- > 0) {
                put(&o, ' ');
            }
            for (int i = 0; i < n; i++) {
                put(&o, s[i]);
            }
            while (left && pad-- > 0) {
                put(&o, ' ');
            }
            break;
        }
        case '%':
            put(&o, '%');
            break;
        case 0:
            f--;
            break;
        default: /* not understood: shown as it is */
            put(&o, '%');
            put(&o, *f);
            break;
        }
    }
    if (size > 0) {
        buf[o.len < size ? o.len : size - 1] = 0;
    }
    return (int)o.len;
}

int snprintf(char *buf, size_t size, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, size, fmt, ap);
    va_end(ap);
    return n;
}

int sprintf(char *buf, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, (size_t)-1 / 2, fmt, ap);
    va_end(ap);
    return n;
}

/* ---- setjmp / longjmp for the Cortex-M33 with its FPU: r4-r11, sp and lr, then s16-s31
 * (the registers a call keeps), 26 words of newlib's 40. */

__attribute__((naked)) int setjmp(void *env)
{
    __asm__ volatile(
        "mov   r12, sp\n"
        "stmia r0!, {r4-r11, r12, lr}\n"
        "vstmia r0, {s16-s31}\n"
        "movs  r0, #0\n"
        "bx    lr\n");
}

__attribute__((naked, noreturn)) void longjmp(void *env, int val)
{
    __asm__ volatile(
        "ldmia r0!, {r4-r11, r12, lr}\n"
        "mov   sp, r12\n"
        "vldmia r0, {s16-s31}\n"
        "movs  r0, r1\n"
        "it    eq\n"
        "moveq r0, #1\n"
        "bx    lr\n");
}
