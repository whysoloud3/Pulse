#![windows_subsystem = "windows"]
mod data;
mod metrics;
mod paint;
mod platform;
mod sensors;
mod speed;
use data::*;
use eframe::egui::*;
use metrics::*;
use paint::*;
use platform::*;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::{
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
fn main() -> eframe::Result {
    let Some(tray) = Tray::start() else {
        return Ok(());
    };
    let start_hidden = std::env::args_os().nth(1).is_some_and(|a| a == "--tray")
        && Tray::available()
        && Prefs::load().tray;
    HIDDEN.store(start_hidden, Release);
    let latest = Latest::default();
    let tx = latest.clone();
    PERIOD.store(Prefs::load().ms, Release);
    let collector = thread::spawn(move || collect(tx)).thread().clone();
    if start_hidden {
        if !tray.wait() {
            return Ok(());
        }
        collector.unpark();
    }
    {
        let rx = latest.clone();
        let worker = collector.clone();
        let icon = IconData {
            rgba: include_bytes!("icon.rgba").to_vec(),
            width: 64,
            height: 64,
        };
        let opts = eframe::NativeOptions {
            viewport: ViewportBuilder::default()
                .with_inner_size([1000., 805.])
                .with_min_inner_size([810., 510.])
                .with_icon(icon),
            centered: true,
            ..Default::default()
        };
        eframe::run_native(
            "Пульс 2",
            opts,
            Box::new(move |cc| {
                let ctx = &cc.egui_ctx;
                fonts(ctx);
                ctx.set_visuals(Visuals::dark());

                let prefs = Prefs::load();
                PERIOD.store(prefs.ms, Release);

                Tray::attach(cc);
                Ok(Box::new(App {
                    prefs,
                    worker,

                    settings: false,
                    auto: startup(),
                    error_pref: false,
                    system_light: false,
                    theme_check: None,
                    tab: 0,
                    texture: None,
                    cache: None,

                    toast: None,
                    rx,
                    inv: Some(scan()),
                    j: Default::default(),
                    s: Sample::default(),
                    h: History::new(),
                    tick: Instant::now(),
                    copied: None,
                    modal: false,
                    test: None,
                    down: None,
                    up: None,
                    error: false,
                }))
            }),
        )?;
        // Some graphics drivers retain OpenGL caches until process exit. Hand off
        // to the same executable without a graphics context while the UI is closed.
        if HIDDEN.load(Acquire) && !QUIT.load(Acquire) {
            drop(tray);
            if let Ok(exe) = std::env::current_exe() {
                if std::process::Command::new(exe)
                    .arg("--tray")
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
            native_error();
        }
    }
    Ok(())
}
fn scan() -> Receiver<serde_json::Value> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(inventory());
    });
    rx
}
struct App {
    prefs: Prefs,
    worker: thread::Thread,

    settings: bool,
    auto: bool,
    error_pref: bool,
    system_light: bool,
    theme_check: Option<Instant>,
    tab: usize,
    texture: Option<TextureHandle>,
    cache: Option<Info>,

