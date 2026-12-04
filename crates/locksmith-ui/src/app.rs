//! The File Locksmith window: layout and behavior of `MainWindow.xaml` / `MainPage.xaml`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use locksmith_core::display::{describe_paths, files_text, is_system_user, paths_text};
use locksmith_core::strings as gs;
use locksmith_core::strings::ui as s;
use locksmith_core::{ProcessResult, ScanReport};
use locksmith_ipc::RelaunchOutcome;
use locksmith_windows::Scanner;
use locksmith_windows::process::{TerminateError, image_path, shell_process_id, terminate, wait_any_exit};
use windows_reactor::*;

use crate::icons::IconCache;
use crate::log;

pub struct Launch {
    pub paths: Vec<String>,
    pub elevated: bool,
}
pub static LAUNCH: OnceLock<Launch> = OnceLock::new();

static ICON_ICO: &[u8] = include_bytes!("../../../packaging/assets/icon.ico");
static ICON_PNG: &[u8] = include_bytes!("../../../packaging/assets/icon-256.png");

#[derive(Clone)]
pub struct Row {
    key: u64,
    result: ProcessResult,
    icon: Option<EncodedImage>,
}

#[derive(Clone)]
pub enum Msg {
    Load,
    Loaded(u64, Vec<Row>, bool),
    Exited(u64, (u32, u64)),
    EndTask(u64),
    RestartElevated,
    OpenRepo,
    RestartDone(bool),
    PathsDialog(bool),
    FilesDialog(Option<u64>),
    Scheme(ColorScheme),
    Noop,
}

pub struct Locksmith {
    paths: Vec<String>,
    elevated: bool,
    loading: bool,
    rows: Vec<Row>,
    generation: u64,
    scan_task: Option<ComponentTask>,
    watch_task: Option<ComponentTask>,
    paths_open: bool,
    files_open: Option<u64>,
    scheme: ColorScheme,
}

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// Top-left (physical pixels) that centers a window with the given client size (DIPs) in the work area of the monitor
/// the mouse is on (that is where the Explorer click that started us happened). `None` if the system cannot say.
fn centered_position(client_w: f64, client_h: f64) -> Option<ScreenPoint> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, SM_CXPADDEDBORDER, SM_CXSIZEFRAME};

    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: valid out pointer.
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return None;
    }
    // SAFETY: plain value argument; NEAREST always yields a monitor.
    let monitor = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        dwFlags: 0,
    };
    // SAFETY: `info.cbSize` is set; valid out pointer.
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: valid monitor and out pointers.
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } != 0 {
        dpi_x = 96;
    }
    let scale = f64::from(dpi_x) / 96.0;
    // Outer size: the title bar is drawn inside the client area (extended title bar), so only the invisible
    // resize borders are added: left, right and bottom (measured: 664x600 DIP client -> 680x608 outer at 100%).
    // SAFETY: plain value arguments.
    let border =
        unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi_x) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi_x) };
    let w = (client_w * scale).round() as i32 + 2 * border;
    let h = (client_h * scale).round() as i32 + border;
    let work = info.rcWork;
    // Never start with the title bar above or the window left of the work area.
    let x = (work.left + (work.right - work.left - w) / 2).max(work.left);
    let y = (work.top + (work.bottom - work.top - h) / 2).max(work.top);
    Some(ScreenPoint::new(x, y))
}

