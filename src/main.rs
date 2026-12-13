mod data;
mod ui;

use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use data::{AppGroup, FlatpakApp, MemInfo, RpmPkg};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Running,
    Flatpak,
    Rpm,
}

pub enum ConfirmAction {
    KillApp {
        name: String,
        pids: Vec<u32>,
        flatpak_id: Option<String>,
        force: bool,
        critical: bool,
        unlock_at: Option<Instant>,
    },
    UninstallFlatpak {
        name: String,
        id: String,
        scope: String,
        size: String,
    },
    CriticalRpmGate {
        name: String,
        preview: Vec<String>,
        critical: Vec<String>,
        unlock_at: Instant,
    },
    RemoveRpm {
        name: String,
        preview: Vec<String>,
        critical: Vec<String>,
    },
}

impl ConfirmAction {
    pub fn remaining_ms(&self) -> u64 {
        let unlock = match self {
            ConfirmAction::KillApp { unlock_at, .. } => *unlock_at,
            ConfirmAction::CriticalRpmGate { unlock_at, .. } => Some(*unlock_at),
            _ => None,
        };
        let Some(at) = unlock else {
            return 0;
        };
        let now = Instant::now();
        if now >= at {
            0
        } else {
            at.duration_since(now).as_millis() as u64
        }
    }

    pub fn remaining_secs(&self) -> u64 {
        let ms = self.remaining_ms();
        if ms == 0 { 0 } else { (ms + 999) / 1000 }
    }

    pub fn timer_ratio(&self) -> f64 {
        (self.remaining_ms() as f64 / 5000.0).clamp(0.0, 1.0)
    }
}

enum BgMsg {
    Flatpaks(Vec<FlatpakApp>),
    Rpms(Vec<RpmPkg>),
    ActionDone {
        ok: bool,
        msg: String,
        reload: Tab,
    },
}

pub struct App {
    pub tab: Tab,
    pub mem: MemInfo,
    pub running: Vec<AppGroup>,
    pub flatpaks: Vec<FlatpakApp>,
    pub flatpaks_loaded: bool,
    pub rpms: Vec<RpmPkg>,
    pub rpms_loaded: bool,
    pub selected: usize,
    pub query: String,
    pub searching: bool,
    pub status: Option<(String, bool)>,
    pub confirm: Option<ConfirmAction>,
    fp_info_cache: HashMap<String, String>,
    rpm_info_cache: HashMap<String, String>,
    bg_tx: Sender<BgMsg>,
    bg_rx: Receiver<BgMsg>,
    last_refresh: Instant,
}

impl App {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let tx_fp = tx.clone();
        thread::spawn(move || {
            let _ = tx_fp.send(BgMsg::Flatpaks(data::load_flatpaks()));
        });
        let tx_rpm = tx.clone();
        thread::spawn(move || {
            let _ = tx_rpm.send(BgMsg::Rpms(data::load_rpms()));
        });

