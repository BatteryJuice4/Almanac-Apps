//! JavaScript for the Almanac's Browser: Duktape 2.7 (MIT, `duktape/`, ES5.1 with some of
//! ES2015) and our own page model over webtext's tree (`prelude.js`, the natives below).
//!
//! An [`Engine`] owns a page's tree while its scripts can change it: [`Engine::run`] runs the
//! scripts in order (external ones from text the app fetched first), `document.write` text
//! put after its script, then `DOMContentLoaded` and `load`, then timers due at once. Taps on
//! elements with click handlers ([`Engine::actions`]) go to [`Engine::click`]; timers to
//! [`Engine::run_timers`]. Scripts get at most JS_HEAP_MAX bytes and RUN_MS of time each go.
//! Dialogs, the clock and navigation go through the app's [`Host`].
//!
//! Natives return Duktape's negative error codes instead of throwing, so no C error jump
//! crosses Rust code (except running out of memory inside a push, which only leaks).
#![no_std]

extern crate alloc;

#[cfg(target_os = "none")]
mod libc;

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::{c_char, c_int, c_void};

use webtext::css;
use webtext::dom::{Dom, Kind};
use webtext::url;

/// The most memory scripts get, all of a page's together.
pub const JS_HEAP_MAX: usize = 1024 * 1024;
/// The longest a script, handler or timer runs at a time.
pub const RUN_MS: u32 = 3000;
/// The most external scripts fetched for a page, and each one's size.
pub const SCRIPTS_MAX: usize = 12;
pub const SCRIPT_MAX: u32 = 256 * 1024;
/// Timers alive at once.
const TIMERS_MAX: usize = 64;
/// Errors kept for the page's report.
const ERRORS_MAX: usize = 8;

const PRELUDE: &str = include_str!("prelude.js");

mod ffi {
    use core::ffi::{c_char, c_int, c_void};
    pub type Native = extern "C" fn(*mut c_void) -> c_int;
    extern "C" {
        pub fn ajs_new(udata: *mut c_void) -> *mut c_void;
        pub fn ajs_destroy(ctx: *mut c_void);
        pub fn ajs_eval(ctx: *mut c_void, src: *const c_char, len: usize, name: *const c_char) -> c_int;
        pub fn ajs_call(ctx: *mut c_void, nargs: c_int) -> c_int;
        pub fn ajs_string(ctx: *mut c_void, idx: c_int, len: *mut usize) -> *const c_char;
        pub fn ajs_top(ctx: *mut c_void) -> c_int;
        pub fn ajs_set_top(ctx: *mut c_void, top: c_int);
        pub fn ajs_type(ctx: *mut c_void, idx: c_int) -> c_int;
        pub fn ajs_number(ctx: *mut c_void, idx: c_int) -> f64;
        pub fn ajs_truthy(ctx: *mut c_void, idx: c_int) -> c_int;
        pub fn ajs_push_string(ctx: *mut c_void, s: *const c_char, len: usize);
        pub fn ajs_push_number(ctx: *mut c_void, v: f64);
        pub fn ajs_push_bool(ctx: *mut c_void, v: c_int);
        pub fn ajs_push_null(ctx: *mut c_void);
        pub fn ajs_push_object(ctx: *mut c_void) -> c_int;
        pub fn ajs_push_array(ctx: *mut c_void) -> c_int;
        pub fn ajs_push_global(ctx: *mut c_void);
        pub fn ajs_put_index(ctx: *mut c_void, arr: c_int, i: u32);
        pub fn ajs_put_prop(ctx: *mut c_void, obj: c_int, key: *const c_char);
        pub fn ajs_get_prop(ctx: *mut c_void, obj: c_int, key: *const c_char) -> c_int;
        pub fn ajs_native(ctx: *mut c_void, obj: c_int, name: *const c_char, f: Native, nargs: c_int);
        pub fn ajs_gc(ctx: *mut c_void);
    }
}

// Duktape's types (duktape.h) and its error returns from natives.
const T_NONE: c_int = 0;
const T_UNDEFINED: c_int = 1;
const T_NULL: c_int = 2;
const RET_ERROR: c_int = -1;
const RET_SYNTAX: c_int = -5;
const RET_TYPE: c_int = -6;

/// What scripts need from the app.
pub trait Host {
    fn alert(&mut self, msg: &str);
    fn confirm(&mut self, msg: &str) -> bool;
    fn prompt(&mut self, msg: &str, default: &str) -> Option<String>;
    /// Milliseconds since 1970 (UTC).
    fn now_ms(&self) -> f64;
    /// A millisecond count that only goes up (for timers and time limits).
    fn ticks(&self) -> u32;
    /// The local time's offset from UTC, in seconds.
    fn tz_offset_s(&self) -> i32 {
        0
    }
}