fn icon_file() -> Option<String> {
    let dir = std::env::temp_dir().join("FileLocksmithRS");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("icon-{}.ico", env!("CARGO_PKG_VERSION")));
    if std::fs::metadata(&path).map(|m| m.len() as usize != ICON_ICO.len()).unwrap_or(true) {
        std::fs::write(&path, ICON_ICO).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

fn glyph(g: &str, size: f64) -> FontIcon {
    FontIcon::new().glyph(g).font_size(size)
}

/// Button without any chrome (the original's `ControlTemplate` is just a `TextBlock`).
fn chromeless() -> ResourceOverrides {
    let t = Color::transparent();
    ResourceOverrides::new()
        .set("ButtonBackground", t)
        .set("ButtonBackgroundPointerOver", t)
        .set("ButtonBackgroundPressed", t)
        .set("ButtonBackgroundDisabled", t)
        .set("ButtonBorderBrush", t)
        .set("ButtonBorderBrushPointerOver", t)
        .set("ButtonBorderBrushPressed", t)
        .set("ButtonBorderBrushDisabled", t)
        .set("ButtonBorderThickness", Thickness::uniform(0.0))
}

/// Fluent card colors (measured from the reference UI; WinUI 3 `CardBackgroundFillColor*`,
/// `CardStrokeColorDefault`). `ResourceOverrides` can only carry fixed colors, so they are chosen
/// per color scheme and re-issued when the scheme changes.
#[derive(Clone, Copy)]
struct Palette {
    header: Color,
    header_hover: Color,
    row: Color,
    outline: Color,
    separator: Color,
}

fn palette(scheme: ColorScheme) -> Palette {
    match scheme {
        ColorScheme::Dark => Palette {
            header: Color::argb(0x08, 255, 255, 255),
            header_hover: Color::argb(0x0D, 255, 255, 255),
            row: Color::argb(0x0D, 255, 255, 255),
            outline: Color::argb(0x12, 255, 255, 255),
            separator: Color::argb(0x19, 0, 0, 0),
        },
        _ => Palette {
            header: Color::argb(0x80, 0xF9, 0xF9, 0xF9),
            header_hover: Color::argb(0x4D, 0xF9, 0xF9, 0xF9),
            row: Color::argb(0xB3, 255, 255, 255),
            outline: Color::argb(0x0F, 0, 0, 0),
            separator: Color::argb(0x0F, 0, 0, 0),
        },
    }
}

/// `SettingsCard` item row inside the expander: label left, value right, 1px separator below.
fn card_row(p: Palette, last: bool, label: impl Into<View>, right: impl Into<View>) -> View {
    Border::new()
        .background(Brush::Solid(p.row))
        .border_brush(Brush::Solid(if last { p.outline } else { p.separator }))
        .border_thickness(Thickness::new(1.0, 0.0, 1.0, 1.0))
        .corner_radius(if last { CornerRadius::new(0.0, 0.0, 4.0, 4.0) } else { CornerRadius::uniform(0.0) })
        .padding(Thickness::new(57.0, 0.0, 43.0, 0.0))
        .min_height(52.0)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .content(Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
            Border::new().vertical_alignment(VerticalAlignment::Center).content(label.into()),
            Border::new().grid_column(1).vertical_alignment(VerticalAlignment::Center).content(right.into()),
        )))
        .into()
}

fn secondary_text(text: String) -> TextBlock {
    TextBlock::new()
        .text(text)
        .is_text_selection_enabled(true)
        .foreground(Brush::Theme(ThemeBrush::PrimaryText))
        .opacity(0.7)
}

fn process_card(row: &Row, p: Palette, ctx: &ViewContext<Locksmith>) -> View {
    let key = row.key;
    let r = &row.result;

    let icon: View = match &row.icon {
        Some(img) => Image::new()
            .source_data(img.clone())
            .width(16.0)
            .height(16.0)
            .vertical_alignment(VerticalAlignment::Center)
            .into(),
        None => Border::new().width(16.0).height(16.0).into(),
    };

    let mut right: Vec<View> = Vec::new();
    if is_system_user(&r.user) {
        right.push(
            View::from(glyph("\u{E7BA}", 16.0).foreground(Brush::Theme(ThemeBrush::SystemCritical)))
                .tooltip(s::SYSTEM_USER_WARNING),
        );
    }
    let is_shell = shell_process_id() == Some(r.pid);
    let end_task: View = Button::new()
        .min_width(128.0)
        .automation_name(s::END_TASK)
        .is_enabled(!is_shell)
        .on_click(ctx.message(Msg::EndTask(key)))
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((glyph("\u{F140}", 16.0), s::END_TASK)),
        )
        .into();
    right.push(if is_shell { end_task.tooltip(s::SHELL_PROCESS_WARNING) } else { end_task });

    let header = Grid::new()
        .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .min_height(68.0)
        .margin(Thickness::new(0.0, 0.0, -16.0, 0.0))
        .children((
            icon,
            TextBlock::new()
                .text(r.name.clone())
                .is_text_selection_enabled(true)
                .grid_column(1)
                .margin(Thickness::new(8.0, 0.0, 0.0, 0.0))
                .vertical_alignment(VerticalAlignment::Center),
            StackPanel::new()
                .grid_column(2)
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .vertical_alignment(VerticalAlignment::Center)
                .children(right),
        ));

    // The stock template pads the content by 16 on every side; the settings card items are flush.
    let body = StackPanel::new().margin(Thickness::uniform(-16.0)).children((
        card_row(p, false, s::PROCESS_ID, secondary_text(r.pid.to_string())),
        card_row(p, false, s::USER, secondary_text(r.user.clone())),
        card_row(
            p,
            true,
            format!("{} ({})", s::FILES, r.files.len()),
            Button::new()
                .content(s::SHOW_PROCESS_FILES)
                .automation_name(s::SHOW_PROCESS_FILES)
                .on_click(ctx.message(Msg::FilesDialog(Some(key)))),
        ),
    ));

    let none = Color::transparent();
    Expander::new()
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
        .resource_overrides(
            ResourceOverrides::new()
                .set("ExpanderHeaderBackground", p.header)
                .set("ExpanderHeaderBackgroundPointerOver", p.header_hover)
                .set("ExpanderHeaderBackgroundPressed", p.header)
                .set("ExpanderHeaderBorderBrush", p.outline)
                .set("ExpanderHeaderBorderBrushPointerOver", p.outline)
                .set("ExpanderHeaderBorderBrushPressed", p.outline)
                .set("ExpanderContentPadding", Thickness::uniform(0.0))
                .set("ExpanderContentBackground", none)
                .set("ExpanderContentBorderBrush", none)
                .set("ExpanderContentBorderThickness", Thickness::uniform(0.0))
                .set("ExpanderChevronBackground", none)
                .set("ExpanderChevronBackgroundPointerOver", none)
                .set("ExpanderChevronBackgroundPressed", none)
                .set("ExpanderChevronBorderBrush", none)
                .set("ExpanderChevronBorderBrushPointerOver", none)
                .set("ExpanderChevronBorderBrushPressed", none)
                .set("ExpanderChevronPointerOverBackground", none)
                .set("ExpanderChevronPressedBackground", none)
                .set("ExpanderChevronPointerOverBorderBrush", none)
                .set("ExpanderChevronPressedBorderBrush", none)
                .set("ExpanderHeaderPointerOverBackground", p.header_hover)
                .set("ExpanderHeaderPressedBackground", p.header),
        )
        .header(header)
        .content(body)
        .into()
}