    toast: Option<Instant>,
    rx: Latest,
    inv: Option<Receiver<serde_json::Value>>,
    j: serde_json::Value,
    s: Sample,
    h: History,
    tick: Instant,
    copied: Option<Instant>,
    modal: bool,
    test: Option<speed::Test>,
    down: Num,
    up: Num,
    error: bool,
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
impl App {
    fn dashboard(&mut self, ui: &mut Ui) {
        let c = self.colors();
        let d = self
            .cache
            .get_or_insert_with(|| Info::new(&self.s, &self.j));
        let mut copy = None;
        let mist = c.mist;
        let width = ui.available_width() - 40.;
        let w = (width - 14.) / 2.;
        let disk_h = 54. + 57. * d.disks.len().max(2) as f32;
        let split = d.devices.len() - 2;
        let dev_h = 58. + 29. * split as f32;
        let (area, _) = ui.allocate_exact_size(
            vec2(
                width + 40.,
                if mist {
                    if self.tab == 0 {
                        790.
                    } else if self.tab == 1 {
                        (disk_h + 270.).max(680.)
                    } else {
                        (dev_h + 350.).max(680.)
                    }
                } else {
                    470. + disk_h + dev_h + 20.
                },
            ),
            Sense::hover(),
        );
        let x = area.left() + 20.;
        let y = area.top();
        let right = x + width;
        let col = x + w + 14.;
        let p = ui.painter();
        if mist {
            p.rect_filled(rect(x, y + 10., width, 52.), 26., c.glass());
        }
        let hx = x + if mist { 12. } else { 0. };
        let right = right - if mist { 12. } else { 0. };
        p.rect_filled(rect(hx, y + 18., 34., 34.), 10., c.mint);
        p.add(Shape::line(
            [
                (5., 18.),
                (11., 18.),
                (15., 9.),
                (20., 25.),
                (24., 15.),
                (27., 18.),
                (30., 18.),
            ]
            .map(|(a, b)| pos2(hx + a, y + 18. + b))
            .to_vec(),
            Stroke::new(2.2_f32, c.bg),
        ));
        label(p, hx + 46., y + 34., "Пульс", 25., c.text);
        if button(
            ui,
            rect(right - 254., y + 18., 34., 34.),
            "settings",
            "",
            "\u{e713}",
            c.dim,
        )
        .on_hover_text("Настройки")
        .clicked()
        {
            self.settings = true;
            self.auto = startup()
        }
        let copied = self.copied.is_some_and(|t| t.elapsed().as_secs_f32() < 1.7);
        if button(
            ui,
            rect(right - 168., y + 18., 168., 34.),
            "copy",
            if copied {
                "Скопировано"
            } else {
                "Копировать данные"
            },
            if copied { "\u{e73e}" } else { "\u{e8c8}" },
            c.mint,
        )
        .on_hover_text("Скопировать характеристики и текущие показатели")
        .clicked()
        {
            ui.ctx().copy_text(d.report(&self.s));
            self.copied = Some(Instant::now());
        }
        if button(
            ui,
            rect(right - 211., y + 18., 34., 34.),
            "refresh",
            "",
            if self.inv.is_some() {
                "\u{e823}"
            } else {
                "\u{e72c}"
            },
            c.dim,
        )
        .on_hover_text("Обновить список устройств")
        .clicked()
            && self.inv.is_none()
        {
            self.inv = Some(scan())
        }
        let phase = (self.tick.elapsed().as_secs_f32() * 1000. / self.prefs.ms as f32).min(1.);
        if mist {
            let action = mist_view(
                ui,
                c,
                x,
                y,
                width,
                &mut self.tab,
                d,
                &self.s,
                &self.h,
                phase,
                self.prefs.ms,
                &mut self.modal,
            );
            copy = action;
        } else {
            for i in 0..4 {
                let a = if i % 2 == 0 { x } else { col };
                let b = y + 70. + (i / 2) as f32 * 193.;
                let r = rect(a, b, w, 179.);
                panel(
                    c,
                    p,
                    r,
                    HEAD[i],
                    ["\u{e950}", "\u{e7f4}", "\u{e964}", "\u{e774}"][i],
                    c.pal[i],
                );
                if copy_icon(ui, c, i, r.right() - 25., b + 26.) {
                    copy = Some(i)
                }
                if i != 3 {
                    p.text(
                        pos2(r.right() - 49., b + 25.),
                        Align2::RIGHT_CENTER,
                        &d.values[i],
                        font(if d.values[i] == NA { 15. } else { 24. }),
                        c.pal[i],
                    );
                } else if button(
                    ui,
                    rect(r.right() - 185., b + 12., 140., 29.),
                    "test",
                    "Тест скорости",
                    "\u{ec4a}",
                    c.pal[3],
                )
                .clicked()
                {
                    self.modal = true
                }
                let has_temp = i < 2;
                field(
                    ui,
                    a + 19.,
                    b + 52.,
                    w - if has_temp { 121. } else { 38. },
                    &d.names[i],
                    c.dim,
                    false,
                );
                if has_temp {
                    temperature(ui, c, i, r.right() - 19., b + 52., &self.s);
                }

                chart(
                    c,
                    self.prefs.ms,
                    ui,
                    rect(a + 20., b + 75., w - 40., 55.),
                    i,
                    &self.h,
                    phase,
                );
                if i <= 1 {
                    footer_tip(ui, rect(a + 18., b + 141., w - 36., 27.), i, &self.s);
                }
                let div = if i == 1 { 0.465 } else { 0.5 };
                field(
                    ui,
                    a + 19.,
                    b + 154.,
                    w * div - 20.,
                    &d.foot[i].0,
                    if i == 3 { c.pal[3] } else { c.text },
                    false,
                );
                field(
                    ui,
                    a + w * div,
                    b + 154.,
                    w * (1. - div) - 19.,
                    &d.foot[i].1,
                    if i == 3 { c.pal[4] } else { c.text },
                    true,
                );
            }
            let b = y + 456.;
            panel(c, p, rect(x, b, w, disk_h), "Накопители", "\u{eda2}", c.dim);
            if copy_icon(ui, c, 4, x + w - 25., b + 26.) {
                copy = Some(4)
            }
            if copy_icon(ui, c, 5, col + w - 25., b + 26.) {
                copy = Some(5)
            }
            if d.disks.is_empty() {
                field(ui, x + 19., b + 67., w - 38., NA, c.dim, false)
            }
            for (i, ((name, free), disk)) in d.disks.iter().zip(&self.s.disks).enumerate() {
                let yy = b + 57. + i as f32 * 57.;
                field(ui, x + 19., yy, w - 192., name, c.text, false);
                field(
                    ui,
                    x + w - 170.,
                    yy,
                    151.,
                    &format!("Активность  {}", pct(disk.busy)),
                    c.dim,
                    true,
                );
                let bar = rect(x + 19., yy + 23., w - 246., 5.);
                if disk.total > 0. {
                    p.rect_filled(bar, 3., c.line);
                    p.rect_filled(
                        rect(
                            bar.left(),
                            bar.top(),
                            bar.width() * (1. - disk.free / disk.total) as f32,
                            5.,
                        ),
                        3.,
                        if disk.free / disk.total < 0.1 {
                            c.pal[3]
                        } else {
                            c.pal[2]
                        },
                    );
                }
                field(ui, x + w - 219., yy + 25., 200., free, c.dim, true);
            }
            panel(c, p, rect(col, b, w, disk_h), "Система", "\u{e770}", c.dim);
            let row = |a: f32, yy: f32, (k, v): &Row| {
                field(ui, a + 19., yy, 110., k, c.dim, false);
                field(ui, a + 133., yy, w - 152., v, c.text, true);
            };
            for (i, r) in d.system.iter().enumerate() {
                row(col, b + 57. + i as f32 * 29., r)
            }
            let b = b + disk_h + 14.;
            panel(
                c,
                p,
                rect(x, b, width, dev_h),
                "Периферия",
                "\u{e772}",
                c.dim,
            );
            if copy_icon(ui, c, 6, right - 25., b + 26.) {
                copy = Some(6)
            }
            for (i, r) in d.devices.iter().enumerate() {
                let (a, n) = if i < split { (x, i) } else { (col, i - split) };
                row(a, b + 57. + n as f32 * 29., r)
            }
        }
        if let Some(i) = copy {
            let t = d.card(&self.s, i);
            ui.ctx()
                .copy_text(if t.is_empty() { NA.to_owned() } else { t });
            self.toast = Some(Instant::now());
        }
    }
    fn colors(&self) -> Colors {
        Colors::new(
            self.prefs.theme == 1 || (self.prefs.theme == 2 && self.system_light),
            self.prefs.mist,
        )
    }
    fn dialog(&mut self, ctx: &Context) {
        use speed::Stage;
        let c = self.colors();
        if let Some(v) = self.test.as_ref().and_then(|t| t.rx.try_recv().ok()) {
            match v {
                Stage::Upload(d) => self.down = Some(d),
                Stage::Done(d, u) => {
                    self.down = Some(d);
                    self.up = Some(u);
                    self.test = None
                }
                Stage::Failed => {
                    self.test = None;
                    self.error = true
                }
            }
        }
        let running = self.test.is_some();
        let mut close = false;
        let res=Modal::new(Id::new("speed")).frame(Frame::new().fill(c.card).corner_radius(16).inner_margin(22)).show(ctx,|ui|{
 ui.set_width(390.);ui.label(RichText::new("Тест скорости интернета").font(font(21.)).color(c.text));
 ui.add_space(10.);
 ui.label(RichText::new("Тест через speed.cloudflare.com скачает 20 МБ и отправит 5 МБ нулевых данных. Сервис увидит ваш IP.").size(15.).color(c.dim));
 ui.add_space(8.);
 ui.label(RichText::new("Средняя скорость передачи с учётом соединения. Результат может быть ниже предела тарифа.").size(14.).color(c.dim));
 ui.add_space(16.);
 for (i,(title,v)) in [("Скачивание",self.down),("Отправка",self.up)].into_iter().enumerate(){
 let (r,_)=ui.allocate_exact_size(vec2(390.,34.),Sense::hover());
 label(ui.painter(),r.left(),r.center().y,title,16.,c.text);
 let text=v.map_or_else(||if running&&(i==0||self.down.is_some()){"Измерение…".into()}else{"—".into()},|x|format!("{x:.2} Мбит/с"));
 ui.painter().text(r.right_center(),Align2::RIGHT_CENTER,text,font(18.),c.pal[i+3]);
 }
 if self.error{ui.colored_label(c.pal[3],"Замер недоступен. Проверьте подключение и доступ к сервису.");}
 ui.add_space(16.);let (r,_)=ui.allocate_exact_size(vec2(390.,36.),Sense::hover());
 close=button(ui,rect(r.left(),r.top(),135.,36.),"close",if running{"Остановить"}else{"Закрыть"},"\u{e711}",c.dim).clicked();
 if !running&&button(ui,rect(r.right()-158.,r.top(),158.,36.),"start",if self.down.is_some(){"Повторить"}else{"Начать тест"},"\u{e768}",c.mint).clicked(){self.down=None;self.up=None;self.error=false;self.test=Some(speed::Test::start())}
 });
        if close || res.should_close() {
            if self.test.take().is_some() {
                self.down = None
            }
            self.modal = false
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if QUIT.load(Acquire) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.test = None;
            if self.prefs.tray && Tray::available() {
                HIDDEN.store(true, Release);
                self.worker.unpark();
            }
            return;
        }
        if REFRESH.swap(false, AcqRel) && self.inv.is_none() {
            self.inv = Some(scan());
        }
        if self.prefs.theme == 2 && self.theme_check.is_none_or(|t| t.elapsed().as_secs() >= 2) {
            self.system_light = light();
            self.theme_check = Some(Instant::now())
        }
        let c = self.colors();
        if ctx.style().visuals.dark_mode == c.light {
            ctx.set_visuals(if c.light {
                Visuals::light()
            } else {
                Visuals::dark()
            })
        }
        if self.test.is_some() && ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            self.test = None;
            self.down = None;
        }
        if let Some(s) = self.rx.lock().unwrap().take() {
            if self.inv.is_none()
                && !self.h.is_empty()
                && (self.s.monitor_ids != s.monitor_ids
                    || self.s.monitors != s.monitors
                    || self
                        .s
                        .disks
                        .iter()
                        .map(|d| &d.id)
                        .ne(s.disks.iter().map(|d| &d.id)))
            {
                self.inv = Some(scan());
            }
            if s.adapter != self.s.adapter {
                for a in &mut self.h {
                    a[3] = None;
                    a[4] = None
                }
            }
            self.h.push_back(series(&s));
            if self.h.len() > 63 {
                self.h.pop_front();
            }
            self.s = s;
            self.cache = None;
            self.tick = Instant::now();
        }
        if let Some(j) = self.inv.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.j = j;
            self.cache = None;
            self.inv = None
        }
        CentralPanel::default()
            .frame(Frame::new().fill(c.bg))
            .show(ctx, |ui| {
                if c.mist {
                    let tex = self.texture.get_or_insert_with(|| {
                        let img = ::image::load_from_memory(include_bytes!("mist.png"))
                            .expect("embedded landscape")
                            .to_rgb8();
                        ctx.load_texture(
                            "mist",
                            ColorImage::from_rgb([img.width() as _, img.height() as _], &img),
                            TextureOptions::LINEAR,
                        )
                    });
                    let r = ui.max_rect();
                    ui.painter()
                        .image(tex.id(), r, rect(0., 0., 1., 1.), Color32::WHITE);
                    ui.painter().rect_filled(
                        r,
                        0.,
                        if c.light {
                            Color32::from_white_alpha(22)
                        } else {
                            Color32::from_black_alpha(45)
                        },
                    );
                } else {
                    self.texture = None;
                }
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.dashboard(ui));
            });
        if self.settings {
            self.options(ctx)
        }
        if self.toast.is_some_and(|t| t.elapsed().as_secs_f32() < 1.5) {
            let r = ctx.screen_rect();
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("toast")));
            let b = Rect::from_center_size(pos2(r.center().x, r.bottom() - 39.), vec2(164., 37.));
            p.rect_filled(b, 19., c.mint);
            p.text(
                b.center(),
                Align2::CENTER_CENTER,
                "Скопировано",
                font(15.),
                c.bg,
            );
        }
        if self.modal {
            self.dialog(ctx)
        }
        ctx.request_repaint_after(Duration::from_millis(
            if ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
                900
            } else if !ctx.input(|i| i.focused) {
                250
            } else if self.modal || self.settings {
                160
            } else {
                (self.prefs.ms / 12).clamp(60, 200)
            },
        ));
    }
}
#[test]
fn copy_button_emits_report() {
    let ctx = Context::default();
    fonts(&ctx);
    let mut app = App {
        prefs: Prefs::parse(serde_json::Value::Null),
        worker: thread::current(),

        settings: false,
        auto: false,
        error_pref: false,
        system_light: false,
        theme_check: None,
        tab: 0,
        texture: None,
        cache: None,

        toast: None,
        rx: Latest::default(),
        inv: None,
        j: Default::default(),
        s: Sample {
            cpu: "Test CPU".into(),
            ..Default::default()
        },
        h: History::new(),
        tick: Instant::now(),
        copied: None,
        modal: false,
        test: None,
        down: None,
        up: None,
        error: false,
    };
    let pos = pos2(910., 34.);
    let mut run = |events| {
        ctx.run(
            RawInput {
                screen_rect: Some(rect(0., 0., 1000., 805.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::new())
                    .show(ctx, |ui| app.dashboard(ui));
            },
        )
    };
    let event = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let _ = run(vec![]);
    let _ = run(vec![Event::PointerMoved(pos), event(pos, true)]);
    let out = run(vec![event(pos, false)]);
    assert!(out.platform_output.commands.iter().any(|c|matches!(c,OutputCommand::CopyText(t) if t.contains("Test CPU") && t.contains("Микрофон"))));
    for (x, y, key) in [
        (468., 96., "Test CPU"),
        (955., 96., "Видеокарта"),
        (468., 289., "Оперативная"),
        (955., 289., "Сеть"),
        (468., 482., NA),
        (955., 482., "Сборка"),
        (955., 664., "Микрофон"),
    ] {
        let pos = pos2(x, y);
        let _ = run(vec![Event::PointerMoved(pos), event(pos, true)]);
        let out = run(vec![event(pos, false)]);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c,OutputCommand::CopyText(t) if t.contains(key))),
            "{key}"
        );
    }
}

