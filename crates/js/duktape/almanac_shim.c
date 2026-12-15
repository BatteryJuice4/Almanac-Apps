/*
 * almanac_shim.c: Duktape's API for src/ffi.rs with plain C types (duk_int_t's size differs
 * between the PC and the device, and much of the API is macros). Our own code.
 */
#include "duktape.h"

_Static_assert(sizeof(duk_ret_t) == sizeof(int), "natives return int");
_Static_assert(sizeof(duk_idx_t) <= sizeof(long), "indexes fit a long");

/* The allocator, the native functions' calls back: src/lib.rs. */
extern void *almanac_js_halloc(void *udata, size_t n);
extern void *almanac_js_hrealloc(void *udata, void *p, size_t n);
extern void almanac_js_hfree(void *udata, void *p);

typedef int (*ajs_fn)(duk_context *ctx);

void *ajs_new(void *udata)
{
    return duk_create_heap(almanac_js_halloc, almanac_js_hrealloc, almanac_js_hfree, udata, NULL);
}

void ajs_destroy(void *ctx) { duk_destroy_heap((duk_context *)ctx); }

/* Compiles and runs `src` as global code named `name`; 0 with the result on the stack, else 1
 * with the error there. */
int ajs_eval(void *ctx, const char *src, size_t len, const char *name)
{
    duk_context *c = (duk_context *)ctx;
    duk_push_string(c, name);
    if (duk_pcompile_lstring_filename(c, 0, src, len) != 0) {
        return 1;
    }
    return duk_pcall(c, 0) != DUK_EXEC_SUCCESS;
}

/* Calls the function under its `nargs` arguments; 0 with the result there, else 1 with the
 * error. */
int ajs_call(void *ctx, int nargs) { return duk_pcall((duk_context *)ctx, nargs) != DUK_EXEC_SUCCESS; }

const char *ajs_string(void *ctx, int idx, size_t *len)
{
    duk_size_t n = 0;
    const char *s = duk_safe_to_lstring((duk_context *)ctx, idx, &n);
    *len = n;
    return s;
}

int ajs_top(void *ctx) { return (int)duk_get_top((duk_context *)ctx); }
void ajs_set_top(void *ctx, int top) { duk_set_top((duk_context *)ctx, top); }
void ajs_pop(void *ctx, int n) { duk_pop_n((duk_context *)ctx, n); }
void ajs_dup(void *ctx, int idx) { duk_dup((duk_context *)ctx, idx); }
int ajs_type(void *ctx, int idx) { return (int)duk_get_type((duk_context *)ctx, idx); }
double ajs_number(void *ctx, int idx) { return (double)duk_to_number((duk_context *)ctx, idx); }
int ajs_truthy(void *ctx, int idx) { return duk_to_boolean((duk_context *)ctx, idx) ? 1 : 0; }

void ajs_push_string(void *ctx, const char *s, size_t len) { duk_push_lstring((duk_context *)ctx, s, len); }
void ajs_push_number(void *ctx, double v) { duk_push_number((duk_context *)ctx, v); }
void ajs_push_bool(void *ctx, int v) { duk_push_boolean((duk_context *)ctx, v); }
void ajs_push_null(void *ctx) { duk_push_null((duk_context *)ctx); }
void ajs_push_undefined(void *ctx) { duk_push_undefined((duk_context *)ctx); }
int ajs_push_object(void *ctx) { return (int)duk_push_object((duk_context *)ctx); }
int ajs_push_array(void *ctx) { return (int)duk_push_array((duk_context *)ctx); }
void ajs_push_global(void *ctx) { duk_push_global_object((duk_context *)ctx); }

/* The value on top into array `arr` at index `i` (popped). */
void ajs_put_index(void *ctx, int arr, unsigned i) { duk_put_prop_index((duk_context *)ctx, arr, i); }

/* The value on top into object `obj` as `key` (popped). */
void ajs_put_prop(void *ctx, int obj, const char *key) { duk_put_prop_string((duk_context *)ctx, obj, key); }

/* Pushes obj[key]; true if it was there. */
int ajs_get_prop(void *ctx, int obj, const char *key) { return duk_get_prop_string((duk_context *)ctx, obj, key) ? 1 : 0; }

/* A native function as `name` on the object at `obj`. */
void ajs_native(void *ctx, int obj, const char *name, ajs_fn f, int nargs)
{
    duk_context *c = (duk_context *)ctx;
    duk_push_c_function(c, (duk_c_function)f, nargs < 0 ? DUK_VARARGS : nargs);
    duk_put_prop_string(c, obj < 0 ? obj - 1 : obj, name);
}

/* Throws an Error with `msg` from a native function (does not return). */
int ajs_throw(void *ctx, const char *msg)
{
    duk_error((duk_context *)ctx, DUK_ERR_ERROR, "%s", msg);
    return 0;
}

void ajs_gc(void *ctx) { duk_gc((duk_context *)ctx, 0); }