fn build_rows(report: ScanReport) -> Vec<Row> {
    let mut icons = IconCache::default();
    report
        .processes
        .into_iter()
        .map(|result| {
            let icon = image_path(result.pid).and_then(|p| icons.get(&p)).map(|png| EncodedImage::new(png.to_vec()));
            Row { key: NEXT_KEY.fetch_add(1, Ordering::Relaxed), result, icon }
        })
        .collect()
}

impl Locksmith {
    fn start_load(&mut self, c: &ComponentContext<Self>) {
        // The original's AsyncRelayCommand ignores Reload while a load is running.
        if self.loading {
            return;
        }
        self.loading = true;
        self.rows.clear();
        self.watch_task = None; // cancels the exit watcher
        self.generation += 1;
        let generation = self.generation;
        let paths = self.paths.clone();
        self.scan_task = Some(c.spawn_background(move |_cancel| {
            let report = Scanner::default().scan(&paths);
            let complete = report.status.is_complete();
            if !complete {
                log::warn(&format!("Scan incomplete: {:?}", report.status));
            }
            Msg::Loaded(generation, build_rows(report), complete)
        }));
    }

    fn start_watch(&mut self, c: &ComponentContext<Self>) {
        self.watch_task = None;
        if self.rows.is_empty() {
            return;
        }
        let generation = self.generation;
        let targets: Vec<(u32, u64)> = self.rows.iter().map(|r| (r.result.pid, r.result.start_time)).collect();
        self.watch_task =
            Some(c.spawn_background(move |cancel| match wait_any_exit(&targets, &|| cancel.is_cancelled()) {
                Some(i) => Msg::Exited(generation, targets[i]),
                None => Msg::Noop,
            }));
    }
}

impl Component for Locksmith {
    type Input = ();
    type Message = Msg;

    fn create(_input: &(), c: &ComponentContext<Self>) -> Self {
        let launch = LAUNCH.get();
        let mut me = Self {
            paths: launch.map(|l| l.paths.clone()).unwrap_or_default(),
            elevated: launch.is_some_and(|l| l.elevated),
            loading: false,
            rows: Vec::new(),
            generation: 0,
            scan_task: None,
            watch_task: None,
            paths_open: false,
            files_open: None,
            scheme: ColorScheme::Dark,
        };
        // `Loaded` event of the page: load once the window is up.
        me.start_load(c);
        me
    }