struct Timer {
    id: u32,
    due: u32,
    every: Option<u32>,
}

/// The memory scripts have used, and their limit (the heap's udata).
struct Mem {
    used: usize,
    limit: usize,
}

/// A page's scripts and its tree.
pub struct Engine {
    ctx: *mut c_void,
    mem: *mut Mem,
    pub dom: Dom,
    url: String,
    clickable: BTreeSet<usize>,
    timers: Vec<Timer>,
    next_timer: u32,
    writes: String,
    current: Option<usize>,
    deadline: u32,
    /// An address a script asked to go to (`location.href = ...`).
    pub navigate: Option<String>,
    /// Back (-1) or Forward (1) a script asked for.
    pub history: i32,
    /// Script errors, the first ERRORS_MAX.
    pub errors: Vec<String>,
    changed: bool,
}

// The engine and host whose scripts are running: natives reach them through these (the app
// runs one thing at a time).
static mut CUR: *mut Engine = core::ptr::null_mut();
static mut HOST: Option<*mut dyn Host> = None;

#[allow(static_mut_refs)]
fn cur() -> Option<&'static mut Engine> {
    unsafe { CUR.as_mut() }
}

#[allow(static_mut_refs)]
fn host() -> Option<&'static mut dyn Host> {
    unsafe { HOST.map(|h| &mut *h) }
}

fn host_ticks() -> u32 {
    host().map_or(0, |h| h.ticks())
}

// ---- the C side's calls into Rust ---------------------------------------------------------

const HDR: usize = 8;

unsafe fn raw_alloc(n: usize) -> *mut u8 {
    let Ok(l) = core::alloc::Layout::from_size_align(n + HDR, 8) else {
        return core::ptr::null_mut();
    };
    let p = alloc::alloc::alloc(l);
    if p.is_null() {
        return p;
    }
    *(p as *mut usize) = n;
    p.add(HDR)
}

unsafe fn raw_size(p: *mut u8) -> usize {
    *(p.sub(HDR) as *mut usize)
}

unsafe fn raw_free(p: *mut u8) {
    let n = raw_size(p);
    alloc::alloc::dealloc(p.sub(HDR), core::alloc::Layout::from_size_align_unchecked(n + HDR, 8));
}

unsafe fn raw_realloc(p: *mut u8, n: usize) -> *mut u8 {
    if p.is_null() {
        return raw_alloc(n);
    }
    let old = raw_size(p);
    let q = alloc::alloc::realloc(p.sub(HDR), core::alloc::Layout::from_size_align_unchecked(old + HDR, 8), n + HDR);
    if q.is_null() {
        return q;
    }
    *(q as *mut usize) = n;
    q.add(HDR)
}

