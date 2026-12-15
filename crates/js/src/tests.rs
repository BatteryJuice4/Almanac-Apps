use super::*;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;
use webtext::{dom, html};

extern crate std;

/// The engine's current page is one global (the app runs one thing at a time): tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|p| p.into_inner())
}

/// A pretend host: answers dialogs from lists and keeps what it was shown.
#[derive(Default)]
struct Pretend {
    alerts: Vec<String>,
    yes: bool,
    answer: Option<String>,
    clock: Cell<u32>,
}

impl Host for Pretend {
    fn alert(&mut self, msg: &str) {
        self.alerts.push(String::from(msg));
    }
    fn confirm(&mut self, _msg: &str) -> bool {
        self.yes
    }
    fn prompt(&mut self, _msg: &str, _d: &str) -> Option<String> {
        self.answer.clone()
    }
    fn now_ms(&self) -> f64 {
        1_765_800_000_000.0 // 2025-12-15
    }
    fn ticks(&self) -> u32 {
        self.clock.get()
    }
}

fn page(html_text: &str) -> (Engine, Pretend) {
    let mut e = Engine::new(dom::parse(html_text), "https://www.test/dir/page.html").unwrap();
    let mut h = Pretend::default();
    let ok = e.run(&mut h, &|u| if u == "https://www.test/dir/lib.js" { Some(String::from("var fromLib = 7;")) } else { None });
    assert!(ok, "{:?}", e.errors);
    (e, h)
}

fn text(e: &Engine) -> Vec<String> {
    let acts = e.actions();
    html::tree_to_doc(e.url(), &e.dom, None, true, Some(&e.actions())).blocks.into_iter().chain(acts.iter().map(|a| alloc::format!("act {}", e.dom.text_of(*a)))).collect()
}

#[test]
fn running_scripts() {
    let _t = turn();
    let (e, _) = page(
        "<p id=a>old</p><script>document.getElementById('a').textContent = 'new ' + (1 + 2);\
         document.write('<p>written</p>');</script><script src=lib.js></script>\
         <script>var p = document.createElement('p'); p.innerHTML = '<b>lib ' + fromLib + '</b>';\
         document.body ? document.body.appendChild(p) : document.documentElement.appendChild(p);</script>",
    );
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    let t = text(&e);
    assert_eq!(t[0], "new 3");
    assert_eq!(t[1], "written");
    assert!(t.iter().any(|b| b == "**lib 7**"), "{:?}", t);
}

#[test]
fn events_and_timers() {
    let _t = turn();
    let (mut e, mut h) = page(
        "<html><body><button id=b onclick=\"go()\">Count</button><p id=n>0</p><a id=l href='next.html'>Next</a>\
         <script>var n = 0; function go() { n++; document.getElementById('n').textContent = n; }\
         document.getElementById('l').addEventListener('click', function (ev) { ev.preventDefault(); alert('stay'); });\
         setTimeout(function () { document.getElementById('n').textContent = 'soon'; }, 0);\
         setTimeout(function () { document.title = 'later'; }, 1000);\
         window.addEventListener('load', function () { document.body.setAttribute('data-ok', 'yes'); });</script></body></html>",
    );
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    assert_eq!(text(&e)[1], "soon"); // a timer due at once ran at load (digits escaped below)
    let body = e.dom.find_tag("body").unwrap();
    assert_eq!(e.dom.attr(body, "data-ok"), Some("yes"));
    let acts: Vec<usize> = e.actions().into_iter().collect();
    assert_eq!(acts.len(), 2);
    assert!(e.click(&mut h, acts[0]).default);
    assert!(e.click(&mut h, acts[0]).default);
    assert_eq!(text(&e)[1], "\\2");
    assert!(!e.click(&mut h, acts[1]).default); // prevented
    assert_eq!(h.alerts, ["stay"]);
    assert_eq!(e.next_timer_ms(0), Some(1000));
    h.clock.set(1000);
    e.run_timers(&mut h);
    let t = e.dom.find_tag("title").unwrap();
    assert_eq!(e.dom.text_of(t), "later");
}

#[test]
fn limits_and_errors() {
    let _t = turn();
    // a loop that never ends is stopped (by a clock that moves), the page goes on
    let mut e = Engine::new(dom::parse("<script>while (true) {}</script><p id=p>after</p><script>document.getElementById('p').textContent='ran'</script>"), "https://www.test/").unwrap();
    struct Moving(Cell<u32>);
    impl Host for Moving {
        fn alert(&mut self, _: &str) {}
        fn confirm(&mut self, _: &str) -> bool { false }
        fn prompt(&mut self, _: &str, _: &str) -> Option<String> { None }
        fn now_ms(&self) -> f64 { 0.0 }
        fn ticks(&self) -> u32 { let t = self.0.get() + 7; self.0.set(t); t }
    }
    let mut h = Moving(Cell::new(0));
    assert!(e.run(&mut h, &|_| None));
    assert_eq!(e.errors.len(), 1);
    assert!(e.errors[0].contains("RangeError"), "{:?}", e.errors);
    assert_eq!(html::tree_to_doc(e.url(), &e.dom, None, true, Some(&e.actions())).blocks, ["ran"]);
    // memory: a page that wants too much fails its script, not the app
    let mut e = Engine::new(dom::parse("<script>var a = []; for (;;) a.push('xxxxxxxxxxxxxxxxxxxxxxxx' + a.length);</script>"), "https://www.test/").unwrap();
    let mut h = Moving(Cell::new(0));
    e.run(&mut h, &|_| None);
    assert_eq!(e.errors.len(), 1, "{:?}", e.errors);
    assert!(e.memory() <= JS_HEAP_MAX);
    // syntax errors are kept; selectors that cannot be read throw
    let (e, _) = page("<script>var = ;</script><script>try { document.querySelector('p >') } catch (x) { document.title = 'caught ' + x.name }</script>");
    assert!(e.errors[0].contains("SyntaxError"));
    let t = e.dom.find_tag("title").unwrap();
    assert_eq!(e.dom.text_of(t), "caught SyntaxError");
}

#[test]
fn the_page_model() {
    let _t = turn();
    let (e, _) = page(
        "<ul id=u><li class='a b'>one</li><li>two</li></ul><div id=d style='color: red'></div>\
         <script>var u = document.getElementById('u'); var out = [];\
         out.push(u.children.length, u.firstElementChild.className, u.querySelectorAll('li').length);\
         var li = u.querySelector('.b'); li.classList.remove('a'); li.classList.add('c'); out.push(li.className);\
         out.push(li.nextElementSibling.textContent, li.parentNode === u, document.querySelector('li') === li);\
         var d = document.getElementById('d'); d.style.display = 'none'; out.push(d.getAttribute('style'));\
         d.dataset; d.setAttribute('data-x-y', '5'); out.push(d.dataset.xY);\
         var c = li.cloneNode(true); u.appendChild(c); out.push(u.children.length, c.textContent);\
         u.removeChild(c); out.push(u.children.length, c.parentNode);\
         out.push(location.hostname, location.pathname, typeof JSON.parse('{\"a\":1}').a);\
         out.push(btoa('hi'), atob('aGk='), [1,2,3].map(function (x) { return x * 2; }).join('-'));\
         document.title = out.join('|');</script>",
    );
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    let t = e.dom.find_tag("title").unwrap();
    assert_eq!(
        e.dom.text_of(t),
        "2|a b|2|b c|two|true|true|color: red; display: none|5|3|one|2||www.test|/dir/page.html|number|aGk=|hi|2-4-6"
    );
}