        Self {
            tab: Tab::Running,
            mem: data::read_meminfo(),
            running: data::load_running_apps(&[]),
            flatpaks: Vec::new(),
            flatpaks_loaded: false,
            rpms: Vec::new(),
            rpms_loaded: false,
            selected: 0,
            query: String::new(),
            searching: false,
            status: None,
            confirm: None,
            fp_info_cache: HashMap::new(),
            rpm_info_cache: HashMap::new(),
            bg_tx: tx,
            bg_rx: rx,
            last_refresh: Instant::now(),
        }
    }

    fn poll_bg(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgMsg::Flatpaks(list) => {
                    self.flatpaks = list;
                    self.flatpaks_loaded = true;
                    self.running = data::load_running_apps(&self.flatpaks);
                }
                BgMsg::Rpms(list) => {
                    self.rpms = list;
                    self.rpms_loaded = true;
                }
                BgMsg::ActionDone { ok, msg, reload } => {
                    self.status = Some((msg, !ok));
                    if ok && !self.query.is_empty() {
                        self.query.clear();
                        self.selected = 0;
                    }
                    match reload {
                        Tab::Flatpak => {
                            self.fp_info_cache.clear();
                            let tx = self.bg_tx.clone();
                            thread::spawn(move || {
                                let _ = tx.send(BgMsg::Flatpaks(data::load_flatpaks()));
                            });
                        }
                        Tab::Rpm => {
                            self.rpm_info_cache.clear();
                            let tx = self.bg_tx.clone();
                            thread::spawn(move || {
                                let _ = tx.send(BgMsg::Rpms(data::load_rpms()));
                            });
                        }
                        Tab::Running => {}
                    }
                }
            }
        }
    }

    pub fn filtered_running(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.running
            .iter()
            .enumerate()
            .filter(|(_, g)| q.is_empty() || g.name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn filtered_flatpaks(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.flatpaks
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                q.is_empty()
                    || f.name.to_lowercase().contains(&q)
                    || f.id.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn filtered_rpms(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.rpms
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.summary.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn current_len(&self) -> usize {
        match self.tab {
            Tab::Running => self.filtered_running().len(),
            Tab::Flatpak => self.filtered_flatpaks().len(),
            Tab::Rpm => self.filtered_rpms().len(),
        }
    }

    fn switch_tab(&mut self, tab: Tab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.selected = 0;
        self.query.clear();
        self.searching = false;
        self.status = None;
        self.ensure_loaded();
    }

    fn next_tab(&mut self) {
        let next = match self.tab {
            Tab::Running => Tab::Flatpak,
            Tab::Flatpak => Tab::Rpm,
            Tab::Rpm => Tab::Running,
        };
        self.switch_tab(next);
    }

    fn prev_tab(&mut self) {
        let prev = match self.tab {
            Tab::Running => Tab::Rpm,
            Tab::Flatpak => Tab::Running,
            Tab::Rpm => Tab::Flatpak,
        };
        self.switch_tab(prev);
    }

    fn ensure_loaded(&mut self) {
        self.poll_bg();
    }

    fn refresh_current(&mut self) {
        self.mem = data::read_meminfo();
        match self.tab {
            Tab::Running => {
                self.running = data::load_running_apps(&self.flatpaks);
                let tx = self.bg_tx.clone();
                thread::spawn(move || {
                    let _ = tx.send(BgMsg::Flatpaks(data::load_flatpaks()));
                });
            }
            Tab::Flatpak => {
                self.flatpaks = data::load_flatpaks();
                self.flatpaks_loaded = true;
                self.fp_info_cache.clear();
            }
            Tab::Rpm => {
                self.rpms = data::load_rpms();
                self.rpms_loaded = true;
                self.rpm_info_cache.clear();
            }
        }
        self.last_refresh = Instant::now();
    }

    pub fn get_flatpak_info(&mut self, id: &str) -> String {
        if let Some(cached) = self.fp_info_cache.get(id) {
            return cached.clone();
        }
        let info = data::load_flatpak_info(id);
        self.fp_info_cache.insert(id.to_string(), info.clone());
        info
    }

    pub fn get_rpm_info(&mut self, name: &str) -> String {
        if let Some(cached) = self.rpm_info_cache.get(name) {
            return cached.clone();
        }
        let info = data::load_rpm_info(name);
        self.rpm_info_cache.insert(name.to_string(), info.clone());
        info
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.current_len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let cur = self.selected as isize;
        let next = (cur + delta).clamp(0, len as isize - 1);
        self.selected = next as usize;
    }

    fn request_kill(&mut self, force: bool) {
        if self.tab != Tab::Running {
            return;
        }
        let filtered = self.filtered_running();
        if let Some(&idx) = filtered.get(self.selected) {
            let g = &self.running[idx];
            let critical = ui::is_critical_proc(&g.name);
            let unlock_at = critical.then(|| Instant::now() + Duration::from_secs(5));
            self.confirm = Some(ConfirmAction::KillApp {
                name: g.name.clone(),
                pids: g.pids(),
                flatpak_id: g.flatpak_id.clone(),
                force,
                critical,
                unlock_at,
            });
        }
    }

    fn request_uninstall(&mut self) {
        match self.tab {
            Tab::Flatpak => {
                let filtered = self.filtered_flatpaks();
                if let Some(&idx) = filtered.get(self.selected) {
                    let fp = &self.flatpaks[idx];
                    self.confirm = Some(ConfirmAction::UninstallFlatpak {
                        name: fp.name.clone(),
                        id: fp.id.clone(),
                        scope: fp.scope.clone(),
                        size: fp.size.clone(),
                    });
                }
            }
            Tab::Rpm => {
                let filtered = self.filtered_rpms();
                if let Some(&idx) = filtered.get(self.selected) {
                    let name = self.rpms[idx].name.clone();
                    let preview = data::preview_rpm_remove(&name);
                    let (critical, _has_deps) = ui::detect_rpm_warnings(&preview);
                    if !critical.is_empty() {
                        self.confirm = Some(ConfirmAction::CriticalRpmGate {
                            name,
                            preview,
                            critical,
                            unlock_at: Instant::now() + Duration::from_secs(5),
                        });
                    } else {
                        self.confirm = Some(ConfirmAction::RemoveRpm {
                            name,
                            preview,
                            critical,
                        });
                    }
                }
            }
            Tab::Running => {}
        }
    }

    fn execute_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::KillApp {
                name,
                pids,
                flatpak_id,
                force,
                ..
            } => {
                let res = if let Some(ref fid) = flatpak_id {
                    data::kill_flatpak(fid)
                        .map(|_| pids.len())
                        .or_else(|_| data::kill_pids(&pids, force))
                } else {
                    data::kill_pids(&pids, force)
                };
                match res {
                    Ok(n) => {
                        let verb = if force { "Force killed" } else { "Closed" };
                        self.status = Some((format!("{verb} {name} ({n} proc)"), false));
                        self.running = data::load_running_apps(&self.flatpaks);
                        self.mem = data::read_meminfo();
                    }
                    Err(e) => self.status = Some((format!("Failed: {e}"), true)),
                }
            }
            ConfirmAction::UninstallFlatpak {
                name, id, scope, ..
            } => {
                self.status = Some((format!("Uninstalling {name}…"), false));
                let tx = self.bg_tx.clone();
                thread::spawn(move || {
                    let (ok, msg) = match data::uninstall_flatpak_bg(&id, &scope) {
                        Ok(()) => (true, format!("Uninstalled {name}")),
                        Err(e) => (false, format!("Flatpak uninstall failed: {e}")),
                    };
                    let _ = tx.send(BgMsg::ActionDone {
                        ok,
                        msg,
                        reload: Tab::Flatpak,
                    });
                });
            }
            ConfirmAction::CriticalRpmGate {
                name,
                preview,
                critical,
                ..
            } => {
                self.confirm = Some(ConfirmAction::RemoveRpm {
                    name,
                    preview,
                    critical,
                });
            }
            ConfirmAction::RemoveRpm { name, .. } => {
                self.status = Some((format!("Removing {name}… (check auth prompt)"), false));
                let tx = self.bg_tx.clone();
                thread::spawn(move || {
                    let (ok, msg) = match data::remove_rpm_pkexec(&name) {
                        Ok(()) => (true, format!("Removed {name}")),
                        Err(e) => (false, format!("Remove failed: {e}")),
                    };
                    let _ = tx.send(BgMsg::ActionDone {
                        ok,
                        msg,
                        reload: Tab::Rpm,
                    });
                });
            }
        }
    }
}

fn main() -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;

    let res = run_app(&mut terminal);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    res
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> io::Result<()> {
    let mut app = App::new();

    loop {
        app.poll_bg();
        if app.tab == Tab::Running && app.last_refresh.elapsed() >= Duration::from_secs(3) {
            app.mem = data::read_meminfo();
            app.running = data::load_running_apps(&app.flatpaks);
            let tx = app.bg_tx.clone();
            thread::spawn(move || {
                let _ = tx.send(BgMsg::Flatpaks(data::load_flatpaks()));
            });
            app.last_refresh = Instant::now();
        }

        let mut areas = None;
        terminal.draw(|frame| {
            areas = Some(ui::draw(frame, &mut app));
        })?;
        let areas = areas.unwrap();

        let poll_ms = if app
            .confirm
            .as_ref()
            .map(|c| c.remaining_ms() > 0)
            .unwrap_or(false)
        {
            50
        } else {
            200
        };
        if !event::poll(Duration::from_millis(poll_ms))? {
            continue;
        }

        match event::read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    return Ok(());
                }

                if let Some(action) = app.confirm.take() {
                    match key.code {
                        KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                            if action.remaining_secs() > 0 {
                                app.confirm = Some(action);
                            } else {
                                app.execute_confirm(action);
                            }
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                            app.status = Some(("Cancelled".to_string(), false));
                        }
                        _ => app.confirm = Some(action),
                    }
                    continue;
                }

                if app.searching {
                    match key.code {
                        KeyCode::Esc => {
                            app.query.clear();
                            app.selected = 0;
                            app.searching = false;
                        }
                        KeyCode::Enter => {
                            app.searching = false;
                        }
                        KeyCode::Down => app.move_selection(1),
                        KeyCode::Up => app.move_selection(-1),
                        KeyCode::PageDown => app.move_selection(10),
                        KeyCode::PageUp => app.move_selection(-10),
                        KeyCode::Backspace => {
                            app.query.pop();
                            app.selected = 0;
                        }
                        KeyCode::Char(c) => {
                            app.query.push(c);
                            app.selected = 0;
                        }
                        _ => {}
                    }
                    continue;
                }

                app.status = None;
                match key.code {
                    KeyCode::Char('q') => return Ok(()),
                    KeyCode::Esc => {
                        if !app.query.is_empty() {
                            app.query.clear();
                            app.selected = 0;
                        } else {
                            return Ok(());
                        }
                    }
                    KeyCode::Char('1') => app.switch_tab(Tab::Running),
                    KeyCode::Char('2') => app.switch_tab(Tab::Flatpak),
                    KeyCode::Char('3') => app.switch_tab(Tab::Rpm),
                    KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => app.next_tab(),
                    KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => app.prev_tab(),
                    KeyCode::Down => app.move_selection(1),
                    KeyCode::Up => app.move_selection(-1),
                    KeyCode::PageDown => app.move_selection(10),
                    KeyCode::PageUp => app.move_selection(-10),
                    KeyCode::Home | KeyCode::Char('g') => app.selected = 0,
                    KeyCode::End | KeyCode::Char('G') => {
                        let len = app.current_len();
                        if len > 0 {
                            app.selected = len - 1;
                        }
                    }
                    KeyCode::Char('/') => app.searching = true,
                    KeyCode::Char('r') => {
                        app.refresh_current();
                        app.status = Some(("Refreshed".to_string(), false));
                    }
                    KeyCode::Char('k') => {
                        if app.tab == Tab::Running {
                            app.request_kill(false);
                        }
                    }
                    KeyCode::Char('K') => {
                        if app.tab == Tab::Running {
                            app.request_kill(true);
                        }
                    }
                    KeyCode::Char('u') | KeyCode::Char('d') => {
                        app.request_uninstall();
                    }
                    _ => {}
                }
            }
            Event::Mouse(mouse) => {
                if app.confirm.is_some() {
                    continue;
                }
                match mouse.kind {
                    MouseEventKind::ScrollDown => app.move_selection(3),
                    MouseEventKind::ScrollUp => app.move_selection(-3),
                    MouseEventKind::Down(MouseButton::Left) => {
                        let col = mouse.column;
                        let row = mouse.row;
                        for (i, rect) in areas.tab_rects.iter().enumerate() {
                            if col >= rect.x
                                && col < rect.x + rect.width
                                && row >= rect.y
                                && row < rect.y + rect.height
                            {
                                let tab = match i {
                                    0 => Tab::Running,
                                    1 => Tab::Flatpak,
                                    _ => Tab::Rpm,
                                };
                                app.switch_tab(tab);
                            }
                        }
                        let la = areas.list_area;
                        if col > la.x
                            && col < la.x + la.width.saturating_sub(1)
                            && row > la.y
                            && row < la.y + la.height.saturating_sub(1)
                        {
                            let idx = (row - la.y - 1) as usize;
                            if idx < app.current_len() {
                                app.selected = idx;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
