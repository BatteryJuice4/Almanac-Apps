// The page model for scripts, over the tree in Rust (src/lib.rs's natives on __n, by node
// number). ES5: Duktape's language. Our own code.
(function (g) {
    'use strict';
    var N = g.__n;
    var cache = {};
    var listeners = {}; // node -> type -> [functions]
    var winListeners = {};

    function wrap(id) {
        if (id === undefined || id === null || id < 0) return null;
        var w = cache[id];
        if (w) return w;
        var k = N.kind(id);
        w = Object.create(k === 1 ? Element.prototype : k === 3 ? Text.prototype : Document.prototype);
        Object.defineProperty(w, '_id', { value: id });
        cache[id] = w;
        return w;
    }
    function wrapAll(ids) {
        var out = [];
        for (var i = 0; i < ids.length; i++) out.push(wrap(ids[i]));
        out.item = function (i) { return this[i] || null; };
        return out;
    }
    function idOf(n) {
        if (!n || n._id === undefined) throw new TypeError('not a node');
        return n._id;
    }
    function str(v) { return v === undefined || v === null ? '' : String(v); }
    function getter(proto, name, get, set) {
        Object.defineProperty(proto, name, { get: get, set: set, configurable: true });
    }

    function Node() {}
    function Element() {}
    function Text() {}
    function Document() {}
    Element.prototype = Object.create(Node.prototype);
    Text.prototype = Object.create(Node.prototype);
    Document.prototype = Object.create(Node.prototype);
    var HTMLElement = Element;

    Node.ELEMENT_NODE = 1;
    Node.TEXT_NODE = 3;
    Node.DOCUMENT_NODE = 9;
    var NP = Node.prototype, EP = Element.prototype, DP = Document.prototype;

    getter(NP, 'nodeType', function () { var k = N.kind(this._id); return k === 0 ? 9 : k; });
    getter(NP, 'nodeName', function () {
        var k = N.kind(this._id);
        return k === 1 ? N.tag(this._id).toUpperCase() : k === 3 ? '#text' : '#document';
    });
    getter(NP, 'parentNode', function () { return wrap(N.parent(this._id)); });
    getter(NP, 'parentElement', function () {
        var p = N.parent(this._id);
        return p > 0 ? wrap(p) : null;
    });
    getter(NP, 'childNodes', function () { return wrapAll(N.children(this._id, false)); });
    getter(NP, 'firstChild', function () { var c = N.children(this._id, false); return wrap(c[0]); });
    getter(NP, 'lastChild', function () { var c = N.children(this._id, false); return wrap(c[c.length - 1]); });
    function sibling(id, step, elements) {
        var p = N.parent(id);
        if (p < 0) return null;
        var c = N.children(p, elements), i = c.indexOf(id);
        return i < 0 ? null : wrap(c[i + step]);
    }
    getter(NP, 'nextSibling', function () { return sibling(this._id, 1, false); });
    getter(NP, 'previousSibling', function () { return sibling(this._id, -1, false); });
    getter(NP, 'textContent', function () { return N.text(this._id); }, function (v) { N.setText(this._id, str(v)); });
    getter(NP, 'nodeValue', function () { return N.kind(this._id) === 3 ? N.text(this._id) : null; },
        function (v) { if (N.kind(this._id) === 3) N.setText(this._id, str(v)); });
    getter(NP, 'data', function () { return N.text(this._id); }, function (v) { N.setText(this._id, str(v)); });
    getter(NP, 'ownerDocument', function () { return document; });
    getter(NP, 'isConnected', function () { return N.attached(this._id); });
    NP.appendChild = function (c) { N.insert(this._id, idOf(c), -1); return c; };
    NP.insertBefore = function (c, ref) { N.insert(this._id, idOf(c), ref ? idOf(ref) : -1); return c; };
    NP.removeChild = function (c) { N.remove(idOf(c)); return c; };
    NP.replaceChild = function (n, old) { N.insert(this._id, idOf(n), idOf(old)); N.remove(idOf(old)); return old; };
    NP.hasChildNodes = function () { return N.children(this._id, false).length > 0; };
    NP.contains = function (o) { return !!o && N.contains(this._id, idOf(o)); };
    NP.cloneNode = function (deep) { return wrap(N.clone(this._id, !!deep)); };
    NP.addEventListener = function (type, fn) {
        if (typeof fn !== 'function' && !(fn && typeof fn.handleEvent === 'function')) return;
        var m = listeners[this._id] || (listeners[this._id] = {});
        var l = m[type] || (m[type] = []);
        if (l.indexOf(fn) < 0) l.push(fn);
        if (type === 'click') N.listen(this._id);
    };
    NP.removeEventListener = function (type, fn) {
        var l = (listeners[this._id] || {})[type];
        if (l && l.indexOf(fn) >= 0) l.splice(l.indexOf(fn), 1);
    };
    NP.dispatchEvent = function (ev) { return dispatch(this._id, ev); };

    // elements
    getter(EP, 'tagName', function () { return N.tag(this._id).toUpperCase(); });
    getter(EP, 'localName', function () { return N.tag(this._id); });
    function reflect(name, attr) {
        getter(EP, name, function () { return str(N.attr(this._id, attr)); },
            function (v) { N.setAttr(this._id, attr, str(v)); });
    }
    reflect('id', 'id'); reflect('className', 'class'); reflect('title', 'title'); reflect('name', 'name');
    reflect('type', 'type'); reflect('alt', 'alt'); reflect('placeholder', 'placeholder'); reflect('lang', 'lang');
    reflect('rel', 'rel'); reflect('target', 'target'); reflect('htmlFor', 'for');
    getter(EP, 'value', function () {
        return N.tag(this._id) === 'textarea' ? N.text(this._id) : str(N.attr(this._id, 'value'));
    }, function (v) { N.setAttr(this._id, 'value', str(v)); });
    function flag(name) {
        getter(EP, name, function () { return N.attr(this._id, name) !== null; },
            function (v) { N.setAttr(this._id, name, v ? '' : null); });
    }
    flag('hidden'); flag('checked'); flag('disabled'); flag('selected'); flag('readOnly');
    getter(EP, 'href', function () { var h = N.attr(this._id, 'href'); return h === null ? '' : N.resolve(h); },
        function (v) { N.setAttr(this._id, 'href', str(v)); });
    getter(EP, 'src', function () { var h = N.attr(this._id, 'src'); return h === null ? '' : N.resolve(h); },
        function (v) { N.setAttr(this._id, 'src', str(v)); });
    EP.getAttribute = function (n) { return N.attr(this._id, String(n).toLowerCase()); };
    EP.setAttribute = function (n, v) { N.setAttr(this._id, String(n).toLowerCase(), str(v)); };
    EP.removeAttribute = function (n) { N.setAttr(this._id, String(n).toLowerCase(), null); };
    EP.hasAttribute = function (n) { return N.attr(this._id, String(n).toLowerCase()) !== null; };
    EP.toggleAttribute = function (n, force) {
        var has = this.hasAttribute(n), want = force === undefined ? !has : !!force;
        if (want) this.setAttribute(n, ''); else this.removeAttribute(n);
        return want;
    };
    getter(EP, 'attributes', function () {
        var names = N.attrNames(this._id), out = [], id = this._id;
        for (var i = 0; i < names.length; i++) out.push({ name: names[i], value: N.attr(id, names[i]) });
        return out;
    });
    getter(EP, 'innerHTML', function () { return N.html(this._id, false); }, function (v) { N.setHtml(this._id, str(v)); });
    getter(EP, 'outerHTML', function () { return N.html(this._id, true); });
    getter(EP, 'innerText', function () { return N.text(this._id); }, function (v) { N.setText(this._id, str(v)); });
    getter(EP, 'children', function () { return wrapAll(N.children(this._id, true)); });
    getter(EP, 'childElementCount', function () { return N.children(this._id, true).length; });
    getter(EP, 'firstElementChild', function () { return wrap(N.children(this._id, true)[0]); });
    getter(EP, 'lastElementChild', function () { var c = N.children(this._id, true); return wrap(c[c.length - 1]); });
    getter(EP, 'nextElementSibling', function () { return sibling(this._id, 1, true); });
    getter(EP, 'previousElementSibling', function () { return sibling(this._id, -1, true); });
    EP.remove = function () { N.remove(this._id); };
    EP.append = function () {
        for (var i = 0; i < arguments.length; i++) {
            var a = arguments[i];
            this.appendChild(typeof a === 'object' && a ? a : document.createTextNode(str(a)));
        }
    };
    EP.prepend = function () {
        var first = this.firstChild;
        for (var i = 0; i < arguments.length; i++) {
            var a = arguments[i];
            this.insertBefore(typeof a === 'object' && a ? a : document.createTextNode(str(a)), first);
        }
    };
    EP.insertAdjacentHTML = function (where, html) {
        var tmp = document.createElement('div');
        tmp.innerHTML = html;
        var kids = tmp.childNodes, p = this.parentNode, i;
        where = String(where).toLowerCase();
        for (i = 0; i < kids.length; i++) {
            if (where === 'beforebegin' && p) p.insertBefore(kids[i], this);
            else if (where === 'afterbegin') this.insertBefore(kids[i], this.firstChild);
            else if (where === 'beforeend') this.appendChild(kids[i]);
            else if (where === 'afterend' && p) p.insertBefore(kids[i], this.nextSibling);
        }
    };
    EP.querySelector = function (s) { return wrap(N.select(this._id, String(s), true)[0]); };
    EP.querySelectorAll = function (s) { return wrapAll(N.select(this._id, String(s), false)); };
    EP.getElementsByTagName = function (t) { return wrapAll(N.select(this._id, String(t) === '*' ? '*' : String(t), false)); };
    EP.getElementsByClassName = function (c) {
        var s = String(c).trim().split(/\s+/).map(function (x) { return '.' + x; }).join('');
        return wrapAll(s ? N.select(this._id, s, false) : []);
    };
    EP.matches = function (s) {
        var p = N.parent(this._id), all = N.select(p < 0 ? this._id : 0, String(s), false);
        return all.indexOf(this._id) >= 0;
    };
    EP.closest = function (s) {
        for (var e = this; e && e.nodeType === 1; e = e.parentNode) if (e.matches(s)) return e;
        return null;
    };
    EP.click = function () { dispatch(this._id, new Event('click', { bubbles: true, cancelable: true })); };
    EP.focus = EP.blur = EP.scrollIntoView = function () {};
    EP.getBoundingClientRect = function () { return { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0 }; };
    getter(EP, 'offsetWidth', function () { return 0; });
    getter(EP, 'offsetHeight', function () { return 0; });
    getter(EP, 'dataset', function () {
        var names = N.attrNames(this._id), d = {}, id = this._id;
        names.forEach(function (n) {
            if (n.indexOf('data-') === 0) {
                var k = n.slice(5).replace(/-([a-z])/g, function (m, c) { return c.toUpperCase(); });
                Object.defineProperty(d, k, {
                    get: function () { return N.attr(id, n); },
                    set: function (v) { N.setAttr(id, n, str(v)); }, enumerable: true
                });
            }
        });
        return d;
    });
    getter(EP, 'classList', function () {
        var id = this._id;
        function list() { return str(N.attr(id, 'class')).split(/\s+/).filter(function (x) { return x; }); }
        function save(l) { N.setAttr(id, 'class', l.join(' ')); }
        return {
            contains: function (c) { return list().indexOf(c) >= 0; },
            add: function () { var l = list(); for (var i = 0; i < arguments.length; i++) if (l.indexOf(arguments[i]) < 0) l.push(arguments[i]); save(l); },
            remove: function () { var l = list(); for (var i = 0; i < arguments.length; i++) { var k = l.indexOf(arguments[i]); if (k >= 0) l.splice(k, 1); } save(l); },
            toggle: function (c, force) {
                var has = this.contains(c), want = force === undefined ? !has : !!force;
                if (want && !has) this.add(c); else if (!want && has) this.remove(c);
                return want;
            },
            replace: function (a, b) { var l = list(), k = l.indexOf(a); if (k < 0) return false; l[k] = b; save(l); return true; },
            item: function (i) { return list()[i] || null; },
            get length() { return list().length; },
            toString: function () { return list().join(' '); }
        };
    });
    // style: the style attribute, a declaration at a time
    function cssName(js) { return js.replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }); }
    function decls(id) {
        var out = [], s = str(N.attr(id, 'style')).split(';');
        for (var i = 0; i < s.length; i++) {
            var k = s[i].indexOf(':');
            if (k > 0) out.push([s[i].slice(0, k).trim().toLowerCase(), s[i].slice(k + 1).trim()]);
        }
        return out;
    }
    function setDecl(id, name, value) {
        var d = decls(id).filter(function (x) { return x[0] !== name; });
        if (value !== '' && value !== null && value !== undefined) d.push([name, String(value)]);
        N.setAttr(id, 'style', d.map(function (x) { return x[0] + ': ' + x[1]; }).join('; '));
    }
    var styleNames = ['display', 'visibility', 'color', 'backgroundColor', 'background', 'fontWeight', 'fontStyle',
        'textTransform', 'whiteSpace', 'listStyle', 'listStyleType', 'textAlign', 'width', 'height', 'margin',
        'padding', 'border', 'opacity', 'position', 'top', 'left', 'right', 'bottom', 'zIndex', 'overflow',
        'fontSize', 'fontFamily', 'cursor', 'transform', 'transition', 'float', 'clear', 'maxHeight', 'maxWidth',
        'minHeight', 'minWidth', 'lineHeight', 'textDecoration', 'verticalAlign', 'flex', 'gap'];
    function Style(id) { Object.defineProperty(this, '_id', { value: id }); }
    styleNames.forEach(function (js) {
        var css = cssName(js);
        Object.defineProperty(Style.prototype, js, {
            get: function () {
                var d = decls(this._id);
                for (var i = 0; i < d.length; i++) if (d[i][0] === css) return d[i][1];
                return '';
            },
            set: function (v) { setDecl(this._id, css, v); }
        });
    });
    Style.prototype.setProperty = function (n, v) { setDecl(this._id, String(n).toLowerCase(), v); };
    Style.prototype.removeProperty = function (n) { setDecl(this._id, String(n).toLowerCase(), ''); };
    Style.prototype.getPropertyValue = function (n) {
        var d = decls(this._id), k = String(n).toLowerCase();
        for (var i = 0; i < d.length; i++) if (d[i][0] === k) return d[i][1];
        return '';
    };
    getter(Style.prototype, 'cssText', function () { return str(N.attr(this._id, 'style')); },
        function (v) { N.setAttr(this._id, 'style', str(v)); });
    getter(EP, 'style', function () { return new Style(this._id); }, function (v) { N.setAttr(this._id, 'style', str(v)); });
    ['click', 'load', 'change', 'input', 'submit', 'keydown', 'keyup', 'mouseover', 'mouseout', 'focus', 'blur'].forEach(function (t) {
        var key = 'on' + t;
        getter(EP, key, function () { var l = (listeners[this._id] || {})['ÿ' + t]; return l ? l[0] : null; },
            function (fn) {
                var m = listeners[this._id] || (listeners[this._id] = {});
                m['ÿ' + t] = typeof fn === 'function' ? [fn] : [];
                if (t === 'click' && typeof fn === 'function') N.listen(this._id);
            });
    });

    // events
    function Event(type, init) {
        init = init || {};
        this.type = String(type);
        this.bubbles = !!init.bubbles;
        this.cancelable = !!init.cancelable;
        this.defaultPrevented = false;
        this.target = null;
        this.currentTarget = null;
        this.timeStamp = Date.now();
        this.detail = init.detail === undefined ? null : init.detail;
        this._stop = false;
    }
    Event.prototype.preventDefault = function () { if (this.cancelable) this.defaultPrevented = true; };
    Event.prototype.stopPropagation = function () { this._stop = true; };
    Event.prototype.stopImmediatePropagation = function () { this._stop = true; this._now = true; };
    function CustomEvent(type, init) { Event.call(this, type, init); }
    CustomEvent.prototype = Object.create(Event.prototype);

    function callAll(list, self, ev) {
        list = list.slice();
        for (var i = 0; i < list.length && !ev._now; i++) {
            try {
                if (typeof list[i] === 'function') list[i].call(self, ev); else list[i].handleEvent(ev);
            } catch (e) { N.error(String(e)); }
        }
    }
    function inline(id, type) {
        var code = N.attr(id, 'on' + type);
        if (code === null) return null;
        try { return new Function('event', code); } catch (e) { N.error(String(e)); return null; }
    }
    // Sends `ev` to node `id` and up through its parents; false if a handler prevented the default.
    function dispatch(id, ev) {
        if (typeof ev === 'string') ev = new Event(ev, { bubbles: true, cancelable: true });
        ev.target = wrap(id);
        var path = [], p = id;
        while (p >= 0) {
            path.push(p);
            if (p === 0) break;
            p = N.parent(p);
        }
        for (var i = 0; i < path.length && !ev._stop; i++) {
            var node = wrap(path[i]), m = listeners[path[i]] || {};
            ev.currentTarget = node;
            var own = (m['ÿ' + ev.type] || []).slice(), f = inline(path[i], ev.type);
            if (f && own.length === 0) own.push(f);
            callAll(own.concat(m[ev.type] || []), node, ev);
            if (!ev.bubbles) break;
        }
        if (!ev._stop && ev.bubbles && path[path.length - 1] === 0) {
            ev.currentTarget = g;
            callAll(winListeners[ev.type] || [], g, ev);
        }
        return !ev.defaultPrevented;
    }
    g.__click = function (id) { return dispatch(id, new Event('click', { bubbles: true, cancelable: true })); };
    g.__loaded = function () {
        document.readyState = 'interactive';
        dispatch(0, new Event('DOMContentLoaded', { bubbles: true }));
        document.readyState = 'complete';
        var ev = new Event('load');
        ev.target = document;
        callAll(winListeners.load || [], g, ev);
        if (typeof g.onload === 'function') callAll([g.onload], g, ev);
    };

    // the document
    DP.getElementById = function (s) { return wrap(N.byId(String(s))); };
    DP.querySelector = EP.querySelector;
    DP.querySelectorAll = EP.querySelectorAll;
    DP.getElementsByTagName = EP.getElementsByTagName;
    DP.getElementsByClassName = EP.getElementsByClassName;
    DP.getElementsByName = function (n) { return wrapAll(N.select(0, '[name="' + String(n).replace(/"/g, '') + '"]', false)); };
    DP.createElement = function (t) { return wrap(N.create(String(t).toLowerCase())); };
    DP.createElementNS = function (ns, t) { return wrap(N.create(String(t).toLowerCase())); };
    DP.createTextNode = function (s) { return wrap(N.createText(str(s))); };
    DP.createComment = function () { return wrap(N.createText('')); };
    DP.createDocumentFragment = function () { return wrap(N.create('#fragment')); };
    DP.createEvent = function () { var e = new Event(''); e.initEvent = function (t, b, c) { e.type = t; e.bubbles = b; e.cancelable = c; }; return e; };
    DP.write = function () { N.write(Array.prototype.join.call(arguments, '')); };
    DP.writeln = function () { N.write(Array.prototype.join.call(arguments, '') + '\n'); };
    DP.open = DP.close = function () {};
    DP.hasFocus = function () { return true; };
    getter(DP, 'documentElement', function () { return wrap(N.select(0, 'html', true)[0]); });
    getter(DP, 'body', function () { return wrap(N.select(0, 'body', true)[0]); });
    getter(DP, 'head', function () { return wrap(N.select(0, 'head', true)[0]); });
    getter(DP, 'title', function () { var t = N.select(0, 'title', true)[0]; return t === undefined ? '' : N.text(t).trim(); },
        function (v) {
            var t = N.select(0, 'title', true)[0];
            if (t === undefined) { t = N.create('title'); var h = N.select(0, 'head', true)[0]; N.insert(h === undefined ? 0 : h, t, -1); }
            N.setText(t, str(v));
        });
    getter(DP, 'links', function () { return wrapAll(N.select(0, 'a[href]', false)); });
    getter(DP, 'forms', function () { return wrapAll(N.select(0, 'form', false)); });
    getter(DP, 'images', function () { return wrapAll(N.select(0, 'img', false)); });
    getter(DP, 'scripts', function () { return wrapAll(N.select(0, 'script', false)); });
    getter(DP, 'URL', function () { return N.url(); });
    getter(DP, 'domain', function () { return location.hostname; });
    getter(DP, 'currentScript', function () { return wrap(N.current()); });
    var cookies = {};
    getter(DP, 'cookie', function () {
        return Object.keys(cookies).map(function (k) { return k + '=' + cookies[k]; }).join('; ');
    }, function (v) {
        var kv = str(v).split(';')[0], k = kv.indexOf('=');
        if (k > 0) cookies[kv.slice(0, k).trim()] = kv.slice(k + 1).trim();
    });
    var document = wrap(0);
    document.readyState = 'loading';
    document.referrer = '';
    document.characterSet = 'UTF-8';
    document.compatMode = 'CSS1Compat';
    document.visibilityState = 'visible';
    document.hidden = false;
    document.defaultView = g;

    // the window
    function store() {
        var d = {};
        return {
            getItem: function (k) { return Object.prototype.hasOwnProperty.call(d, k) ? d[k] : null; },
            setItem: function (k, v) { d[String(k)] = String(v); },
            removeItem: function (k) { delete d[k]; },
            clear: function () { d = {}; },
            key: function (i) { return Object.keys(d)[i] || null; },
            get length() { return Object.keys(d).length; }
        };
    }
    var timers = {};
    function timer(fn, ms, args, repeat) {
        if (typeof fn === 'string') { var code = fn; fn = function () { (0, eval)(code); }; }
        if (typeof fn !== 'function') return 0;
        var id = N.timer(+ms || 0, repeat);
        timers[id] = function () { fn.apply(g, args); };
        return id;
    }
    g.__timer = function (id, last) {
        var f = timers[id];
        if (last) delete timers[id];
        if (f) { try { f(); } catch (e) { N.error(String(e)); } }
    };
    var loc = {};
    ['href', 'protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'].forEach(function (k) {
        getter(loc, k, function () { return N.urlPart(k); }, function (v) {
            if (k === 'href') N.navigate(N.resolve(str(v)));
            else if (k === 'hash') N.setHash(str(v));
        });
    });
    loc.assign = loc.replace = function (u) { N.navigate(N.resolve(str(u))); };
    loc.reload = function () { N.navigate(N.url()); };
    loc.toString = function () { return N.url(); };
    var props = {
        window: g, self: g, top: g, parent: g, frames: g, globalThis: g,
        document: document, location: loc,
        Node: Node, Element: Element, HTMLElement: HTMLElement, Text: Text, Document: Document,
        HTMLDocument: Document, Event: Event, CustomEvent: CustomEvent,
        MouseEvent: Event, KeyboardEvent: Event, UIEvent: Event,
        navigator: { userAgent: 'Mozilla/5.0 (Almanac; text) Browser/1.2', language: 'en', languages: ['en'],
            onLine: true, platform: 'Almanac', cookieEnabled: true, vendor: '' },
        screen: { width: 240, height: 320, availWidth: 240, availHeight: 320, colorDepth: 1 },
        innerWidth: 240, innerHeight: 240, outerWidth: 240, outerHeight: 320, devicePixelRatio: 1,
        scrollX: 0, scrollY: 0, pageXOffset: 0, pageYOffset: 0,
        history: { length: 1, state: null, back: function () { N.history(-1); }, forward: function () { N.history(1); },
            go: function (n) { N.history(+n || 0); }, pushState: function () {}, replaceState: function () {} },
        localStorage: store(), sessionStorage: store(),
        console: (function () {
            var c = {}, f = function () { N.log(Array.prototype.map.call(arguments, str).join(' ')); };
            ['log', 'info', 'warn', 'error', 'debug', 'trace', 'dir', 'table', 'group', 'groupEnd', 'time', 'timeEnd', 'assert'].forEach(function (k) { c[k] = f; });
            return c;
        })(),
        alert: function (m) { N.alert(str(m)); },
        confirm: function (m) { return N.confirm(str(m)); },
        prompt: function (m, d) { return N.prompt(str(m), str(d)); },
        setTimeout: function (f, ms) { return timer(f, ms, Array.prototype.slice.call(arguments, 2), false); },
        setInterval: function (f, ms) { return timer(f, ms, Array.prototype.slice.call(arguments, 2), true); },
        clearTimeout: function (id) { delete timers[id]; N.clearTimer(+id || 0); },
        requestAnimationFrame: function (f) { return timer(function () { f(Date.now()); }, 16, [], false); },
        requestIdleCallback: function (f) { return timer(function () { f({ didTimeout: false, timeRemaining: function () { return 10; } }); }, 1, [], false); },
        queueMicrotask: function (f) { timer(f, 0, [], false); },
        addEventListener: function (type, fn) {
            var l = winListeners[type] || (winListeners[type] = []);
            if (l.indexOf(fn) < 0) l.push(fn);
        },
        removeEventListener: function (type, fn) {
            var l = winListeners[type];
            if (l && l.indexOf(fn) >= 0) l.splice(l.indexOf(fn), 1);
        },
        dispatchEvent: function (ev) { callAll(winListeners[ev.type] || [], g, ev); return !ev.defaultPrevented; },
        getComputedStyle: function (el) { return el.style; },
        matchMedia: function (q) {
            return { matches: N.media(str(q)), media: str(q), addListener: function () {}, removeListener: function () {},
                addEventListener: function () {}, removeEventListener: function () {} };
        },
        scrollTo: function () {}, scrollBy: function () {}, scroll: function () {}, focus: function () {},
        blur: function () {}, print: function () {}, open: function (u) { if (u) N.navigate(N.resolve(str(u))); return null; },
        close: function () {}, postMessage: function () {},
        atob: function (s) { return N.atob(str(s)); }, btoa: function (s) { return N.btoa(str(s)); }
    };
    props.clearInterval = props.clearTimeout;
    props.cancelAnimationFrame = props.clearTimeout;
    props.cancelIdleCallback = props.clearTimeout;
    for (var k in props) g[k] = props[k];
    Object.defineProperty(g, '__n', { enumerable: false });
})(this);