#[no_mangle]
pub unsafe extern "C" fn almanac_js_halloc(udata: *mut c_void, n: usize) -> *mut c_void {
    let m = &mut *(udata as *mut Mem);
    if m.used + n > m.limit {
        return core::ptr::null_mut();
    }
    let p = raw_alloc(n);
    if !p.is_null() {
        m.used += n;
    }
    p as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn almanac_js_hrealloc(udata: *mut c_void, p: *mut c_void, n: usize) -> *mut c_void {
    if p.is_null() {
        return almanac_js_halloc(udata, n);
    }
    let m = &mut *(udata as *mut Mem);
    let old = raw_size(p as *mut u8);
    if n == 0 {
        raw_free(p as *mut u8);
        m.used -= old;
        return core::ptr::null_mut();
    }
    if n > old && m.used + (n - old) > m.limit {
        return core::ptr::null_mut();
    }
    let q = raw_realloc(p as *mut u8, n);
    if !q.is_null() {
        m.used = m.used - old + n;
    }
    q as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn almanac_js_hfree(udata: *mut c_void, p: *mut c_void) {
    if p.is_null() {
        return;
    }
    let m = &mut *(udata as *mut Mem);
    m.used -= raw_size(p as *mut u8);
    raw_free(p as *mut u8);
}

// the C library's malloc on the device (almanac_libc.c): Duktape's default allocator is never
// used, but it is linked
#[cfg(target_os = "none")]
#[no_mangle]
pub unsafe extern "C" fn almanac_js_alloc(n: usize) -> *mut c_void {
    raw_alloc(n) as *mut c_void
}
#[cfg(target_os = "none")]
#[no_mangle]
pub unsafe extern "C" fn almanac_js_realloc(p: *mut c_void, n: usize) -> *mut c_void {
    raw_realloc(p as *mut u8, n) as *mut c_void
}
#[cfg(target_os = "none")]
#[no_mangle]
pub unsafe extern "C" fn almanac_js_free(p: *mut c_void) {
    if !p.is_null() {
        raw_free(p as *mut u8)
    }
}

#[no_mangle]
pub extern "C" fn almanac_js_now_ms() -> f64 {
    host().map_or(0.0, |h| h.now_ms())
}

#[no_mangle]
pub extern "C" fn almanac_js_tz_offset(_d: f64) -> c_int {
    host().map_or(0, |h| h.tz_offset_s())
}

#[no_mangle]
pub extern "C" fn almanac_js_timed_out(_udata: *mut c_void) -> c_int {
    match (cur(), host()) {
        (Some(e), Some(h)) => (h.ticks().wrapping_sub(e.deadline) as i32 >= 0) as c_int,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn almanac_js_fatal(_msg: *const c_char) {
    panic!("JavaScript engine: fatal error");
}

// ---- helpers for natives -------------------------------------------------------------------

fn arg_str(ctx: *mut c_void, i: c_int) -> String {
    let mut n = 0usize;
    unsafe {
        let p = ffi::ajs_string(ctx, i, &mut n);
        if p.is_null() {
            return String::new();
        }
        String::from_utf8_lossy(core::slice::from_raw_parts(p as *const u8, n)).into_owned()
    }
}

fn arg_is_nothing(ctx: *mut c_void, i: c_int) -> bool {
    matches!(unsafe { ffi::ajs_type(ctx, i) }, T_UNDEFINED | T_NULL | T_NONE)
}

fn arg_num(ctx: *mut c_void, i: c_int) -> f64 {
    unsafe { ffi::ajs_number(ctx, i) }
}

fn arg_bool(ctx: *mut c_void, i: c_int) -> bool {
    unsafe { ffi::ajs_truthy(ctx, i) != 0 }
}

/// A node number argument, if it names a node.
fn arg_node(ctx: *mut c_void, e: &Engine, i: c_int) -> Option<usize> {
    let v = arg_num(ctx, i);
    if v >= 0.0 && (v as usize) < e.dom.nodes.len() {
        Some(v as usize)
    } else {
        None
    }
}

fn push_str(ctx: *mut c_void, s: &str) {
    unsafe { ffi::ajs_push_string(ctx, s.as_ptr() as *const c_char, s.len()) }
}

fn push_num(ctx: *mut c_void, v: f64) {
    unsafe { ffi::ajs_push_number(ctx, v) }
}

fn push_bool(ctx: *mut c_void, v: bool) {
    unsafe { ffi::ajs_push_bool(ctx, v as c_int) }
}

fn push_ids(ctx: *mut c_void, ids: &[usize]) {
    unsafe {
        let a = ffi::ajs_push_array(ctx);
        for (i, &id) in ids.iter().enumerate() {
            ffi::ajs_push_number(ctx, id as f64);
            ffi::ajs_put_index(ctx, a, i as u32);
        }
    }
}

/// True if `n` hangs from its parent (a removed node keeps itself as its parent).
fn hangs(dom: &Dom, n: usize) -> bool {
    let p = dom.nodes[n].parent;
    n != 0 && p != n && dom.nodes[p].children.contains(&n)
}

macro_rules! native {
    ($name:ident, |$ctx:ident, $e:ident| $body:block) => {
        extern "C" fn $name($ctx: *mut c_void) -> c_int {
            let Some($e) = cur() else {
                return RET_ERROR;
            };
            $body
        }
    };
}

native!(n_kind, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    push_num(ctx, match e.dom.nodes[n].kind { Kind::Document => 0.0, Kind::Element { .. } => 1.0, Kind::Text(_) => 3.0 });
    1
});

native!(n_tag, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    push_str(ctx, e.dom.tag(n).unwrap_or(""));
    1
});

native!(n_parent, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    push_num(ctx, if hangs(&e.dom, n) { e.dom.nodes[n].parent as f64 } else { -1.0 });
    1
});

native!(n_children, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let ids: Vec<usize> = if arg_bool(ctx, 1) { e.dom.elements(n).collect() } else { e.dom.nodes[n].children.clone() };
    push_ids(ctx, &ids);
    1
});

native!(n_text, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let t = e.dom.text_of(n);
    push_str(ctx, &t);
    1
});