fn temperature(ui: &Ui, c: Colors, i: usize, x: f32, y: f32, s: &Sample) {
    let v = temp(if i == 0 { s.cpu_temp } else { s.gpu_temp });
    let r = rect(x - 78., y - 11., 78., 22.);
    let p = ui.painter();
    let cx = x - 48.;
    p.rect_stroke(
        rect(cx - 2., y - 7., 4., 12.),
        2.,
        Stroke::new(1.2_f32, c.dim),
        StrokeKind::Outside,
    );
    p.circle_filled(pos2(cx, y + 4.), 4., c.dim);
    p.vline(cx, y - 2. ..=y + 4., Stroke::new(1.4_f32, c.dim));
    field(
        ui,
        x - 52.,
        y,
        52.,
        v.as_deref().unwrap_or("— °C"),
        if v.is_some() { c.text } else { c.dim },
        true,
    );
    ui.interact(r,ui.id().with(("heat",i)),Sense::hover()).on_hover_text(if v.is_some(){"Температура"}else{"Температура недоступна. Нужен датчик NVIDIA или источник WMI LibreHardwareMonitor / OpenHardwareMonitor."});
}
fn footer_tip(ui: &Ui, r: Rect, i: usize, s: &Sample) {
    let hint = if i == 0 {
        "Оценка средней частоты активных ядер за интервал по счётчику Windows «% Processor Performance».".to_string()
    } else if let Some(n) = s.reserved {
        format!("VRAM · занято / всего. Драйвер зарезервировал {:.0} МБ. Резерв не входит в свободную память.",n*1024.)
    } else {
        "VRAM · занято / всего. Свободно — оценка по выделенной памяти DXGI и занятости Windows."
            .into()
    };
    ui.interact(r, ui.id().with(("tip", i)), Sense::hover())
        .on_hover_text(hint);
}
impl App {
    fn options(&mut self, ctx: &Context) {
        let c = self.colors();
        let before = self.prefs;
        let mut close = false;
        let res = Modal::new(Id::new("options"))
            .frame(
                Frame::new()
                    .fill(c.card)
                    .corner_radius(18)
                    .inner_margin(23)
                    .stroke(Stroke::new(1_f32, c.line)),
            )
            .show(ctx, |ui| {
                ui.set_width(426.);
                let (r, _) = ui.allocate_exact_size(vec2(426., 34.), Sense::hover());
                label(
                    ui.painter(),
                    r.left(),
                    r.center().y,
                    "Настройки",
                    23.,
                    c.text,
                );
                close = button(
                    ui,
                    rect(r.right() - 32., r.top(), 32., 32.),
                    "ok",
                    "",
                    "\u{e711}",
                    c.dim,
                )
                .clicked();
                let title = |ui: &mut Ui, s: &str| {
                    ui.add_space(12.);
                    ui.label(RichText::new(s).font(font(15.)).color(c.text));
                    ui.add_space(3.);
                };
                title(ui, "Интерфейс");
                let mut layout = self.prefs.mist as usize;
                segmented(ui, c, "layout", &["Классика", "Дымка"], &mut layout);
                self.prefs.mist = layout == 1;
                title(ui, "Тема");
                segmented(
                    ui,
                    c,
                    "theme",
                    &["Тёмная", "Светлая", "Системная"],
                    &mut self.prefs.theme,
                );
                title(ui, "Обновление статистики");
                let ms = [500, 1000, 2000, 5000];
                let mut period = ms.iter().position(|n| *n == self.prefs.ms).unwrap_or(1);
                segmented(
                    ui,
                    c,
                    "period",
                    &["0,5 с", "1 с", "2 с", "5 с"],
                    &mut period,
                );
                self.prefs.ms = ms[period];
                ui.add_space(16.);
                for (i, (title, on)) in [
                    ("Запускать вместе с Windows", self.auto),
                    ("При закрытии сворачивать в трей", self.prefs.tray),
                ]
                .into_iter()
                .enumerate()
                {
                    let (r, res) = ui.allocate_exact_size(vec2(426., 39.), Sense::click());
                    let res = res.on_hover_cursor(CursorIcon::PointingHand);
                    field(ui, r.left(), r.center().y, 350., title, c.text, false);
                    let t = ctx.animate_bool_with_time(res.id, on, 0.12);
                    let bar = rect(r.right() - 42., r.center().y - 11., 42., 22.);
                    ui.painter().rect_filled(
                        bar,
                        12.,
                        if on {
                            c.mint
                        } else {
                            c.dim.gamma_multiply(0.55)
                        },
                    );
                    ui.painter().circle_filled(
                        pos2(bar.left() + 11. + t * 20., bar.center().y),
                        8.,
                        if on { c.bg } else { Color32::WHITE },
                    );
                    if res.clicked() {
                        if i == 0 {
                            self.error_pref = !set_startup(!on);
                            self.auto = startup()
                        } else {
                            self.prefs.tray = !on
                        }
                    }
                }
                if self.error_pref {
                    ui.colored_label(c.pal[3], "Не удалось сохранить настройку.");
                }
            });
        if before != self.prefs {
            self.error_pref = self.prefs.save().is_none();
            if before.ms != self.prefs.ms {
                self.h.clear();
                PERIOD.store(self.prefs.ms, Release);
                self.worker.unpark();
            }
            if before.theme != self.prefs.theme {
                self.theme_check = None
            }
        }
        if close || res.should_close() {
            self.settings = false
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn mist_view(
    ui: &Ui,
    c: Colors,
    x: f32,
    y: f32,
    w: f32,
    tab: &mut usize,
    d: &Info,
    s: &Sample,
    h: &History,
    phase: f32,
    ms: u64,
    modal: &mut bool,
) -> Option<usize> {
    let p = ui.painter();
    let mut copy = None;
    let nav = rect(x + (w - 578.) / 2., y + 143., 578., 46.);
    p.rect_filled(nav, 24., c.glass());
    for (i, title) in ["Обзор", "Накопители", "Система", "Периферия"]
        .iter()
        .enumerate()
    {
        let r = rect(nav.left() + 5. + i as f32 * 142., nav.top() + 5., 142., 36.);
        let res = ui
            .interact(r, ui.id().with(("nav", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if res.clicked() {
            *tab = i
        }
        if *tab == i || res.hovered() {
            p.rect_filled(
                r,
                19.,
                if *tab == i {
                    c.mint
                } else {
                    c.dim.gamma_multiply(0.16)
                },
            );
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            title,
            font(15.),
            if *tab == i { c.bg } else { c.text },
        );
    }
    let a = x + 18.;
    let width = w - 36.;
    let right = a + width;
    let panel = |r: Rect| {
        p.rect(
            r,
            23.,
            c.glass(),
            Stroke::new(
                1_f32,
                Color32::from_white_alpha(if c.light { 160 } else { 55 }),
            ),
            StrokeKind::Inside,
        );
    };
    if *tab == 0 {
        for i in 0..4 {
            let b = y + 210. + i as f32 * 142.;
            let r = rect(a, b, width, 129.);
            panel(r);
            let color = c.pal[i];
            let mid = a + width * 0.48;
            p.circle_filled(pos2(a + 38., b + 38.), 21., color.gamma_multiply(0.15));
            icon(
                p,
                a + 38.,
                b + 38.,
                ["\u{e950}", "\u{e7f4}", "\u{e964}", "\u{e774}"][i],
                21.,
                color,
            );
            label(p, a + 74., b + 25., HEAD[i], 19., c.text);
            field(
                ui,
                a + 74.,
                b + 51.,
                mid - a - 79.,
                &d.names[i],
                c.dim,
                false,
            );
            if i < 2 {
                temperature(ui, c, i, mid - 9., b + 25., s);
                footer_tip(ui, rect(a + 22., b + 75., mid - a - 30., 39.), i, s);
            }
            if i == 3 {
                if button(
                    ui,
                    rect(right - 192., b + 79., 166., 33.),
                    "mist-speed",
                    "Тест скорости",
                    "\u{ec4a}",
                    color,
                )
                .clicked()
                {
                    *modal = true;
                }
            } else {
                p.text(
                    pos2(right - 23., b + 78.),
                    Align2::RIGHT_CENTER,
                    &d.values[i],
                    font(if d.values[i] == NA { 16. } else { 32. }),
                    color,
                );
            }
            let div = width * 0.22;
            field(
                ui,
                a + 25.,
                b + 95.,
                div - 12.,
                &d.foot[i].0,
                if i == 3 { color } else { c.text },
                false,
            );
            field(
                ui,
                a + div + 15.,
                b + 95.,
                mid - a - div - 20.,
                &d.foot[i].1,
                if i == 3 { c.pal[4] } else { c.text },
                true,
            );
            chart(
                c,
                ms,
                ui,
                rect(
                    mid + 12.,
                    b + 29.,
                    right - mid - if i == 3 { 221. } else { 166. },
                    73.,
                ),
                i,
                h,
                phase,
            );
            if copy_icon(ui, c, i, right - 30., b + 26.) {
                copy = Some(i)
            }
        }
    } else {
        let rows = match *tab {
            1 => &d.disks,
            2 => &d.system,
            _ => &d.devices,
        };
        let b = y + 223.;
        let n = *tab + 3;
        let height = if *tab == 1 { 82. } else { 56. };
        panel(rect(a, b, width, 94. + height * rows.len().max(1) as f32));
        label(
            p,
            a + 28.,
            b + 37.,
            ["Накопители", "Система", "Периферия"][*tab - 1],
            23.,
            c.text,
        );
        if copy_icon(ui, c, n, right - 32., b + 36.) {
            copy = Some(n)
        }
        if rows.is_empty() {
            label(p, a + 28., b + 95., NA, 16., c.dim)
        }
        for (i, (k, v)) in rows.iter().enumerate() {
            let top = b + 73. + i as f32 * height;
            p.hline(a + 28. ..=right - 28., top, Stroke::new(1_f32, c.line));
            let split = if *tab == 1 { 0.48 } else { 0.34 };
            field(
                ui,
                a + 28.,
                top + 27.,
                width * split - 30.,
                k,
                c.text,
                false,
            );
            field(
                ui,
                a + width * split,
                top + 27.,
                width * (1. - split) - 28.,
                v,
                c.text,
                true,
            );
            if *tab == 1 {
                let drive = &s.disks[i];
                let bar = rect(a + 28., top + 53., width - 260., 6.);
                if drive.total > 0. {
                    p.rect_filled(bar, 4., c.line);
                    p.rect_filled(
                        rect(
                            bar.left(),
                            bar.top(),
                            bar.width() * (1. - drive.free / drive.total) as f32,
                            6.,
                        ),
                        4.,
                        c.mint,
                    );
                }
                field(
                    ui,
                    right - 225.,
                    top + 55.,
                    197.,
                    &format!("Активность  {}", pct(drive.busy)),
                    c.dim,
                    true,
                );
            }
        }
    }
    copy
}
