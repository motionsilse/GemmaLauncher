use crate::{
    engine::{self, DEFAULT_GPT},
    lang::NAMES,
    paint::*,
    state::{Action as A, Filter, Page, State, Update},
    update,
};
use std::cell::RefCell;
struct Ui<'a> {
    v: &'a State,
    p: &'a Paint,
    w: i32,
    h: i32,
    side: i32,
    hits: RefCell<Vec<(Rect, A)>>,
}
pub fn render(v: &mut State, p: &Paint) {
    let (w, h) = p.size();
    let side = (w * 31 / 100).clamp(265, 360);
    v.capacity = ((h - 264) / 49).max(3) as usize;
    v.scroll = v.scroll.min(v.list().len().saturating_sub(v.capacity));
    let mut hits = std::mem::take(&mut v.hits);
    hits.clear();
    let u = Ui {
        v,
        p,
        w,
        h,
        side,
        hits: RefCell::new(hits),
    };
    p.rect(Rect(0, 0, w, h), 0, WHITE);
    u.nav();
    match v.page {
        Page::Local => {
            u.library();
            u.local()
        }
        Page::Chat => u.chat(),
        Page::Settings => u.settings(),
    }
    u.footer();
    if let Some((msg, _, error)) = &v.toast {
        let (_, text_h) = p.measure(408, msg, 14);
        let height = (text_h + 24).max(52);
        let r = Rect((w - 500) / 2, h - 46 - height, 500, height);
        let center_y = r.1 + height / 2;
        p.rect(r, 10, if *error { RED } else { INK });
        p.icon(
            if *error { Icon::Info } else { Icon::Check },
            r.0 + 16,
            center_y - 10,
            20,
            WHITE,
        );
        p.paragraph(
            Rect(r.0 + 46, center_y - text_h / 2, 408, text_h + 2),
            msg,
            14,
            WHITE,
        );
        p.icon(Icon::Close, r.0 + 464, center_y - 8, 16, WHITE);
        u.hit(r, A::CloseMessage);
    }
    if let Some(a) = v.focus {
        for (r, b) in u.hits.borrow().iter() {
            if *b == a {
                let Rect(x, y, w, h) = r.inset(1);
                for r in [
                    Rect(x, y, w, 2),
                    Rect(x, y + h - 2, w, 2),
                    Rect(x, y, 2, h),
                    Rect(x + w - 2, y, 2, h),
                ] {
                    p.rect(r, 0, 0x1844af)
                }
            }
        }
    }
    if let Some(a) = v.tooltip
        && v.press.is_none()
        && v.toast.is_none()
        && let Some((r, _)) = u.hits.borrow().iter().find(|(_, action)| *action == a)
        && let Some(text) = v.help(a)
    {
        let (tw, th) = p.measure(405, &text, 14);
        let width = tw + 28;
        let height = th + 20;
        let x = (r.0 + (r.2 - width) / 2).clamp(12, (w - width - 12).max(12));
        let y = if r.1 + r.3 + height + 12 < h {
            r.1 + r.3 + 7
        } else {
            r.1 - height - 7
        };
        p.rect(Rect(x, y, width, height), 8, INK);
        p.paragraph(Rect(x + 13, y + 10, tw + 2, th + 2), &text, 14, WHITE);
    }
    v.hits = u.hits.into_inner();
}
fn family(i: usize) -> (Icon, Color, Color) {
    match i {
        0 | 1 => (Icon::Bubble, 0x3059d6, 0xdde8ff),
        2 | 3 => (Icon::Bolt, 0x7852cc, 0xede5ff),
        4 => (Icon::Stack, 0x925d24, 0xffeed5),
        5 | 6 => (Icon::Globe, 0x087c68, 0xd7f4ed),
        7 | 8 => (Icon::Book, 0xb44e35, 0xffe7dd),
        _ => (Icon::Chip, 0x526178, 0xe1e8f2),
    }
}
impl Ui<'_> {
    fn t(&self, key: &str) -> &str {
        self.v.l.t(key)
    }
    fn hit(&self, r: Rect, a: A) {
        self.hits.borrow_mut().push((r, a))
    }
    fn shade(&self, a: A, base: Color) -> Color {
        if self.v.press == Some(a) {
            0xd5e1ff
        } else if self.v.hover == Some(a) {
            0xeaf0fb
        } else {
            base
        }
    }
    fn button(&self, r: Rect, a: A, text: &str, icon: Icon, accent: Color) {
        let Rect(x, y, w, h) = r;
        let p = self.p;
        let fill = if accent == WHITE {
            self.shade(a, WHITE)
        } else if self.v.press == Some(a) {
            INK
        } else if self.v.hover == Some(a) && accent == BLUE {
            0x2444bd
        } else {
            accent
        };
        let fg = if accent == WHITE { INK } else { WHITE };
        p.panel(r, 9, fill, if accent == WHITE { LINE } else { fill });
        p.icon(icon, x + 14, y + (h - 17) / 2, 17, fg);
        p.center(Rect(x + 32, y, w - 40, h), text, 14, true, fg);
        self.hit(r, a)
    }
    fn icon(&self, r: Rect, a: A, icon: Icon, c: Color) {
        if self.v.hover == Some(a) {
            self.p.rect(r, 7, self.shade(a, SOFT))
        }
        self.p
            .icon(icon, r.0 + (r.2 - 18) / 2, r.1 + (r.3 - 18) / 2, 18, c);
        self.hit(r, a)
    }
    fn nav(&self) {
        let p = self.p;
        p.rect(Rect(24, 15, 36, 36), 10, BLUE);
        p.icon(Icon::Cat, 29, 19, 26, WHITE);
        p.text(Rect(71, 0, 138, 65), "Cat Loader", 22, true, INK);
        let name = NAMES[self.v.l.idx];
        let language_width = (p.measure(240, name, 14).0 + 74).max(120);
        let right = self.w - if self.w >= 980 { 34 } else { 22 };
        let language = Rect(right - language_width, 14, language_width, 38);
        let settings_width = (p.measure(240, self.t("settings.title"), 14).0 + 56).max(94);
        let settings = Rect(language.0 - 12 - settings_width, 12, settings_width, 42);
        let tabs_end = settings.0 - 10;
        let offset = (self.side + 14).min(tabs_end - 380).max(208);
        let width = ((tabs_end - offset) / 2).min(212);
        for (i, (page, key, icon)) in [
            (Page::Local, "loader.local", Icon::Local),
            (Page::Chat, "loader.chat", Icon::Cloud),
        ]
        .into_iter()
        .enumerate()
        {
            let x = offset + i as i32 * width;
            let label = if page == Page::Chat && self.t(key).chars().count() > 15 && width < 202 {
                "ChatGPT"
            } else {
                self.t(key)
            };
            let a = A::Nav(page);
            let r = Rect(x, 10, width - 4, 46);
            let active = self.v.page == page;
            if self.v.hover == Some(a) {
                p.rect(r, 8, self.shade(a, BG))
            }
            let fg = if active { BLUE } else { MUTED };
            p.icon(icon, x + 15, 23, 20, fg);
            p.text(Rect(x + 45, 10, width - 50, 46), label, 15, true, fg);
            if active {
                p.rect(Rect(x + 10, 62, width - 25, 3), 1, BLUE)
            }
            self.hit(r, a);
        }
        let a = A::Nav(Page::Settings);
        let r = settings;
        p.rect(
            r,
            8,
            self.shade(
                a,
                if self.v.page == Page::Settings {
                    SOFT
                } else {
                    WHITE
                },
            ),
        );
        p.icon(
            Icon::Gear,
            r.0 + 10,
            23,
            20,
            if self.v.page == Page::Settings {
                BLUE
            } else {
                MUTED
            },
        );
        p.text(
            Rect(r.0 + 39, 10, r.2 - 45, 46),
            self.t("settings.title"),
            14,
            true,
            if self.v.page == Page::Settings {
                BLUE
            } else {
                MUTED
            },
        );
        if matches!(self.v.update, Update::Available(_) | Update::Ready(_)) {
            p.rect(Rect(r.0 + 26, 19, 8, 8), 4, BLUE)
        }
        self.hit(r, a);
        let a = A::HeaderLanguage;
        let Rect(x, y, w, h) = language;
        let border = if self.v.hover == Some(a) { BLUE } else { LINE };
        p.panel(language, 8, self.shade(a, WHITE), border);
        p.icon(Icon::Globe, x + 12, y + 10, 18, MUTED);
        p.center(Rect(x + 34, y, w - 64, h), name, 14, true, INK);
        p.icon(Icon::Down, x + w - 25, y + 12, 14, MUTED);
        self.hit(language, a);
        p.rect(Rect(0, 65, self.w, 1), 0, LINE);
    }
    fn footer(&self) {
        let p = self.p;
        let y = self.h - 39;
        p.rect(Rect(0, y, self.w, 39), 0, BG);
        p.rect(Rect(0, y, self.w, 1), 0, LINE);
        let width = ((self.w - 200) / 2).min(250);
        for (i, (page, title, s)) in [
            (Page::Local, self.t("loader.local"), &self.v.local),
            (Page::Chat, "ChatGPT", &self.v.chat),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 24 + i as i32 * width;
            let a = A::Nav(page);
            p.rect(
                Rect(x, y + 16, 8, 8),
                4,
                if s.ready {
                    GREEN
                } else if s.busy() {
                    BLUE
                } else {
                    0x91a0b5
                },
            );
            let state = self.t(if s.ready {
                "status.running"
            } else if s.busy() {
                "status.preparing"
            } else {
                "account.serverOff"
            });
            p.text(
                Rect(x + 17, y, width - 24, 39),
                &format!("{title}  ·  {state}"),
                13,
                false,
                if self.v.hover == Some(a) { BLUE } else { MUTED },
            );
            self.hit(Rect(x - 7, y, width - 4, 38), a);
        }
        if matches!(self.v.update, Update::Available(_) | Update::Ready(_)) {
            let r = Rect(width * 2 + 20, y, self.w - width * 2 - 207, 39);
            p.center(r, &self.v.update.label(&self.v.l), 13, true, BLUE);
            self.hit(r, A::Nav(Page::Settings));
        }
        let label = format!("v{}  ·  Rust", update::VERSION);
        p.center(Rect(self.w - 193, y, 190, 39), &label, 13, false, MUTED);
        self.hit(Rect(self.w - 193, y, 190, 39), A::Nav(Page::Settings));
    }
    fn library(&self) {
        let (p, v, w) = (self.p, self.v, self.side);
        p.rect(Rect(0, 66, w, self.h - 105), 0, BG);
        p.rect(Rect(w - 1, 66, 1, self.h - 105), 0, LINE);
        let list = v.list();
        p.text(
            Rect(23, 79, w - 98, 37),
            &format!("{}   {}", self.t("library.models"), list.len()),
            18,
            true,
            INK,
        );
        if list.len() > v.capacity {
            if v.scroll > 0 {
                self.icon(Rect(w - 76, 78, 34, 37), A::Scroll(-1), Icon::Up, MUTED);
            }
            if v.scroll + v.capacity < list.len() {
                self.icon(Rect(w - 42, 78, 34, 37), A::Scroll(1), Icon::Down, MUTED);
            }
        }
        let bw = (w - 38) / 3;
        for (i, (f, key)) in [
            (Filter::All, "option.all"),
            (Filter::Installed, "installed"),
            (Filter::Pins, "pins"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect(16 + i as i32 * (bw + 2), 121, bw, 34);
            let a = A::Filter(f);
            let active = v.filter == f;
            p.rect(r, 8, self.shade(a, if active { 0xdfe8ff } else { BG }));
            p.center(
                r,
                self.t(key),
                13,
                active,
                if active { BLUE } else { MUTED },
            );
            self.hit(r, a)
        }
        if list.is_empty() {
            p.paragraph(Rect(26, 193, w - 50, 85), self.t("empty"), 15, MUTED)
        }
        let step = ((self.h - 264) / v.capacity as i32).min(76);
        for (idx, &i) in list.iter().skip(v.scroll).take(v.capacity).enumerate() {
            let m = &v.catalog.models[i];
            let r = Rect(12, 166 + step * idx as i32, w - 25, step - 4);
            let y = r.1 + (r.3 - 40) / 2;
            let selected = i == v.selected;
            let a = A::Select(i);
            let bg = if selected { SOFT } else { self.shade(a, BG) };
            p.rect(r, 10, bg);
            let (icon, fg, tint) = family(i);
            p.rect(
                Rect(24, y + 2, 36, 36),
                10,
                if selected { WHITE } else { tint },
            );
            p.icon(icon, 32, y + 10, 20, fg);
            let name = if m.anis() {
                "ANIS Trans"
            } else if w < 335 {
                match i {
                    0 => "Gemma Sub · E2B",
                    1 => "Gemma Sub · E4B",
                    2 => "Unsloth QAT · E2B",
                    3 => "Unsloth QAT · E4B",
                    4 => "Gemma 4 · 12B",
                    _ => &m.display_name,
                }
            } else if i == 4 {
                "Gemma 4 · 12B StyleTune"
            } else {
                &m.display_name
            };
            p.text(
                Rect(71, y - 3, w - 101, 23),
                name,
                if w < 310 { 14 } else { 15 },
                true,
                if selected { 0x2545b2 } else { INK },
            );
            let mut offset = 71;
            if v.prefs.pinned.contains(&m.id) {
                p.icon(Icon::Star, offset, y + 25, 13, BLUE);
                offset += 18
            }
            let size = format!("{:.2} GB", m.gb());
            p.text(Rect(offset, y + 21, 59, 21), &size, 13, false, MUTED);
            if v.installed[i] {
                p.icon(Icon::Check, offset + 64, y + 25, 14, GREEN);
                p.text(
                    Rect(offset + 82, y + 21, w - offset - 94, 21),
                    self.t("installed"),
                    12,
                    true,
                    GREEN,
                );
            }
            if selected {
                p.rect(Rect(12, y + 3, 3, 34), 2, BLUE);
            }
            if !v.local.busy() {
                self.hit(r, a)
            }
        }
        if list.len() > v.capacity {
            let len = step * v.capacity as i32;
            let thumb = (len * v.capacity as i32 / list.len() as i32).max(28);
            p.rect(
                Rect(
                    w - 7,
                    166 + (len - thumb) * v.scroll as i32 / (list.len() - v.capacity) as i32,
                    3,
                    thumb,
                ),
                2,
                0xc3cddd,
            );
        }
        if !v.local.busy() {
            self.button(
                Rect(17, self.h - 91, w - 35, 42),
                A::Add,
                self.t("files.add"),
                Icon::Plus,
                WHITE,
            )
        }
    }
    fn control(&self, r: Rect, label: &str, value: &str, a: A, enabled: bool) {
        let p = self.p;
        let Rect(x, y, w, _) = r;
        p.text(Rect(x, y, w - 22, 21), label, 14, true, INK);
        let (tw, _) = p.measure(w - 22, label, 14);
        p.icon(
            Icon::Info,
            x + (tw + 11).min(w - 18),
            y + 4,
            14,
            if self.v.hover == Some(a) { BLUE } else { MUTED },
        );
        let boxr = Rect(x, y + 26, w, 40);
        p.panel(
            boxr,
            8,
            if enabled { self.shade(a, WHITE) } else { BG },
            if self.v.hover == Some(a) && enabled {
                BLUE
            } else {
                0xd5dce9
            },
        );
        p.text(
            Rect(x + 12, y + 26, w - 40, 40),
            value,
            14,
            true,
            if enabled { INK } else { MUTED },
        );
        if enabled {
            p.icon(Icon::Down, x + w - 28, y + 38, 15, MUTED);
        }
        self.hit(r, a)
    }
    fn local(&self) {
        let (p, v) = (self.p, self.v);
        let pad = if self.w >= 980 { 34 } else { 22 };
        let x = self.side + pad;
        let w = self.w - x - pad;
        let m = v.m();
        let opt = v.prefs.options(m);
        let short = self.h < 710;
        let y = if short { 79 } else { 93 };
        let installed = v.installed[v.selected];
        let busy = v.local.busy();
        let run = v.local.ready;
        let btn = if !installed && !busy || v.l.idx >= 5 {
            206
        } else if w < 590 {
            159
        } else {
            180
        };
        let name = if m.anis() {
            "ANIS Trans"
        } else {
            &m.display_name
        };
        p.text(
            Rect(x, y, w - btn - 8, 43),
            name,
            if w < 575 { 21 } else { 26 },
            true,
            INK,
        );
        let (action, ico, color) = if run {
            ("action.stop", Icon::Stop, RED)
        } else if busy {
            ("action.cancel", Icon::Close, RED)
        } else if installed {
            ("action.start", Icon::Play, BLUE)
        } else {
            ("action.download", Icon::Down, BLUE)
        };
        self.button(
            Rect(x + w - btn, y, btn, 46),
            A::Local,
            self.t(action),
            ico,
            color,
        );
        let msg = if busy {
            v.local.label(&v.l)
        } else {
            self.t(if installed {
                "library.filesReady"
            } else {
                "library.downloadNeeded"
            })
            .into()
        };
        let c = if run || !busy && installed {
            GREEN
        } else if busy {
            BLUE
        } else {
            MUTED
        };
        if v.checks.available.contains_key(&m.id) && !busy {
            self.button(
                Rect(x, y + 47, (w - 240).min(212), 30),
                A::Upgrade,
                self.t("modelUpgrade"),
                Icon::Down,
                BLUE,
            );
        } else {
            p.rect(Rect(x + 1, y + 58, 8, 8), 4, c);
            let label = if run && v.checks.available.contains_key(&m.id) {
                format!("{}   ·   {}", msg, self.t("modelUpgrade"))
            } else {
                msg
            };
            p.text(Rect(x + 17, y + 47, w - 260, 30), &label, 14, true, c);
        }
        let star = v.prefs.pinned.contains(&m.id);
        self.icon(
            Rect(x + w - 36, y + 47, 36, 32),
            A::Pin,
            Icon::Star,
            if star { BLUE } else { MUTED },
        );
        if star {
            p.rect(Rect(x + w - 21, y + 60, 6, 6), 3, BLUE)
        }
        let files = Rect(x + w - 186, y + 47, 146, 32);
        if v.hover == Some(A::Files) {
            p.rect(files, 7, SOFT)
        }
        p.icon(Icon::Folder, files.0 + 6, files.1 + 8, 16, MUTED);
        p.center(
            Rect(files.0 + 23, files.1, 102, 32),
            self.t("modelFiles"),
            13,
            true,
            MUTED,
        );
        p.icon(Icon::Down, files.0 + 126, files.1 + 9, 14, MUTED);
        self.hit(files, A::Files);
        if m.path.is_none() {
            self.icon(
                Rect(x + w - 226, y + 47, 36, 32),
                A::Source,
                Icon::Link,
                MUTED,
            )
        }
        let desc = if m.id.starts_with("hf-") {
            &m.source_url
        } else if m.path.is_some() {
            self.t("resources.linked")
        } else {
            self.t(&format!("{}.description", m.localization_prefix))
        };
        let desc_y = y + if short { 80 } else { 89 };
        let desc_h = if short {
            p.measure(w, desc, 14).1.clamp(41, 64)
        } else {
            64
        };
        p.paragraph(Rect(x, desc_y, w, desc_h), desc, 14, MUTED);
        let sy = desc_y + desc_h + if short { 7 } else { 6 };
        let items = [
            (Icon::Disk, self.t("storage"), m.gb()),
            (Icon::Ram, "RAM", m.resources.ram_max_gb),
            (Icon::Chip, "VRAM", m.resources.vram_max_gb),
        ];
        let rh = if short { 62 } else { 77 };
        p.rect(Rect(x, sy, w, rh), 12, BG);
        for (i, (icon, title, value)) in items.into_iter().enumerate() {
            let col = x + w * i as i32 / 3;
            let off = if w < 560 { 10 } else { 18 };
            if i > 0 {
                p.rect(Rect(col, sy + 15, 1, rh - 30), 0, LINE)
            }
            p.icon(icon, col + off, sy + rh / 2 - 10, 20, MUTED);
            p.text(
                Rect(col + off + 30, sy + rh / 2 - 23, w / 3 - off - 33, 20),
                title,
                13,
                false,
                MUTED,
            );
            let text = if value == 0. {
                "—".into()
            } else if i == 0 {
                format!("{value:.2} GB")
            } else {
                format!("≈ {value:.1} GB")
            };
            p.text(
                Rect(col + off + 30, sy + rh / 2 - 3, w / 3 - off - 33, 25),
                &text,
                16,
                true,
                INK,
            );
        }
        let sy = sy + rh + if short { 18 } else { 32 };
        if !m.anis() {
            let cw = if m.supports_mtp() { (w - 18) / 2 } else { w };
            self.control(
                Rect(x, sy, cw, 66),
                self.t("context"),
                &v.context_label(opt.context(m)),
                A::Context,
                !busy,
            );
            if m.supports_mtp() {
                self.control(
                    Rect(x + w - cw, sy, cw, 66),
                    "MTP",
                    if opt.no_mtp { "OFF" } else { self.t("mtpOn") },
                    A::Mtp,
                    !busy,
                );
            }
        } else {
            p.text(
                Rect(x, sy, w, 30),
                "ANIS Trans    ·    JA ↔ KO",
                18,
                true,
                INK,
            );
            p.paragraph(
                Rect(x, sy + 38, w, 51),
                if installed {
                    self.t("library.filesReady")
                } else {
                    self.t("anis.oauthDownloadHint")
                },
                14,
                MUTED,
            );
            self.button(
                Rect(x, sy + 88, 196, 40),
                A::License,
                self.t("source.license"),
                Icon::Link,
                WHITE,
            );
        }
        let api_y = if m.anis() {
            self.h - if short { 182 } else { 209 }
        } else {
            sy + if short { 100 } else { 128 }
        };
        self.api(x, api_y, w, false)
    }
    fn api(&self, x: i32, y: i32, w: i32, chat: bool) {
        let p = self.p;
        let v = self.v;
        p.rect(Rect(x, y, w, 1), 0, LINE);
        let gap = if self.h < 712 { 5 } else { 13 };
        p.text(
            Rect(x, y + gap, w - 188, 35),
            self.t("connection.title"),
            17,
            true,
            INK,
        );
        if !chat && v.local.ready && !v.m().anis() {
            self.button(
                Rect(x + w - 180, y + gap, 180, 35),
                A::Web,
                self.t("connection.web"),
                Icon::Link,
                WHITE,
            );
        }
        let label_width = if w < 570 { 120 } else { 135 };
        for (i, (key, text)) in [
            (
                "connection.api",
                if chat {
                    "http://127.0.0.1:8319/v1"
                } else {
                    "http://127.0.0.1:8080/v1"
                },
            ),
            (
                "account.model",
                if chat {
                    DEFAULT_GPT
                } else {
                    &v.m().api_model_id
                },
            ),
            ("account.key", "•••• •••• •••• ••••"),
        ]
        .into_iter()
        .take(if chat { 3 } else { 2 })
        .enumerate()
        {
            let row = Rect(x, y + gap + 40 + i as i32 * 44, w, 42);
            let a = A::Copy(i as u8);
            let active = i != 2 || v.chat.ready;
            if active && v.hover == Some(a) {
                p.rect(row, 8, self.shade(a, BG))
            }
            p.text(
                Rect(x, row.1, label_width - 6, 42),
                self.t(key),
                14,
                false,
                MUTED,
            );
            p.text(
                Rect(x + label_width, row.1, w - label_width - 43, 42),
                text,
                15,
                true,
                INK,
            );
            if active {
                p.icon(
                    Icon::Copy,
                    x + w - 28,
                    row.1 + 12,
                    18,
                    if v.hover == Some(a) { BLUE } else { MUTED },
                );
                self.hit(row, a)
            }
        }
    }
    fn chat(&self) {
        let p = self.p;
        let v = self.v;
        let w = (self.w - 104).min(835);
        let x = (self.w - w) / 2;
        p.icon(Icon::Cloud, x, 101, 30, BLUE);
        p.text(
            Rect(x + 45, 90, w - 60, 49),
            self.t("loader.chat"),
            26,
            true,
            INK,
        );
        p.paragraph(
            Rect(x, 146, w, 48),
            self.t("account.description"),
            16,
            MUTED,
        );
        let y = if self.h < 645 { 177 } else { 201 };
        p.rect(Rect(x, y, w, 137), 12, BG);
        p.text(
            Rect(x + 22, y + 14, w - 264, 36),
            self.t("account.accountHeading"),
            18,
            true,
            INK,
        );
        let msg = if v.chat.ready {
            self.t("account.serverRunning").into()
        } else if v.chat.busy() {
            v.chat.label(&v.l)
        } else if v.signed {
            self.t("account.saved").into()
        } else {
            self.t("account.noAccount").into()
        };
        p.text(
            Rect(x + 23, y + 51, w - 270, 36),
            &msg,
            15,
            true,
            if v.chat.ready { GREEN } else { MUTED },
        );
        if v.signed && !v.chat.busy() && !v.chat.ready {
            self.button(
                Rect(x + w - 248, y + 74, 227, 43),
                A::Logout,
                self.t("account.signOut"),
                Icon::Close,
                WHITE,
            );
        }
        let (action, key, icon, color) = if v.chat.busy() || v.chat.ready {
            if v.chat.ready {
                (A::Chat, "account.stop", Icon::Stop, RED)
            } else {
                (A::Chat, "action.cancelTask", Icon::Close, RED)
            }
        } else if v.signed {
            (A::Chat, "account.start", Icon::Play, BLUE)
        } else {
            (A::Login, "account.login", Icon::Link, BLUE)
        };
        self.button(
            Rect(x + w - 248, y + 19, 227, 45),
            action,
            self.t(key),
            icon,
            color,
        );
        p.text(
            Rect(x + 22, y + 91, w - 270, 29),
            &format!("CLIProxyAPI   v{}", engine::ROUTER),
            14,
            false,
            MUTED,
        );
        if v.chat.ready {
            self.button(
                Rect(x, y + 146, (w - 12) / 2, 38),
                A::Usage,
                self.t("account.usage"),
                Icon::Stack,
                WHITE,
            );
            self.button(
                Rect(x + (w + 12) / 2, y + 146, (w - 12) / 2, 38),
                A::Diagnostics,
                self.t("account.details"),
                Icon::Info,
                WHITE,
            );
        } else {
            p.paragraph(
                Rect(x, y + 144, w, 46),
                self.t(if v.signed {
                    "account.offHint"
                } else {
                    "account.firstUse"
                }),
                14,
                MUTED,
            );
        }
        self.api(x, y + 192, w, true);
    }
    fn settings(&self) {
        let v = self.v;
        let p = self.p;
        let w = (self.w - 100).min(850);
        let x = (self.w - w) / 2;
        p.text(
            Rect(x, 86, w - 443, 43),
            self.t("settings.title"),
            25,
            true,
            INK,
        );
        self.button(
            Rect(x + w - 424, 86, 168, 42),
            A::Notices,
            self.t("source.license"),
            Icon::Book,
            WHITE,
        );
        self.button(
            Rect(x + w - 244, 86, 244, 42),
            A::Logs,
            self.t("files.logs"),
            Icon::Folder,
            WHITE,
        );
        p.text(
            Rect(x, 132, w, 23),
            self.t("settings.autoSaved"),
            14,
            false,
            MUTED,
        );
        let y = 167;
        let step = ((self.h - y - 89) / 6).clamp(54, 76);
        let lang = if v.l.automatic {
            format!("{}  ·  {}", self.t("option.auto"), NAMES[v.l.idx])
        } else {
            NAMES[v.l.idx].into()
        };
        let update = v.update.label(&v.l);
        for (i, (key, a, value, toggle)) in [
            ("language.label", A::Language, lang, None),
            (
                "settings.closeToTray",
                A::Tray,
                String::new(),
                Some(!v.prefs.quit_on_close),
            ),
            (
                "settings.startWithWindows",
                A::Startup,
                String::new(),
                Some(v.startup),
            ),
            (
                "autoUpdate",
                A::Auto,
                String::new(),
                Some(v.prefs.auto_update),
            ),
            (
                "autoLlama",
                A::AutoLlama,
                String::new(),
                Some(!v.prefs.disable_llama_update),
            ),
            ("Cat Loader", A::Update, update, None),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect(x, y + step * i as i32, w, step - 1);
            if v.hover == Some(a) {
                p.rect(r, 8, self.shade(a, BG));
            }
            p.rect(Rect(x, r.1 + step - 1, w, 1), 0, LINE);
            let title = if a == A::Update {
                format!("Cat Loader    v{}", update::VERSION)
            } else if a == A::Auto {
                format!("Cat Loader  ·  {}", self.t(key))
            } else {
                self.t(key).into()
            };
            let left = if toggle.is_some() { w - 88 } else { w / 2 };
            p.text(Rect(x + 8, r.1, left - 10, r.3), &title, 15, true, INK);
            if a == A::AutoLlama {
                let (tw, _) = p.measure(left, &title, 16);
                p.icon(Icon::Info, x + tw + 24, r.1 + r.3 / 2 - 7, 14, MUTED);
            }
            if let Some(on) = toggle {
                let sx = x + w - 56;
                let sy = r.1 + r.3 / 2 - 12;
                p.rect(Rect(sx, sy, 44, 24), 12, if on { BLUE } else { 0x79869a });
                p.rect(Rect(sx + if on { 23 } else { 3 }, sy + 3, 18, 18), 9, WHITE);
            } else {
                p.text(
                    Rect(x + left + 8, r.1, w - left - 44, r.3),
                    &value,
                    14,
                    true,
                    BLUE,
                );
                p.icon(
                    if a == A::Update {
                        Icon::Next
                    } else {
                        Icon::Down
                    },
                    x + w - 28,
                    r.1 + r.3 / 2 - 8,
                    16,
                    MUTED,
                );
            }
            self.hit(r, a)
        }
        p.text(
            Rect(x + 8, y + step * 6 + 6, w - 15, 32),
            &format!(
                "llama.cpp  {}  ·  Vulkan x64       CLIProxyAPI  v{}",
                v.catalog.runtime.version,
                engine::ROUTER
            ),
            14,
            false,
            MUTED,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_and_settings_share_the_language_preference() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        assert_eq!(v.l.menu_index(), 0);
        let selected = v.selected;
        v.page = Page::Chat;
        for (index, &(code, _)) in crate::lang::PACKS.iter().enumerate() {
            v.change(A::HeaderLanguage, index + 1)?;
            assert_eq!(v.prefs.language, code);
            assert_eq!(v.l.menu_index(), index + 1);
            assert_eq!(NAMES[v.l.idx], NAMES[index]);
            assert_eq!(v.page, Page::Chat);
            assert_eq!(v.selected, selected);
        }
        let mut reopened = State::new(dir.path().to_owned())?;
        assert_eq!(reopened.l.menu_index(), NAMES.len());
        reopened.change(A::Language, 0)?;
        assert!(reopened.l.automatic);
        assert_eq!(reopened.l.menu_index(), 0);
        assert_eq!(reopened.l.idx, crate::lang::Lang::new("").idx);
        assert_eq!(State::new(dir.path().to_owned())?.prefs.language, "auto");
        Ok(())
    }
    #[test]
    fn llama_auto_update_is_separate_and_defaults_on() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        v.l = crate::lang::Lang::new("ko");
        assert!(!v.prefs.disable_llama_update);
        assert_eq!(
            v.help(A::AutoLlama).as_deref(),
            Some("최신 정식 버전으로 자동 업데이트합니다. 기본은 ON입니다.")
        );
        v.change(A::AutoLlama, 0)?;
        let reloaded = State::new(dir.path().to_owned())?;
        assert!(reloaded.prefs.disable_llama_update && reloaded.prefs.auto_update);
        Ok(())
    }
    #[test]
    fn settings_and_tips_follow_the_model() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        v.l = crate::lang::Lang::new("ko");
        let paint = Paint::new(870, 640, 1.)?;
        let mut supported = 0;
        for index in 0..v.catalog.models.len() {
            v.selected = index;
            render(&mut v, &paint);
            assert_eq!(v.hits.iter().any(|(_, a)| *a == A::Context), !v.m().anis());
            let mtp = v.m().supports_mtp();
            assert_eq!(v.hits.iter().any(|(_, a)| *a == A::Mtp), mtp);
            if mtp {
                supported += 1;
                assert!(!v.prefs.options(v.m()).no_mtp);
                assert_eq!(
                    v.help(A::Mtp).as_deref(),
                    Some("MTP는 출력 가속 기능입니다. 기본은 ON입니다.")
                );
                v.change(A::Mtp, 1)?;
                assert!(v.prefs.options(v.m()).no_mtp);
            }
            if !v.m().anis() {
                let default = format!("{}K", v.m().profile.default_context / 1024);
                assert!(v.help(A::Context).unwrap().contains(&default));
            }
        }
        assert_eq!(supported, 5);
        Ok(())
    }
    #[test]
    fn every_language_has_accessible_controls_at_all_sizes() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut v = State::new(dir.path().to_owned())?;
        for (width, height, scale) in [(870, 640, 1.), (1120, 756, 1.), (1520, 1080, 1.5)] {
            let paint = Paint::new(width, height, scale)?;
            let (w, h) = paint.size();
            for &(language, _) in crate::lang::PACKS {
                v.l = crate::lang::Lang::new(language);
                for key in [
                    "recycle",
                    "modelFiles",
                    "onlyDownload",
                    "external",
                    "model.deleteFiles",
                    "files.folder",
                    "library.remove",
                    "account.runningHint",
                    "update.available",
                ] {
                    assert_ne!(v.l.t(key), "—", "{language} {key}");
                }
                for page in [Page::Local, Page::Chat, Page::Settings] {
                    v.page = page;
                    v.chat.ready = page == Page::Chat;
                    render(&mut v, &paint);
                    let header: Vec<_> = v.hits.iter().filter(|(r, _)| r.1 < 65).collect();
                    assert_eq!(header.last().unwrap().1, A::HeaderLanguage);
                    assert!(
                        header.windows(2).all(|pair| {
                            let (left, right) = (pair[0].0, pair[1].0);
                            left.0 + left.2 <= right.0
                        }),
                        "{language} {page:?} {header:?}"
                    );
                    assert_eq!(
                        v.hits.iter().any(|(_, a)| *a == A::Language),
                        page == Page::Settings
                    );
                    let primary = match page {
                        Page::Local => A::Local,
                        Page::Chat => A::Chat,
                        Page::Settings => A::Auto,
                    };
                    assert!(v.hits.iter().any(|x| x.1 == primary));
                    if page == Page::Chat {
                        for a in [A::Usage, A::Diagnostics] {
                            assert!(v.hits.iter().any(|x| x.1 == a));
                        }
                    }
                    if page == Page::Settings {
                        let button = |action| v.hits.iter().find(|(_, a)| *a == action).unwrap().0;
                        let notices = button(A::Notices);
                        assert!(notices.0 + notices.2 <= button(A::Logs).0);
                        let label = v.l.t("source.license");
                        assert_ne!(label, "—");
                        assert!(
                            paint.measure(notices.2 - 40, label, 14).1 < 30,
                            "{language}"
                        );
                        v.tooltip = Some(A::AutoLlama);
                        render(&mut v, &paint);
                        let (tw, th) = paint.measure(405, &v.help(A::AutoLlama).unwrap(), 14);
                        assert!(tw <= 410 && th < 90, "{language}");
                        v.tooltip = None;
                    }
                    if page == Page::Local {
                        assert!(v.hits.iter().any(|x| x.1 == A::Files));
                        for action in [A::Context, A::Mtp] {
                            v.tooltip = Some(action);
                            let text = v.help(action).unwrap();
                            let (tw, th) = paint.measure(405, &text, 14);
                            assert!(
                                tw > 0 && tw <= 410 && th > 0 && th < 90 && !text.contains("{0}"),
                                "{language} {text}"
                            );
                            render(&mut v, &paint);
                        }
                        v.tooltip = None;
                    }
                    for &(Rect(x, y, dx, dy), action) in &v.hits {
                        assert!(
                            x >= 0 && y >= 0 && x + dx <= w && y + dy <= h && dx > 0 && dy > 0,
                            "{language} {action:?}"
                        );
                        assert_eq!(
                            v.hit(x + dx / 2, y + dy / 2),
                            Some(action),
                            "{language} {page:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