native!(n_set_text, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let t = arg_str(ctx, 1);
    e.dom.set_text(n, &t);
    e.changed = true;
    0
});

native!(n_attached, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    push_bool(ctx, e.dom.attached(n));
    1
});

native!(n_insert, |ctx, e| {
    let (Some(p), Some(c)) = (arg_node(ctx, e, 0), arg_node(ctx, e, 1)) else { return RET_TYPE };
    if c == 0 || e.dom.contains(c, p) || matches!(e.dom.nodes[p].kind, Kind::Text(_)) {
        return RET_ERROR; // the document, a node into itself, or into text
    }
    let before = arg_node(ctx, e, 2).filter(|&b| b != c && e.dom.nodes[p].children.contains(&b));
    if e.dom.tag(c) == Some("#fragment") {
        for k in e.dom.nodes[c].children.clone() {
            e.dom.insert(p, k, before);
        }
    } else {
        e.dom.insert(p, c, before);
    }
    e.changed = true;
    0
});

native!(n_remove, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    if n != 0 {
        e.dom.detach(n);
        e.dom.nodes[n].parent = n;
        e.changed = true;
    }
    0
});

native!(n_contains, |ctx, e| {
    let (Some(a), Some(b)) = (arg_node(ctx, e, 0), arg_node(ctx, e, 1)) else { return RET_TYPE };
    let mut x = b;
    let mut found = false;
    for _ in 0..e.dom.nodes.len() {
        if x == a {
            found = true;
            break;
        }
        if !hangs(&e.dom, x) {
            break;
        }
        x = e.dom.nodes[x].parent;
    }
    push_bool(ctx, found);
    1
});

native!(n_clone, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    if n == 0 {
        return RET_ERROR;
    }
    match e.dom.clone_node(n, arg_bool(ctx, 1)) {
        Some(c) => push_num(ctx, c as f64),
        None => return RET_ERROR,
    }
    1
});

native!(n_listen, |ctx, e| {
    if let Some(n) = arg_node(ctx, e, 0) {
        e.clickable.insert(n);
        e.changed = true;
    }
    0
});

native!(n_attr, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let name = arg_str(ctx, 1);
    match e.dom.attr(n, &name) {
        Some(v) => push_str(ctx, v),
        None => unsafe { ffi::ajs_push_null(ctx) },
    }
    1
});

native!(n_set_attr, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let name = arg_str(ctx, 1);
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')) {
        return RET_SYNTAX;
    }
    if arg_is_nothing(ctx, 2) {
        e.dom.set_attr(n, &name, None);
    } else {
        let v = arg_str(ctx, 2);
        e.dom.set_attr(n, &name, Some(&v));
    }
    e.changed = true;
    0
});

native!(n_attr_names, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    unsafe {
        let a = ffi::ajs_push_array(ctx);
        for (i, (k, _)) in e.dom.attrs(n).iter().enumerate() {
            push_str(ctx, k);
            ffi::ajs_put_index(ctx, a, i as u32);
        }
    }
    1
});

native!(n_html, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let s = e.dom.serialize(n, arg_bool(ctx, 1));
    push_str(ctx, &s);
    1
});

native!(n_set_html, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let s = arg_str(ctx, 1);
    e.dom.set_html(n, &s);
    e.changed = true;
    0
});

native!(n_resolve, |ctx, e| {
    let s = arg_str(ctx, 0);
    let r = url::resolve(&e.url, s.trim());
    push_str(ctx, &r);
    1
});

native!(n_select, |ctx, e| {
    let Some(n) = arg_node(ctx, e, 0) else { return RET_TYPE };
    let s = arg_str(ctx, 1);
    let Some(ids) = css::select(&e.dom, n, &s, arg_bool(ctx, 2)) else {
        return RET_SYNTAX;
    };
    push_ids(ctx, &ids);
    1
});

native!(n_by_id, |ctx, e| {
    let id = arg_str(ctx, 0);
    let found = e.dom.descendants(0).into_iter().find(|&n| e.dom.attr(n, "id") == Some(id.as_str()));
    push_num(ctx, found.map_or(-1.0, |n| n as f64));
    1
});