    fn update(&mut self, msg: Msg, c: &ComponentContext<Self>) {
        match msg {
            Msg::Load => self.start_load(c),
            Msg::Loaded(generation, rows, _complete) => {
                if generation != self.generation {
                    return;
                }
                self.rows = rows;
                self.loading = false;
                self.scan_task = None;
                self.start_watch(c);
            }
            Msg::Exited(generation, (pid, start)) => {
                if generation != self.generation {
                    return;
                }
                self.rows.retain(|r| !(r.result.pid == pid && r.result.start_time == start));
                if self.files_open.is_some_and(|k| !self.rows.iter().any(|r| r.key == k)) {
                    self.files_open = None;
                }
                self.start_watch(c);
            }
            Msg::EndTask(key) => {
                let Some(row) = self.rows.iter().find(|r| r.key == key) else { return };
                let (pid, start, name) = (row.result.pid, row.result.start_time, row.result.name.clone());
                // Only the process the user clicked, only if it is still the same instance.
                // .NET's Process.Kill() terminates with exit code -1.
                match terminate(pid, start, u32::MAX) {
                    Ok(()) => log::info(&format!("Terminated {name} ({pid})")),
                    Err(TerminateError::Gone) => {
                        log::warn(&format!("{name} ({pid}) is already gone"));
                        self.rows.retain(|r| r.key != key);
                        self.start_watch(c);
                    }
                    Err(e) => log::error(&format!("Couldn't kill process {name} with PID {pid}: {e:?}")),
                }
            }
            Msg::RestartElevated => {
                let paths = self.paths.clone();
                // Blocks until the elevated instance has read the request; keep it off the UI thread.
                let _ = c.spawn_background(move |_| {
                    let exe = std::env::current_exe().unwrap_or_default();
                    match locksmith_ipc::relaunch_elevated_with_paths(&exe, &paths) {
                        RelaunchOutcome::Started => Msg::RestartDone(true),
                        RelaunchOutcome::Cancelled => {
                            log::info("Elevation was cancelled.");
                            Msg::RestartDone(false)
                        }
                        RelaunchOutcome::Failed(e) => {
                            log::error(&format!("Couldn't restart as elevated (error {e})."));
                            Msg::RestartDone(false)
                        }
                    }
                });
            }
            Msg::RestartDone(started) => {
                if started {
                    std::process::exit(0);
                }
            }
            Msg::PathsDialog(open) => self.paths_open = open,
            Msg::FilesDialog(key) => self.files_open = key,
            Msg::Scheme(scheme) => self.scheme = scheme,
            Msg::OpenRepo => {
                if !locksmith_windows::shell_open::open_url(gs::APP_REPO_URL) {
                    log::warn(&format!("could not open {}", gs::APP_REPO_URL));
                }
            }
            Msg::Noop => {}
        }
    }

    fn view(&self, _input: &(), ctx: &mut ViewContext<Self>) -> View {
        let title = if self.elevated { s::APP_ADMIN_TITLE } else { s::APP_TITLE };
        ctx.window_title(title);
        let mut visuals = WindowVisuals::new()
            .backdrop(SystemBackdrop::Mica)
            .theme(WindowTheme::System)
            .client_size(664.0, 600.0)
            .constraints(WindowConstraints { min_width: Some(466.0), min_height: Some(288.0), ..Default::default() });
        if let Some(icon) = icon_file() {
            visuals = visuals.icon(icon);
        }
        // Read only from the first declaration: the window opens centered on the screen the user is working on.
        if let Some(position) = centered_position(664.0, 600.0) {
            visuals = visuals.initial_position(position);
        }
        ctx.window_visuals(visuals);
        ctx.on_color_scheme(ctx.callback(Msg::Scheme));
        let pal = palette(self.scheme);

        // --- top row: selected paths button (left), reload / restart-as-admin (right) ---
        let paths_button = Button::new()
            .padding(0.0)
            .horizontal_alignment(HorizontalAlignment::Left)
            .resource_overrides(chromeless())
            .automation_name(s::SELECTED_FILES_DIALOG_TITLE)
            .on_click(ctx.message(Msg::PathsDialog(true)))
            .content(
                TextBlock::new()
                    .text(describe_paths(&self.paths))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .foreground(Brush::Theme(ThemeBrush::PrimaryText))
                    .text_trimming(TextTrimming::CharacterEllipsis),
            );
        let paths_button = View::from(paths_button).tooltip(s::PATHS_TOOLTIP);

        let mut right: Vec<View> = vec![
            View::from(
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .automation_name(s::RELOAD)
                    .is_enabled(!self.loading)
                    .on_click(ctx.message(Msg::Load))
                    .content(glyph("\u{E72C}", 16.0)),
            )
            .tooltip(s::RELOAD),
        ];
        if !self.elevated {
            right.push(
                View::from(
                    Button::new()
                        .style(ButtonStyle::Subtle)
                        .automation_name(s::RESTART_AS_ADMIN)
                        .on_click(ctx.message(Msg::RestartElevated))
                        .content(glyph("\u{E7EF}", 16.0)),
                )
                .tooltip(s::RESTART_AS_ADMIN),
            );
        }
        let top = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .margin(Thickness::new(16.0, 0.0, 16.0, 0.0))
            .children((
                paths_button,
                StackPanel::new()
                    .grid_column(1)
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .children(right),
            ));

        // --- list / empty state / progress ---
        let list: View = if self.loading {
            Border::new().into()
        } else if self.rows.is_empty() {
            StackPanel::new()
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .spacing(8.0)
                .children((
                    View::from(
                        Button::new()
                            .style(ButtonStyle::Subtle)
                            .automation_name(s::RELOAD)
                            .horizontal_alignment(HorizontalAlignment::Center)
                            .on_click(ctx.message(Msg::Load))
                            .content(glyph("\u{E9F3}", 32.0)),
                    )
                    .tooltip(s::RELOAD),
                    TextBlock::new()
                        .text(s::EMPTY_LIST)
                        .foreground(Brush::Theme(ThemeBrush::PrimaryText))
                        .opacity(0.7)
                        .horizontal_alignment(HorizontalAlignment::Center),
                ))
                .into()
        } else {
            ScrollViewer::new()
                .content(
                    Border::new().padding(Thickness::new(16.0, 0.0, 12.0, 12.0)).content(
                        ItemsRepeater::new()
                            .items(self.rows.iter().map(|r| KeyedView::new(r.key, process_card(r, pal, ctx)))),
                    ),
                )
                .into()
        };

        let content = Grid::new().grid_row(1).children((
            list,
            ProgressRing::new()
                .width(48.0)
                .height(48.0)
                .is_active(self.loading)
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center),
        ));

