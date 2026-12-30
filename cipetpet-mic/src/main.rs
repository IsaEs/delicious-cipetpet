#![cfg_attr(windows, windows_subsystem = "windows")]
use cipetpet_native::{Error, Mode, ModelRegistry};
use gpui::{prelude::*, *};
use std::{
    borrow::Cow,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

mod live;
#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
use platform::decode_file;

struct Icons;
impl AssetSource for Icons {
    fn load(&self, name: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let d = match name {
            "mic.svg" => {
                "M9 5a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0z M5 10v2a7 7 0 0 0 14 0v-2 M12 19v3 M9 22h6"
            }
            "file.svg" => "M3 6h7l2 3h9v11H3z M3 12h18",
            "stop.svg" => "M6 6h12v12H6z",
            "copy.svg" => "M9 9h12v12H9z M5 15H3V3h12v2",
            "sample.svg" => "M3 10v4 M8 6v12 M13 3v18 M18 7v10 M23 11v2",
            "trash.svg" => "M3 6h18 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7",
            _ => return Ok(None),
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{d}" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
        );
        Ok(Some(Cow::Owned(svg.into_bytes())))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
fn icon(path: &'static str, color: u32) -> impl IntoElement {
    svg().path(path).size(px(18.)).text_color(rgb(color))
}
enum Job {
    Install,
    Preview(u64, Vec<f32>, u32),
    File(std::path::PathBuf),
    Voice(Vec<f32>, u32),
}
enum Event {
    Offer(String),
    Progress(String),
    Partial(u64, String),
    Ready,
    Text(String, u64),
    Error(&'static str),
}
#[derive(PartialEq, Copy, Clone)]
enum Phase {
    Install,
    Loading,
    Ready,
    Permission,
    Recording,
    Working,
    Denied,
    Failed,
}
struct MicApp {
    session: u64,
    sent: usize,
    pending: bool,
    next_preview: Instant,
    status: String,
    scroll: ScrollHandle,
    phase: Phase,
    tx: async_channel::Sender<Job>,
    started: Instant,
    elapsed: u64,
    rate: u32,
    bars: [f32; 63],
    text: String,
    hint: &'static str,
    copied: bool,
    focus: FocusHandle,
}
impl MicApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let (tx, rx) = async_channel::bounded(2);
        let (out, events) = async_channel::unbounded();
        std::thread::spawn(move || {
            let mut model = loop {
                let registry = match ModelRegistry::system() {
                    Ok(reg) => reg,
                    Err(_) => {
                        let _ = out
                            .send_blocking(Event::Error("Bu sistemde model önbelleği açılamadı."));
                        return;
                    }
                };
                match registry.load() {
                    Ok(model) => break model,
                    Err(Error::NotInstalled) => {
                        let mb = if cfg!(windows) { 71 } else { 78 };
                        if out
                            .send_blocking(Event::Offer(format!("Modeli indir · {mb} MB")))
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(Error::Busy) => {
                        let _ = out.send_blocking(Event::Offer("Tekrar dene".into()));
                    }
                    Err(_) => {
                        let _ = out
                            .send_blocking(Event::Error("Model açılamadı. Kurulumu kontrol et."));
                        return;
                    }
                }
                if !matches!(rx.recv_blocking(), Ok(Job::Install)) {
                    return;
                }
                let mut last = 0;
                if registry
                    .install(&AtomicBool::new(false), |p| {
                        let percent = p.received * 100 / p.total;
                        if percent != last {
                            last = percent;
                            let name = if p.artifact == "duyu-small" {
                                "Duyu"
                            } else {
                                "ONNX Runtime"
                            };
                            let _ =
                                out.send_blocking(Event::Progress(format!("{name} · %{percent}")));
                        }
                    })
                    .is_err()
                {
                    let _ = out.send_blocking(Event::Error(
                        "İndirme başarısız. Ağı ve boş alanı kontrol et.",
                    ));
                }
            };
            let _ = out.send_blocking(Event::Ready);
            let mut live = live::Preview::default();
            while let Ok(job) = rx.recv_blocking() {
                let (pcm, rate) = match job {
                    Job::Preview(id, pcm, rate) => {
                        let text = live.update(&mut model, id, pcm, rate).unwrap_or_default();
                        if out.send_blocking(Event::Partial(id, text)).is_err() {
                            break;
                        }
                        continue;
                    }
                    Job::Install => continue,
                    Job::File(path) => match decode_file(&path) {
                        Some(samples) => samples,
                        None => {
                            let _ = out.send_blocking(Event::Error(
                                "Ses dosyası okunamadı. En fazla 10 dakikalık bir kayıt seç.",
                            ));
                            continue;
                        }
                    },
                    Job::Voice(pcm, rate) => (pcm, rate),
                };
                live = live::Preview::default();
                let seconds = pcm.len() as u64 / rate as u64;
                let result = model.transcribe(&pcm, rate, Mode::default(), &AtomicBool::new(false));
                let event = match result {
                    Ok(t) if !t.text.trim().is_empty() => Event::Text(t.text, seconds),
                    Ok(_) => Event::Error("Konuşma algılanmadı. Tekrar dene."),
                    Err(_) => Event::Error("Ses işlenemedi. Tekrar dene."),
                };
                if out.send_blocking(event).is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update(cx, |s, cx| {
                        match event {
                            Event::Offer(label) => {
                                s.phase = Phase::Install;
                                s.status = label;
                            }
                            Event::Progress(label) => {
                                s.phase = Phase::Loading;
                                s.status = label;
                            }
                            Event::Partial(id, text) => {
                                if s.phase == Phase::Recording && id == s.session {
                                    s.pending = false;
                                    if !text.is_empty() {
                                        s.text = text;
                                        s.copied = false;
                                        s.scroll.scroll_to_bottom();
                                    }
                                }
                            }
                            Event::Ready => {
                                s.phase = Phase::Ready;
                                s.hint = "";
                                s.status.clear();
                            }
                            Event::Text(t, seconds) => {
                                s.phase = Phase::Ready;
                                s.hint = "";
                                s.scroll.set_offset(Default::default());
                                s.elapsed = seconds;
                                s.text = t;
                                s.copied = false;
                            }
                            Event::Error(message) => {
                                s.phase = if s.phase == Phase::Loading {
                                    Phase::Failed
                                } else {
                                    Phase::Ready
                                };
                                s.hint = message;
                                if s.tx.is_closed() {
                                    s.phase = Phase::Failed
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            session: 0,
            sent: 0,
            pending: false,
            next_preview: Instant::now(),
            status: String::new(),
            scroll: ScrollHandle::new(),
            phase: Phase::Loading,
            tx,
            started: Instant::now(),
            elapsed: 0,
            rate: 0,
            bars: [0.; 63],
            text: String::new(),
            hint: "",
            copied: false,
            focus,
        }
    }
    fn send(&mut self, job: Job) {
        self.phase = Phase::Working;
        self.copied = false;
        self.hint = "";
        if self.tx.try_send(job).is_err() {
            self.phase = Phase::Failed;
            self.hint = "Model bağlantısı kesildi.";
        }
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.phase {
            Phase::Install => {
                self.phase = Phase::Loading;
                self.hint = "";
                self.status = "İndiriliyor…".into();
                if self.tx.try_send(Job::Install).is_err() {
                    self.phase = Phase::Failed;
                }
            }
            Phase::Ready | Phase::Denied => {
                self.hint = "";
                self.elapsed = 0;
                self.bars.fill(0.);
                self.copied = false;
                if !platform::available() {
                    self.hint = "Mikrofon bulunamadı. Bir mikrofon bağla veya dosya aç.";
                    cx.notify();
                    return;
                }
                self.phase = Phase::Permission;
                self.tick();
                cx.spawn(async move |this, cx| {
                    loop {
                        Timer::after(Duration::from_millis(65)).await;
                        if this
                            .update(cx, |s, cx| {
                                if !matches!(s.phase, Phase::Permission | Phase::Recording) {
                                    return false;
                                }
                                s.tick();
                                cx.notify();
                                matches!(s.phase, Phase::Permission | Phase::Recording)
                            })
                            .ok()
                            != Some(true)
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            Phase::Recording => self.finish(),
            _ => (),
        }
        cx.notify();
    }
    fn tick(&mut self) {
        if self.phase == Phase::Permission {
            // AVFoundation reports the result asynchronously after the system dialog closes.
            match platform::start() {
                0 => return,
                -1 => {
                    self.phase = Phase::Denied;
                    self.hint = "Mikrofon iznini açıp tekrar dene.";
                    return;
                }
                n if n > 0 => {
                    self.rate = n as u32;
                    self.phase = Phase::Recording;
                    self.session += 1;
                    self.sent = 0;
                    self.pending = false;
                    self.text.clear();
                    self.started = Instant::now();
                    self.next_preview = self.started + Duration::from_millis(850);
                }
                _ => {
                    self.phase = Phase::Ready;
                    self.hint = "Mikrofon açılamadı. Ses girişini kontrol et.";
                    return;
                }
            }
        }
        self.elapsed = self.started.elapsed().as_secs();
        self.bars.rotate_left(1);
        let level = platform::level();
        if level < 0. {
            self.finish();
            return;
        }
        self.bars[62] = level.sqrt().min(1.);
        if !self.pending && Instant::now() >= self.next_preview {
            let pcm = platform::samples(self.sent);
            let count = pcm.len();
            if count > 0
                && self
                    .tx
                    .try_send(Job::Preview(self.session, pcm, self.rate))
                    .is_ok()
            {
                self.sent += count;
                self.pending = true;
            }
            self.next_preview = Instant::now() + Duration::from_millis(850);
        }
        if self.elapsed >= 120 {
            self.finish()
        }
    }
    fn finish(&mut self) {
        // Stop invalidates the tap before taking a snapshot of the buffer length.
        let pcm = platform::finish();
        let n = pcm.len();
        self.elapsed = n as u64 / self.rate as u64;
        if n < self.rate as usize / 4 || !pcm.iter().any(|x| x.abs() > 0.001) {
            self.phase = Phase::Ready;
            self.hint = "Ses çok kısa veya sessiz. Tekrar dene.";
        } else {
            self.send(Job::Voice(pcm, self.rate))
        }
    }
    fn copy(&mut self, cx: &mut Context<Self>) {
        if !self.text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
            self.copied = true;
            cx.notify();
        }
    }
}
impl Drop for MicApp {
    fn drop(&mut self) {
        if self.phase == Phase::Recording {
            platform::finish();
        }
    }
}
const INK: u32 = 0x142a2c;
const MUTED: u32 = 0x627776;
const MINT: u32 = 0x9ef2cf;
fn row() -> Div {
    div().flex().flex_row().items_center().gap_2()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn action(id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .px_3()
        .h(px(34.))
        .rounded_lg()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0xe6efeb)))
}
actions!(mic, [Close, Toggle, CopyText]);
impl Render for MicApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let recording = self.phase == Phase::Recording;
        let can_record = matches!(
            self.phase,
            Phase::Ready | Phase::Recording | Phase::Denied | Phase::Install
        );
        let can_demo = matches!(self.phase, Phase::Ready | Phase::Denied);
        let has_text = !self.text.is_empty();
        let label = match self.phase {
            Phase::Install => self.status.as_str(),
            Phase::Loading if !self.status.is_empty() => self.status.as_str(),
            Phase::Loading => "Model yükleniyor…",
            Phase::Permission => "İzin bekleniyor…",
            Phase::Working => "Yazıya dökülüyor…",
            Phase::Recording => "Kaydı bitir",
            Phase::Failed => "Model yüklenemedi",
            _ => "Kaydı başlat",
        };
        let accent = if recording { 0xffb4a3 } else { MINT };
        let wave = row().gap(px(4.)).justify_center().h(px(64.)).children(
            self.bars.iter().enumerate().map(|(i, &v)| {
                let x = i as f32;
                let preview =
                    (0.18 + 0.82 * (x * 0.49).sin().abs()) * (0.35 + 0.65 * (x * 0.17).sin().abs());
                let h = if recording {
                    4. + 56. * v
                } else {
                    4. + 34. * preview
                };
                div()
                    .w(px(3.))
                    .h(px(h))
                    .rounded_full()
                    .bg(rgb(if recording { accent } else { 0x50817b }))
            }),
        );
        col()
            .size_full()
            .track_focus(&self.focus)
            .on_action(|_: &Close, w, _| w.remove_window())
            .on_action(cx.listener(|s, _: &Toggle, _, cx| s.toggle(cx)))
            .on_action(cx.listener(|s, _: &CopyText, _, cx| s.copy(cx)))
            .p(px(24.))
            .gap_4()
            .bg(rgb(0xf4f7f5))
            .text_color(rgb(INK))
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap_3()
                            .child(
                                row()
                                    .size(px(36.))
                                    .rounded_xl()
                                    .bg(rgb(INK))
                                    .justify_center()
                                    .child(icon("sample.svg", MINT)),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(22.))
                                    .child("Cipetpet"),
                            ),
                    )
                    .child(
                        row()
                            .gap_1()
                            .child(
                                action("file")
                                    .text_color(rgb(MUTED))
                                    .child(icon("file.svg", MUTED))
                                    .child("Dosya aç")
                                    .when(!can_demo, |d| d.opacity(0.4).cursor_default())
                                    .when(can_demo, |d| {
                                        d.on_click(cx.listener(|_, _, _, cx| {
                                            let files = cx.prompt_for_paths(PathPromptOptions {
                                                files: true,
                                                directories: false,
                                                multiple: false,
                                                prompt: Some("Ses dosyası aç".into()),
                                            });
                                            cx.spawn(async move |this, cx| {
                                                if let Ok(Ok(Some(mut paths))) = files.await
                                                    && let Some(path) = paths.pop()
                                                {
                                                    let _ = this.update(cx, |s, cx| {
                                                        if matches!(
                                                            s.phase,
                                                            Phase::Ready | Phase::Denied
                                                        ) {
                                                            s.send(Job::File(path));
                                                            cx.notify();
                                                        }
                                                    });
                                                }
                                            })
                                            .detach();
                                        }))
                                    }),
                            )
                            .child(
                                action("sample")
                                    .text_color(rgb(MUTED))
                                    .child(icon("sample.svg", MUTED))
                                    .child("Örnekle dene")
                                    .when(!can_demo, |d| d.opacity(0.4).cursor_default())
                                    .when(can_demo, |d| {
                                        d.on_click(cx.listener(|s, _, _, cx| {
                                            let path = std::env::current_exe()
                                                .unwrap()
                                                .parent()
                                                .unwrap()
                                                .join(if cfg!(windows) {
                                                    "sample.wav"
                                                } else {
                                                    "../Resources/sample.wav"
                                                });
                                            s.send(Job::File(path));
                                            cx.notify()
                                        }))
                                    }),
                            ),
                    ),
            )
            .child(
                col()
                    .flex_none()
                    .items_center()
                    .rounded(px(22.))
                    .bg(rgb(INK))
                    .py_5()
                    .gap_2()
                    .child(
                        row()
                            .text_color(rgb(0xc0d9d4))
                            .text_sm()
                            .child(div().size(px(7.)).rounded_full().bg(rgb(accent)))
                            .child(if recording {
                                "Dinleniyor"
                            } else {
                                "Duyu  •  Çevrimdışı"
                            }),
                    )
                    .child(
                        div()
                            .text_color(rgb(0xffffff))
                            .text_size(px(40.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("{:02}:{:02}", self.elapsed / 60, self.elapsed % 60)),
                    )
                    .child(wave)
                    .child(
                        row()
                            .id("record")
                            .w(px(248.))
                            .h(px(48.))
                            .justify_center()
                            .rounded_full()
                            .bg(rgb(accent))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(icon(if recording { "stop.svg" } else { "mic.svg" }, INK))
                            .child(label.to_owned())
                            .when(can_record, |d| {
                                d.cursor_pointer()
                                    .hover(|s| {
                                        s.bg(rgb(if recording { 0xffc8bb } else { 0xbcffe1 }))
                                    })
                                    .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
                            })
                            .when(!can_record, |d| d.opacity(0.7)),
                    )
                    .child(
                        row()
                            .h(px(22.))
                            .text_size(px(13.))
                            .text_color(rgb(if self.hint.is_empty() {
                                0xa0bdb9
                            } else {
                                0xffc4ab
                            }))
                            .child(if !self.hint.is_empty() {
                                self.hint
                            } else if self.phase == Phase::Install {
                                "İlk kurulum için internet gerekir."
                            } else if recording {
                                "Canlı metin · En fazla 2 dakika"
                            } else if can_demo && !platform::available() {
                                "Mikrofon bağlı değil. Bir mikrofon bağla veya dosya aç."
                            } else {
                                "Türkçe ve İngilizce  ·  Ses dosyaya yazılmaz"
                            })
                            .when(self.phase == Phase::Denied, |d| {
                                d.child(
                                    div()
                                        .id("settings")
                                        .underline()
                                        .cursor_pointer()
                                        .child("Ayarları aç")
                                        .on_click(|_, _, _| platform::settings()),
                                )
                            }),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(18.))
                    .border_1()
                    .border_color(rgb(0xdde6e1))
                    .bg(rgb(0xffffff))
                    .p_4()
                    .gap_3()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if recording { "Canlı metin" } else { "Metin" }),
                            )
                            .child(
                                row()
                                    .gap_1()
                                    .when(has_text && !recording, |d| {
                                        d.child(
                                            action("clear")
                                                .child(icon("trash.svg", MUTED))
                                                .child("Temizle")
                                                .on_click(cx.listener(|s, _, _, cx| {
                                                    s.text.clear();
                                                    s.copied = false;
                                                    if s.phase == Phase::Ready {
                                                        s.elapsed = 0;
                                                    }
                                                    cx.notify()
                                                })),
                                        )
                                    })
                                    .child(
                                        action("copy")
                                            .text_color(rgb(0x176453))
                                            .child(icon("copy.svg", 0x176453))
                                            .child(if self.copied {
                                                "Kopyalandı"
                                            } else {
                                                "Kopyala"
                                            })
                                            .when(!has_text, |d| d.opacity(0.45).cursor_default())
                                            .when(has_text, |d| {
                                                d.on_click(cx.listener(|s, _, _, cx| s.copy(cx)))
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("transcript")
                            .track_scroll(&self.scroll)
                            .flex_1()
                            .overflow_y_scroll()
                            .text_size(px(18.))
                            .line_height(px(28.))
                            .text_color(rgb(if has_text { INK } else { 0x526967 }))
                            .child(if has_text {
                                self.text.clone()
                            } else {
                                "Konuşurken metnin burada görünecek.".to_string()
                            }),
                    ),
            )
    }
}
fn smoke() -> std::result::Result<(), String> {
    let r = ModelRegistry::system().map_err(|e| e.to_string())?;
    r.install(&AtomicBool::new(false), |_| {})
        .map_err(|e| e.to_string())?;
    let mut model = r.load().map_err(|e| e.to_string())?;
    let file = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(if cfg!(windows) {
            "sample.wav"
        } else {
            "../Resources/sample.wav"
        });
    let (x, rate) = decode_file(&file).ok_or("sample")?;
    let mut preview = live::Preview::default();
    let mut seen = false;
    for block in x.chunks(13600) {
        let t = preview
            .update(&mut model, 1, block.to_vec(), rate)
            .map_err(|e| e.to_string())?;
        println!("preview {t}");
        seen |= !t.is_empty();
    }
    let t = model
        .transcribe(&x, rate, Mode::default(), &AtomicBool::new(false))
        .map_err(|e| e.to_string())?;
    println!("final {}", t.text);
    if !seen || !t.text.to_lowercase().contains("merhaba") {
        return Err("transcription".into());
    }
    Ok(())
}
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--smoke-test")) {
        if let Err(e) = smoke() {
            eprintln!("{e}");
            std::process::exit(1)
        }
        return;
    }
    Application::new().with_assets(Icons).run(|cx: &mut App| {
        cx.bind_keys([
            KeyBinding::new(if cfg!(windows) { "ctrl-w" } else { "cmd-w" }, Close, None),
            KeyBinding::new("cmd-q", Close, None),
            KeyBinding::new("space", Toggle, None),
            KeyBinding::new(
                if cfg!(windows) { "ctrl-c" } else { "cmd-c" },
                CopyText,
                None,
            ),
        ]);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(580.), px(610.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(520.), px(560.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Cipetpet".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |w, cx| cx.new(|cx| MicApp::new(w, cx)),
        )
        .unwrap();
        cx.activate(true);
    });
}

#[::core::prelude::v1::test]
fn local_audio() {
    let (x, rate) = decode_file(std::path::Path::new(
        "../cipetpet/test/fixtures/audio/clip01.wav",
    ))
    .unwrap();
    assert_eq!((x.len(), rate), (35802, 16000));
    if let Some(p) = std::env::var_os("TEST_M4A") {
        let (x, rate) = decode_file(std::path::Path::new(&p)).unwrap();
        assert!(x.len() > rate as usize * 2);
    }
}