native!(n_create, |ctx, e| {
    let tag = arg_str(ctx, 0);
    let ok = tag == "#fragment" || (!tag.is_empty() && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    if !ok {
        return RET_SYNTAX;
    }
    match e.dom.create(Kind::Element { tag, attrs: Vec::new() }) {
        Some(n) => push_num(ctx, n as f64),
        None => return RET_ERROR,
    }
    1
});

native!(n_create_text, |ctx, e| {
    let t = arg_str(ctx, 0);
    match e.dom.create(Kind::Text(t)) {
        Some(n) => push_num(ctx, n as f64),
        None => return RET_ERROR,
    }
    1
});

native!(n_write, |ctx, e| {
    let s = arg_str(ctx, 0);
    if e.writes.len() + s.len() <= 256 * 1024 {
        e.writes.push_str(&s);
    }
    0
});

native!(n_url, |ctx, e| {
    push_str(ctx, &e.url);
    1
});

native!(n_current, |ctx, e| {
    push_num(ctx, e.current.map_or(-1.0, |n| n as f64));
    1
});

native!(n_timer, |ctx, e| {
    if e.timers.len() >= TIMERS_MAX {
        push_num(ctx, 0.0);
        return 1;
    }
    let ms = arg_num(ctx, 0);
    let ms = if ms.is_finite() && ms > 0.0 { ms.min(86_400_000.0) as u32 } else { 0 };
    let every = if arg_bool(ctx, 1) { Some(ms.max(50)) } else { None };
    e.next_timer += 1;
    e.timers.push(Timer { id: e.next_timer, due: host_ticks().wrapping_add(ms), every });
    push_num(ctx, e.next_timer as f64);
    1
});

native!(n_clear_timer, |ctx, e| {
    let id = arg_num(ctx, 0) as u32;
    e.timers.retain(|t| t.id != id);
    0
});

native!(n_url_part, |ctx, e| {
    let k = arg_str(ctx, 0);
    let v = url_part(&e.url, &k);
    push_str(ctx, &v);
    1
});

native!(n_navigate, |ctx, e| {
    let u = arg_str(ctx, 0);
    if !u.is_empty() {
        e.navigate = Some(u);
    }
    0
});

native!(n_set_hash, |ctx, e| {
    let h = arg_str(ctx, 0);
    let base = e.url.split('#').next().unwrap_or("").to_string();
    let h = h.trim_start_matches('#');
    e.url = if h.is_empty() { base } else { format!("{}#{}", base, h) };
    0
});

native!(n_history, |ctx, e| {
    let n = arg_num(ctx, 0);
    e.history = if n < 0.0 { -1 } else if n > 0.0 { 1 } else { 0 };
    0
});

native!(n_log, |_ctx, _e| { 0 });

native!(n_error, |ctx, e| {
    let m = arg_str(ctx, 0);
    e.error(m);
    0
});

native!(n_alert, |ctx, _e| {
    let m = arg_str(ctx, 0);
    if let Some(h) = host() {
        h.alert(&m);
    }
    0
});

native!(n_confirm, |ctx, _e| {
    let m = arg_str(ctx, 0);
    let ok = host().is_some_and(|h| h.confirm(&m));
    push_bool(ctx, ok);
    1
});

native!(n_prompt, |ctx, _e| {
    let m = arg_str(ctx, 0);
    let d = arg_str(ctx, 1);
    match host().and_then(|h| h.prompt(&m, &d)) {
        Some(s) => push_str(ctx, &s),
        None => unsafe { ffi::ajs_push_null(ctx) },
    }
    1
});

native!(n_media, |ctx, _e| {
    let q = arg_str(ctx, 0);
    push_bool(ctx, css::media_matches(&q));
    1
});

native!(n_atob, |ctx, _e| {
    let s = arg_str(ctx, 0);
    let Some(b) = base64_decode(&s) else { return RET_ERROR };
    let t: String = b.iter().map(|&c| c as char).collect(); // a byte a character, as browsers give it
    push_str(ctx, &t);
    1
});

native!(n_btoa, |ctx, _e| {
    let s = arg_str(ctx, 0);
    if s.chars().any(|c| c as u32 > 255) {
        return RET_ERROR;
    }
    let b: Vec<u8> = s.chars().map(|c| c as u8).collect();
    let t = base64_encode(&b);
    push_str(ctx, &t);
    1
});

const NATIVES: &[(&str, ffi::Native, c_int)] = &[
    ("kind\0", n_kind, 1),
    ("tag\0", n_tag, 1),
    ("parent\0", n_parent, 1),
    ("children\0", n_children, 2),
    ("text\0", n_text, 1),
    ("setText\0", n_set_text, 2),
    ("attached\0", n_attached, 1),
    ("insert\0", n_insert, 3),
    ("remove\0", n_remove, 1),
    ("contains\0", n_contains, 2),
    ("clone\0", n_clone, 2),
    ("listen\0", n_listen, 1),
    ("attr\0", n_attr, 2),
    ("setAttr\0", n_set_attr, 3),
    ("attrNames\0", n_attr_names, 1),
    ("html\0", n_html, 2),
    ("setHtml\0", n_set_html, 2),
    ("resolve\0", n_resolve, 1),
    ("select\0", n_select, 3),
    ("byId\0", n_by_id, 1),
    ("create\0", n_create, 1),
    ("createText\0", n_create_text, 1),
    ("write\0", n_write, 1),
    ("url\0", n_url, 0),
    ("current\0", n_current, 0),
    ("timer\0", n_timer, 2),
    ("clearTimer\0", n_clear_timer, 1),
    ("urlPart\0", n_url_part, 1),
    ("navigate\0", n_navigate, 1),
    ("setHash\0", n_set_hash, 1),
    ("history\0", n_history, 1),
    ("log\0", n_log, 1),
    ("error\0", n_error, 1),
    ("alert\0", n_alert, 1),
    ("confirm\0", n_confirm, 1),
    ("prompt\0", n_prompt, 2),
    ("media\0", n_media, 1),
    ("atob\0", n_atob, 1),
    ("btoa\0", n_btoa, 1),
];

/// A part of an address as `location` gives it: "https:", "host:8080", "host", "8080", "/a/b",
/// "?q", "#h", "https://host:8080".
pub fn url_part(u: &str, k: &str) -> String {
    let (rest, hash) = match u.find('#') {
        Some(i) => (&u[..i], &u[i..]),
        None => (u, ""),
    };
    let (rest, search) = match rest.find('?') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (proto, after) = match rest.find("://") {
        Some(i) => (&rest[..i + 1], &rest[i + 3..]),
        None => ("", rest),
    };
    let (host, path) = match after.find('/') {
        Some(i) => (&after[..i], &after[i..]),
        None => (after, "/"),
    };
    let (hostname, port) = match host.rfind(':') {
        Some(i) if !host[i + 1..].is_empty() && host[i + 1..].bytes().all(|b| b.is_ascii_digit()) => (&host[..i], &host[i + 1..]),
        _ => (host, ""),
    };
    let s = |x: &str| x.to_string();
    match k {
        "href" => s(u),
        "protocol" => s(proto),
        "host" => s(host),
        "hostname" => s(hostname),
        "port" => s(port),
        "pathname" => s(path),
        "search" => s(if search.len() > 1 { search } else { "" }),
        "hash" => s(if hash.len() > 1 { hash } else { "" }),
        "origin" => format!("{}//{}", proto, host),
        _ => String::new(),
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(b: &[u8]) -> String {
    let mut out = String::new();
    for ch in b.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// %XX in a javascript: address.
fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = core::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A script element's kind: one to run (classic JavaScript), or not.
fn runnable(dom: &Dom, n: usize) -> bool {
    let t = dom.attr(n, "type").unwrap_or("").trim().to_ascii_lowercase();
    let lang_ok = matches!(
        t.as_str(),
        "" | "text/javascript" | "application/javascript" | "text/ecmascript" | "application/ecmascript" | "application/x-javascript"
    );
    lang_ok && dom.attr(n, "nomodule").is_none()
}

/// The external scripts a page's tree will run, resolved against `base`, at most SCRIPTS_MAX.
pub fn script_urls(dom: &Dom, base: &str) -> Vec<String> {
    dom.descendants(0)
        .into_iter()
        .filter(|&n| dom.tag(n) == Some("script") && runnable(dom, n))
        .filter_map(|n| dom.attr(n, "src"))
        .map(|s| url::resolve(base, s.trim()))
        .filter(|u| u.starts_with("http"))
        .take(SCRIPTS_MAX)
        .collect()
}

/// Gives a tree the `<html>`, `<head>` and `<body>` a browser always has (scripts count on
/// `document.body`): what the page left outside them moves in.
fn complete(dom: &mut Dom) {
    fn el(tag: &str) -> Kind {
        Kind::Element { tag: tag.to_string(), attrs: Vec::new() }
    }
    let found = dom.elements(0).find(|&n| dom.tag(n) == Some("html"));
    let html = match found {
        Some(h) => h,
        None => {
            let Some(h) = dom.create(el("html")) else { return };
            for c in dom.nodes[0].children.clone() {
                dom.insert(h, c, None);
            }
            dom.insert(0, h, None);
            h
        }
    };
    let head = dom.elements(html).find(|&n| dom.tag(n) == Some("head"));
    let has_body = dom.elements(html).any(|n| dom.tag(n) == Some("body"));
    if has_body {
        return;
    }
    let Some(body) = dom.create(el("body")) else { return };
    for c in dom.nodes[html].children.clone() {
        if Some(c) != head {
            dom.insert(body, c, None);
        }
    }
    dom.insert(html, body, None);
}

/// The result of a tap on a scripted element.
pub struct Click {
    /// False if a handler prevented the default (a link not followed).
    pub default: bool,
}

impl Engine {
    /// An engine for a page's tree; None if there is not the memory for it.
    pub fn new(mut dom: Dom, url: &str) -> Option<Engine> {
        complete(&mut dom);
        let mem = Box::into_raw(Box::new(Mem { used: 0, limit: JS_HEAP_MAX }));
        let ctx = unsafe { ffi::ajs_new(mem as *mut c_void) };
        if ctx.is_null() {
            unsafe { drop(Box::from_raw(mem)) };
            return None;
        }
        Some(Engine {
            ctx,
            mem,
            dom,
            url: url.to_string(),
            clickable: BTreeSet::new(),
            timers: Vec::new(),
            next_timer: 0,
            writes: String::new(),
            current: None,
            deadline: 0,
            navigate: None,
            history: 0,
            errors: Vec::new(),
            changed: false,
        })
    }

    /// Memory the scripts use now.
    pub fn memory(&self) -> usize {
        unsafe { (*self.mem).used }
    }

    /// The page's address (scripts can change its #part).
    pub fn url(&self) -> &str {
        &self.url
    }

    fn error(&mut self, m: String) {
        if self.errors.len() < ERRORS_MAX {
            self.errors.push(m);
        }
    }

    /// Runs `f` with this engine and `host` current for the natives.
    fn enter<R>(&mut self, host: &mut dyn Host, f: impl FnOnce(&mut Engine) -> R) -> R {
        // SAFETY: both are cleared before returning, and natives only run inside f.
        unsafe {
            CUR = self as *mut Engine;
            HOST = Some(core::mem::transmute::<*mut dyn Host, *mut (dyn Host + 'static)>(host as *mut dyn Host));
        }
        let r = f(self);
        unsafe {
            CUR = core::ptr::null_mut();
            HOST = None;
        }
        r
    }

    /// Runs source text as a script; its error kept if it fails.
    fn eval(&mut self, src: &str, name: &str) {
        self.deadline = host_ticks().wrapping_add(RUN_MS);
        let mut cname = String::from(name);
        cname.push('\0');
        unsafe {
            let top = ffi::ajs_top(self.ctx);
            if ffi::ajs_eval(self.ctx, src.as_ptr() as *const c_char, src.len(), cname.as_ptr() as *const c_char) != 0 {
                let m = arg_str(self.ctx, -1);
                self.error(m);
            }
            ffi::ajs_set_top(self.ctx, top);
        }
    }

    /// Calls the global function `name` with a number and maybe a flag; its result as a bool
    /// (true if it failed or is missing).
    fn call_global(&mut self, name: &str, a: f64, b: Option<bool>) -> bool {
        self.deadline = host_ticks().wrapping_add(RUN_MS);
        let mut cname = String::from(name);
        cname.push('\0');
        unsafe {
            let top = ffi::ajs_top(self.ctx);
            ffi::ajs_push_global(self.ctx);
            if ffi::ajs_get_prop(self.ctx, -1, cname.as_ptr() as *const c_char) == 0 {
                ffi::ajs_set_top(self.ctx, top);
                return true;
            }
            ffi::ajs_push_number(self.ctx, a);
            let mut n = 1;
            if let Some(b) = b {
                ffi::ajs_push_bool(self.ctx, b as c_int);
                n = 2;
            }
            let r = if ffi::ajs_call(self.ctx, n) != 0 {
                let m = arg_str(self.ctx, -1);
                self.error(m);
                true
            } else {
                ffi::ajs_truthy(self.ctx, -1) != 0
            };
            ffi::ajs_set_top(self.ctx, top);
            r
        }
    }

    /// Sets up the page model, runs the scripts in order (an external one's text from
    /// `fetched`, by its resolved address), then the page's load events and timers due at
    /// once. False if the page model could not be set up.
    pub fn run(&mut self, host: &mut dyn Host, fetched: &dyn Fn(&str) -> Option<String>) -> bool {
        self.enter(host, |e| {
            unsafe {
                ffi::ajs_push_global(e.ctx);
                let obj = ffi::ajs_push_object(e.ctx);
                for (name, f, n) in NATIVES {
                    ffi::ajs_native(e.ctx, obj, name.as_ptr() as *const c_char, *f, *n);
                }
                ffi::ajs_put_prop(e.ctx, -2, c"__n".as_ptr());
                ffi::ajs_set_top(e.ctx, 0);
            }
            let before = e.errors.len();
            e.eval(PRELUDE, "prelude");
            if e.errors.len() > before {
                return false;
            }
            let mut done: BTreeSet<usize> = BTreeSet::new();
            loop {
                let next = e
                    .dom
                    .descendants(0)
                    .into_iter()
                    .find(|&n| e.dom.tag(n) == Some("script") && !done.contains(&n) && runnable(&e.dom, n));
                let Some(s) = next else {
                    break;
                };
                done.insert(s);
                let src = match e.dom.attr(s, "src") {
                    Some(u) => match fetched(&url::resolve(&e.url, u.trim())) {
                        Some(t) => t,
                        None => continue,
                    },
                    None => e.dom.text_of(s),
                };
                e.current = Some(s);
                e.writes.clear();
                let name = format!("script {}", done.len());
                e.eval(&src, &name);
                e.current = None;
                if !e.writes.is_empty() {
                    let w = core::mem::take(&mut e.writes);
                    e.put_after(s, &w);
                }
            }
            e.call_global("__loaded", 0.0, None);
            // timers due at once (pages often set them up at load)
            for _ in 0..4 {
                if !e.run_due(host_ticks().wrapping_add(50)) {
                    break;
                }
            }
            e.changed = true;
            true
        })
    }

    /// `document.write`'s text parsed and put just after the script that wrote it.
    fn put_after(&mut self, s: usize, html: &str) {
        let Some(frag) = self.dom.create(Kind::Element { tag: "#fragment".to_string(), attrs: Vec::new() }) else {
            return;
        };
        self.dom.parse_into(frag, html);
        let p = self.dom.nodes[s].parent;
        let sib = &self.dom.nodes[p].children;
        let before = sib.iter().position(|&c| c == s).and_then(|i| sib.get(i + 1)).copied();
        for k in self.dom.nodes[frag].children.clone() {
            self.dom.insert(p, k, before);
        }
        self.changed = true;
    }

    /// Runs the timers due by `now`; true if any ran.
    fn run_due(&mut self, now: u32) -> bool {
        let mut due: Vec<(u32, bool)> = Vec::new();
        for t in &mut self.timers {
            if now.wrapping_sub(t.due) as i32 >= 0 {
                match t.every {
                    Some(ms) => {
                        t.due = now.wrapping_add(ms);
                        due.push((t.id, false));
                    }
                    None => due.push((t.id, true)),
                }
            }
        }
        self.timers.retain(|t| !(t.every.is_none() && due.iter().any(|d| d.0 == t.id)));
        for &(id, last) in &due {
            self.call_global("__timer", id as f64, Some(last));
        }
        !due.is_empty()
    }

    /// Runs the timers that are due.
    pub fn run_timers(&mut self, host: &mut dyn Host) {
        self.enter(host, |e| {
            let now = host_ticks();
            e.run_due(now);
        });
    }

    /// Milliseconds until the next timer is due (0: now), or None.
    pub fn next_timer_ms(&self, now: u32) -> Option<u32> {
        self.timers.iter().map(|t| (t.due.wrapping_sub(now) as i32).max(0) as u32).min()
    }

    /// A tap on element `n`: its click event, through its parents.
    pub fn click(&mut self, host: &mut dyn Host, n: usize) -> Click {
        let default = self.enter(host, |e| e.call_global("__click", n as f64, None));
        Click { default }
    }

    /// Runs a `javascript:` address's code.
    pub fn run_url(&mut self, host: &mut dyn Host, code: &str) {
        let code = url_decode(code);
        self.enter(host, |e| e.eval(&code, "link"));
    }

    /// The elements a tap should go to: those with click handlers (added or `onclick=""`), in
    /// the document.
    pub fn actions(&self) -> BTreeSet<usize> {
        let mut s: BTreeSet<usize> = self.clickable.iter().copied().filter(|&n| self.dom.attached(n)).collect();
        for n in self.dom.descendants(0) {
            if self.dom.attr(n, "onclick").is_some() {
                s.insert(n);
            }
        }
        s
    }

    /// True (once) if scripts changed the tree since the last call.
    pub fn take_changed(&mut self) -> bool {
        core::mem::take(&mut self.changed)
    }

    /// Frees what the scripts no longer use.
    pub fn collect(&mut self) {
        unsafe { ffi::ajs_gc(self.ctx) };
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            ffi::ajs_destroy(self.ctx);
            drop(Box::from_raw(self.mem));
        }
    }
}

#[cfg(test)]
mod tests;
