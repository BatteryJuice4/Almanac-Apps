//! Filling in and sending web forms (webtext's `form`): a tap on a control in the page
//! (`f:FORM.FIELD`) edits that field with the system's dialogs; a search box (one text
//! field) asks for its text and sends at once; other forms list their fields to change
//! until one of their buttons (or Send) sends them.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use pda::ctl;
use pda::dialog::{self, Input};
use pda::net::Request;
use pda::AlertKind;
use webtext::form::{self, Kind};
use webtext::url;

use super::{Browser, Loading, Nav, BODY_MAX, VIEW};

const TEXT_MAX: usize = 2000;

impl Browser {
    /// A control in the page was tapped: its target's "FORM.FIELD".
    pub(crate) fn form_tap(&mut self, target: &str) {
        let mut it = target.split('.');
        let (Some(fi), Some(ii)) = (it.next().and_then(|v| v.parse::<usize>().ok()), it.next().and_then(|v| v.parse::<usize>().ok())) else {
            return;
        };
        let Some(f) = self.page.doc.forms.get(fi) else { return };
        let Some(kind) = f.fields.get(ii).map(|x| x.kind) else { return };
        if kind == Kind::Submit {
            return self.form_send(fi, Some(ii));
        }
        if f.single_text() == Some(ii) {
            // a search box: its text, then off it goes
            if self.edit_field(fi, ii) {
                let pressed = self.page.doc.forms[fi].first_submit();
                self.form_send(fi, pressed);
            }
            return;
        }
        self.edit_field(fi, ii);
        self.form_list(fi);
    }

    /// The form's fields to change, until it is sent or put away.
    fn form_list(&mut self, fi: usize) {
        loop {
            let f = &self.page.doc.forms[fi];
            let mut items: Vec<String> = Vec::new();
            let mut which: Vec<usize> = Vec::new();
            for (i, x) in f.visible() {
                items.push(form::line(x));
                which.push(i);
            }
            let send_item = f.first_submit().is_none();
            if send_item {
                items.push(String::from("> Send"));
            }
            let Some(k) = dialog::choose("Form", &items, None) else { return };
            if k >= which.len() {
                return self.form_send(fi, None);
            }
            let i = which[k];
            if self.page.doc.forms[fi].fields[i].kind == Kind::Submit {
                return self.form_send(fi, Some(i));
            }
            self.edit_field(fi, i);
        }
    }

    /// Changes one field with a dialog; whether it was changed (not cancelled).
    fn edit_field(&mut self, fi: usize, ii: usize) -> bool {
        let f = &self.page.doc.forms[fi];
        let x = &f.fields[ii];
        let label = form::short(&x.label, 40);
        let done = match x.kind {
            Kind::Text | Kind::Area | Kind::Password => {
                let input = if x.kind == Kind::Password { Input::Password } else { Input::Text };
                match dialog::prompt("Form", &label, &x.value, input, TEXT_MAX) {
                    Some(v) => {
                        self.page.doc.forms[fi].fields[ii].value = v;
                        true
                    }
                    None => false,
                }
            }
            Kind::Check => {
                let c = &mut self.page.doc.forms[fi].fields[ii];
                c.checked = !c.checked;
                true
            }
            Kind::Radio => {
                // the buttons of its name, to choose one
                let group: Vec<usize> = f.fields.iter().enumerate().filter(|(_, r)| r.kind == Kind::Radio && r.name == x.name).map(|(i, _)| i).collect();
                let names: Vec<String> = group.iter().map(|&i| form::short(&f.fields[i].label, 32)).collect();
                let sel = group.iter().position(|&i| f.fields[i].checked);
                match dialog::choose(&label, &names, sel.or(group.iter().position(|&i| i == ii))) {
                    Some(k) => {
                        self.page.doc.forms[fi].choose_radio(group[k]);
                        for &i in &group {
                            self.page.doc.refresh_control(fi, i);
                        }
                        true
                    }
                    None => false,
                }
            }
            Kind::Select => {
                let names: Vec<String> = x.options.iter().map(|o| form::short(&o.0, 32)).collect();
                let sel = x.options.iter().position(|o| o.1 == x.value);
                match dialog::choose(&label, &names, sel) {
                    Some(k) => {
                        let v = x.options[k].1.clone();
                        self.page.doc.forms[fi].fields[ii].value = v;
                        true
                    }
                    None => false,
                }
            }
            Kind::Submit | Kind::Hidden => false,
        };
        if done && self.page.doc.refresh_control(fi, ii) {
            // the page shows the new value; it stays where it was scrolled
            let top = ctl::value(VIEW).unwrap_or(0);
            let _ = ctl::set_long_text(VIEW, &self.page.doc.part_text(self.page.part));
            let _ = ctl::set_value(VIEW, top);
            ctl::draw(VIEW);
        }
        done
    }

    /// Sends form `fi` as button `pressed` (None: as Enter would).
    pub(crate) fn form_send(&mut self, fi: usize, pressed: Option<usize>) {
        let f = &self.page.doc.forms[fi];
        let (u, body) = f.submission(pressed);
        if !matches!(url::scheme(&u).as_deref(), Some("http" | "https")) {
            dialog::status(Some("This form cannot be sent from here."), 0);
            return;
        }
        let secret = f.fields.iter().any(|x| x.kind == Kind::Password && !x.value.is_empty());
        if secret && u.starts_with("http://") {
            let ask = "This form sends a password without encryption (http). Anyone on the network could read it.";
            if pda::alert(AlertKind::Confirm, "Send the form?", ask, "Send|Cancel") != Some(0) {
                return;
            }
        }
        self.stop();
        let sent = match &body {
            Some(b) => Request::new("POST", &u)
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(b.as_bytes())
                .max_bytes(BODY_MAX)
                .send(),
            None => Request::get(&u).max_bytes(BODY_MAX).send(),
        };
        match sent {
            Ok(id) => {
                self.loading = Some((Loading::Web(id), u.to_string(), Nav::New));
                self.status(if body.is_some() { "Sending..." } else { "Loading..." });
            }
            Err(e) => self.refused(&u, e, Nav::New),
        }
    }
}