        // --- footer: version, author and project link (an addition to the original layout) ---
        let footer = StackPanel::new()
            .grid_row(2)
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .margin(Thickness::new(16.0, 0.0, 16.0, 8.0))
            .children((
                TextBlock::new()
                    .text(format!("{} v{} \u{00B7} {} \u{00B7}", gs::APP_NAME, gs::APP_VERSION, gs::APP_AUTHOR))
                    .font_size(12.0)
                    .opacity(0.7)
                    .vertical_alignment(VerticalAlignment::Center),
                View::from(
                    Button::new()
                        .padding(0.0)
                        .resource_overrides(chromeless())
                        .automation_name("GitHub")
                        .on_click(ctx.message(Msg::OpenRepo))
                        .content(
                            TextBlock::new()
                                .text("GitHub")
                                .font_size(12.0)
                                .foreground(Brush::Theme(ThemeBrush::Accent))
                                .vertical_alignment(VerticalAlignment::Center),
                        ),
                )
                .tooltip(gs::APP_REPO_URL),
            ));

        let page = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .row_spacing(8.0)
            .children((top, content, footer));

        let selected_dialog = ContentDialog::new()
            .is_open(self.paths_open)
            .title(s::SELECTED_FILES_DIALOG_TITLE)
            .close_button_text(s::CLOSE)
            .on_closed(ctx.callback(|_r: ContentDialogResult| Msg::PathsDialog(false)))
            .content(
                TextBlock::new()
                    .text(paths_text(&self.paths))
                    .is_text_selection_enabled(true)
                    .text_wrapping(TextWrapping::Wrap),
            );

        let files_dialog = {
            let text = self
                .files_open
                .and_then(|k| self.rows.iter().find(|r| r.key == k))
                .map(|r| files_text(&r.result))
                .unwrap_or_default();
            ContentDialog::new()
                .is_open(self.files_open.is_some())
                .title(s::PROCESS_FILES_DIALOG_TITLE)
                .close_button_text(s::CLOSE)
                .on_closed(ctx.callback(|_r: ContentDialogResult| Msg::FilesDialog(None)))
                .content(ScrollViewer::new().horizontal_scroll_bar_visibility(ScrollBarVisibility::Auto).content(
                    Border::new().padding(16.0).content(TextBlock::new().text(text).is_text_selection_enabled(true)),
                ))
        };

        let root = Grid::new().rows([GridLength::Auto, GridLength::STAR]).row_spacing(16.0).children((
            TitleBar::new().title(title).icon(Icon::image_data(EncodedImage::from_static(ICON_PNG))),
            Border::new().grid_row(1).content(View::from(page).content_dialog(selected_dialog)),
        ));
        root.content_dialog(files_dialog)
    }
}
