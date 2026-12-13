use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph, Wrap,
};

use crate::{App, ConfirmAction, Tab};

// Noctalia m3-monochrome + translucent Kitty palette
pub const FG: Color = Color::Rgb(0xE4, 0xE4, 0xE7);
pub const FG_MUTED: Color = Color::Rgb(0xA1, 0xA1, 0xAA);
pub const SURFACE_HI: Color = Color::Rgb(0x2E, 0x2D, 0x2E);
pub const BORDER_DIM: Color = Color::Rgb(0x3F, 0x3F, 0x46);
pub const ACCENT_GREEN: Color = Color::Rgb(0xB8, 0xBB, 0x26);
pub const ACCENT_YELLOW: Color = Color::Rgb(0xFA, 0xBD, 0x2F);
pub const ACCENT_RED: Color = Color::Rgb(0xFB, 0x49, 0x34);

pub struct UiAreas {
    pub tab_rects: [Rect; 3],
    pub list_area: Rect,
}

pub const CRITICAL_PROCS: &[&str] = &[
    "niri",
    "noctalia",
    "kitty",
    "kitten",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "systemd",
    "dbus-broker",
    "dbus-broker-lau",
    "oo7-daemon",
    "oo7-portal",
    "polkitd",
    "Xwayland",
    "xdg-desktop-por",
    "xdg-document-po",
];

pub fn is_critical_proc(name: &str) -> bool {
    CRITICAL_PROCS.contains(&name)
}

pub fn is_critical_pkg(pkg: &str) -> bool {
    CRITICAL_PKGS
        .iter()
        .any(|c| pkg == *c || pkg.starts_with(&format!("{c}-")))
}

pub fn is_critical_flatpak(id: &str) -> bool {
    id.starts_with("org.freedesktop.Platform") || id.starts_with("org.gtk.Gtk3theme")
}

pub fn draw(frame: &mut Frame, app: &mut App) -> UiAreas {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header: tabs + RAM bar
            Constraint::Min(8),    // body: list + preview
            Constraint::Length(3), // search or status/help bar
        ])
        .split(area);

    let tab_rects = draw_header(frame, app, chunks[0]);
    let list_area = match app.confirm {
        Some(ConfirmAction::RemoveRpm {
            ref name,
            ref preview,
            ref critical,
        }) => {
            draw_rpm_remove_view(frame, name, preview, critical, chunks[1]);
            Rect::default()
        }
        _ => {
            let la = draw_body(frame, app, chunks[1]);
            if let Some(ref confirm) = app.confirm {
                draw_confirm_modal(frame, confirm, area);
            }
            la
        }
    };
    draw_footer(frame, app, chunks[2]);

    UiAreas {
        tab_rects,
        list_area,
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) -> [Rect; 3] {
    let header_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(BORDER_DIM));
    let inner = header_block.inner(area);
    frame.render_widget(header_block, area);

    let compact = inner.width < 88;
    let brand_w = if compact { 11 } else { 12 };
    let gauge_w = if compact { 16 } else { 26 };

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(brand_w), // brand
            Constraint::Min(30),         // tabs
            Constraint::Length(gauge_w), // RAM gauge
        ])
        .split(inner);

    let brand = Paragraph::new(Line::from(vec![
        Span::styled(if compact { "◎ " } else { " ◎ " }, Style::default().fg(FG)),
        Span::styled("appscope", Style::default().fg(FG).add_modifier(Modifier::BOLD)),
    ]));
    frame.render_widget(brand, cols[0]);

    let labels = [
        (Tab::Running, format!(" 1 Running ({}) ", app.running.len())),
        (
            Tab::Flatpak,
            if app.flatpaks_loaded {
                format!(" 2 Flatpak ({}) ", app.flatpaks.len())
            } else {
                " 2 Flatpak (…) ".to_string()
            },
        ),
        (
            Tab::Rpm,
            if app.rpms_loaded {
                format!(" 3 RPM ({}) ", app.rpms.len())
            } else {
                " 3 RPM (…) ".to_string()
            },
        ),
    ];

    let tab_constraints: Vec<Constraint> = labels
        .iter()
        .map(|(_, l)| Constraint::Length(l.chars().count() as u16))
        .chain(std::iter::once(Constraint::Min(0)))
        .collect();
    let tab_areas = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(tab_constraints)
        .split(cols[1]);

    for (i, (tab, label)) in labels.iter().enumerate() {
        let active = app.tab == *tab;
        let style = if active {
            Style::default()
                .fg(FG)
                .bg(SURFACE_HI)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(FG_MUTED)
        };
        let p = Paragraph::new(label.as_str())
            .alignment(Alignment::Center)
            .style(style);
        frame.render_widget(p, tab_areas[i]);
    }

    let gauge_color = if app.mem.ratio >= 0.85 {
        ACCENT_RED
    } else if app.mem.ratio >= 0.65 {
        ACCENT_YELLOW
    } else {
        FG
    };
    let mem_label = if compact {
        format!(
            "{:.1}/{:.1}G",
            app.mem.used_mb as f64 / 1024.0,
            app.mem.total_mb as f64 / 1024.0
        )
    } else {
        format!(
            "RAM {:.1}/{:.1}G",
            app.mem.used_mb as f64 / 1024.0,
            app.mem.total_mb as f64 / 1024.0
        )
    };
    let gauge = Gauge::default()
        .ratio(app.mem.ratio)
        .label(mem_label)
        .gauge_style(Style::default().fg(gauge_color).bg(SURFACE_HI))
        .use_unicode(true);
    frame.render_widget(gauge, cols[2]);

    [tab_areas[0], tab_areas[1], tab_areas[2]]
}

fn proc_icon(g: &crate::data::AppGroup) -> Span<'static> {
    if g.flatpak_id.is_some() {
        return Span::styled("\u{f487} ", Style::default().fg(Color::Rgb(0x83, 0xA5, 0x98)));
    }
    match g.name.as_str() {
        "docker" | "dockerd" | "containerd" | "podman" | "buildkitd" | "runc" => {
            Span::styled("\u{f308} ", Style::default().fg(Color::Rgb(0x83, 0xA5, 0x98)))
        }
        "node" | "npm" | "npx" | "pnpm" | "yarn" | "bun" | "deno" => {
            Span::styled("\u{e718} ", Style::default().fg(ACCENT_GREEN))
        }
        "python" | "python3" | "uvicorn" | "gunicorn" | "pytest" => {
            Span::styled("\u{e73c} ", Style::default().fg(ACCENT_YELLOW))
        }
        "zsh" | "bash" | "fish" | "sh" | "kitty" | "kitten" | "alacritty" | "ghostty" | "foot"
        | "tmux" => Span::styled("\u{f489} ", Style::default().fg(FG_MUTED)),
        "chrome" | "chromium" | "firefox" | "brave" | "zen" | "librewolf" => {
            Span::styled("\u{f059f} ", Style::default().fg(FG_MUTED))
        }
        "pipewire" | "pipewire-pulse" | "wireplumber" | "mpv" | "vlc" | "spotify" => {
            Span::styled("\u{f0386} ", Style::default().fg(FG_MUTED))
        }
        _ => Span::styled("\u{f30a} ", Style::default().fg(FG_MUTED)),
    }
}

fn draw_body(frame: &mut Frame, app: &mut App, area: Rect) -> Rect {
    let narrow = area.width < 110;
    let panes = if narrow {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
            .split(area)
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
            .split(area)
    };

    let list_title = match app.tab {
        Tab::Running => " Apps by RAM ",
        Tab::Flatpak => " Flatpak Apps ",
        Tab::Rpm => " User-Installed RPMs ",
    };

    let mut title_spans = vec![Span::styled(
        list_title,
        Style::default().fg(FG).add_modifier(Modifier::BOLD),
    )];
    if !app.query.is_empty() {
        title_spans.push(Span::styled(
            format!("[filter: {}] ", app.query),
            Style::default()
                .fg(ACCENT_YELLOW)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let list_block = Block::default()
        .title(Line::from(title_spans))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(if app.searching { BORDER_DIM } else { FG }));

    let items: Vec<ListItem> = match app.tab {
        Tab::Running => app
            .filtered_running()
            .into_iter()
            .map(|idx| {
                let g = &app.running[idx];
                let mb = g.total_mb();
                let ram_color = if mb >= 1024.0 {
                    ACCENT_RED
                } else if mb >= 512.0 {
                    ACCENT_YELLOW
                } else {
                    FG
                };
                let count = g.procs.len();
                let proc_word = if count == 1 { "proc " } else { "procs" };
                let badge = if is_critical_proc(&g.name) {
                    Span::styled("⚠ ", Style::default().fg(ACCENT_RED))
                } else {
                    Span::raw("  ")
                };
                let kind_icon = proc_icon(g);
                ListItem::new(Line::from(vec![
                    badge,
                    Span::styled(format!("{mb:4.0} MB  "), Style::default().fg(ram_color)),
                    Span::styled(
                        format!("({count:2} {proc_word})  "),
                        Style::default().fg(FG_MUTED),
                    ),
                    kind_icon,
                    Span::styled(g.name.clone(), Style::default().fg(FG)),
                ]))
            })
            .collect(),
        Tab::Flatpak => app
            .filtered_flatpaks()
            .into_iter()
            .map(|idx| {
                let fp = &app.flatpaks[idx];
                let badge = if is_critical_flatpak(&fp.id) {
                    Span::styled("⚠ ", Style::default().fg(ACCENT_RED))
                } else {
                    Span::raw("  ")
                };
                ListItem::new(Line::from(vec![
                    badge,
                    Span::styled(format!("{:<24}", truncate(&fp.name, 24)), Style::default().fg(FG)),
                    Span::styled(format!(" {:>9}", fp.size), Style::default().fg(FG_MUTED)),
                ]))
            })
            .collect(),
        Tab::Rpm => app
            .filtered_rpms()
            .into_iter()
            .map(|idx| {
                let pkg = &app.rpms[idx];
                let badge = if is_critical_pkg(&pkg.name) {
                    Span::styled("⚠ ", Style::default().fg(ACCENT_RED))
                } else {
                    Span::raw("  ")
                };
                ListItem::new(Line::from(vec![
                    badge,
                    Span::styled(
                        format!("{:<24}", truncate(&pkg.name, 24)),
                        Style::default().fg(FG),
                    ),
                    Span::styled(
                        format!(" {}", truncate(&pkg.summary, 32)),
                        Style::default().fg(FG_MUTED),
                    ),
                ]))
            })
            .collect(),
    };

    let mut state = ListState::default();
    if !items.is_empty() {
        let clamped = app.selected.min(items.len() - 1);
        app.selected = clamped;
        state.select(Some(clamped));
    }

    let list = List::new(items)
        .block(list_block)
        .highlight_style(
            Style::default()
                .bg(SURFACE_HI)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    frame.render_stateful_widget(list, panes[0], &mut state);

    let preview_block = Block::default()
        .title(Span::styled(" Details ", Style::default().fg(FG_MUTED)))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(BORDER_DIM));

    let preview_inner_w = panes[1].width.saturating_sub(2) as usize;
    let preview_inner_h = panes[1].height.saturating_sub(2) as usize;
    let preview_lines = build_preview(app, preview_inner_w, preview_inner_h);
    let preview = if app.tab == Tab::Running {
        Paragraph::new(preview_lines).block(preview_block)
    } else {
        Paragraph::new(preview_lines)
            .block(preview_block)
            .wrap(Wrap { trim: false })
    };
    frame.render_widget(preview, panes[1]);

    panes[0]
}

fn build_preview(app: &mut App, inner_w: usize, inner_h: usize) -> Vec<Line<'static>> {
    match app.tab {
        Tab::Running => {
            let filtered = app.filtered_running();
            let Some(&idx) = filtered.get(app.selected) else {
                return vec![Line::styled("No matching apps.", Style::default().fg(FG_MUTED))];
            };
            let g = &app.running[idx];
            let mut lines = vec![
                Line::from(vec![
                    Span::styled(g.name.clone(), Style::default().fg(FG).add_modifier(Modifier::BOLD)),
                ]),
                Line::from(vec![
                    Span::styled("Total RAM: ", Style::default().fg(FG_MUTED)),
                    Span::styled(format!("{:.1} MB", g.total_mb()), Style::default().fg(FG)),
                    Span::styled("   Processes: ", Style::default().fg(FG_MUTED)),
                    Span::styled(format!("{}", g.procs.len()), Style::default().fg(FG)),
                ]),
                Line::raw(""),
                Line::styled("PID       RAM       COMMAND", Style::default().fg(FG_MUTED)),
            ];
            let cmd_max = inner_w.saturating_sub(20).max(16);
            let max_rows = inner_h.saturating_sub(5).max(1);
            let show = g.procs.len().min(max_rows);
            let has_more = g.procs.len() > show;
            let row_limit = if has_more && max_rows > 1 { show - 1 } else { show };
            for p in g.procs.iter().take(row_limit) {
                lines.push(Line::from(vec![
                    Span::styled(format!("{:<9}", p.pid), Style::default().fg(FG_MUTED)),
                    Span::styled(
                        format!("{:>6.0} MB  ", p.rss_kb as f64 / 1024.0),
                        Style::default().fg(FG),
                    ),
                    Span::styled(truncate(&p.cmdline, cmd_max), Style::default().fg(FG_MUTED)),
                ]));
            }
            if g.procs.len() > row_limit {
                lines.push(Line::styled(
                    format!("… +{} more processes", g.procs.len() - row_limit),
                    Style::default().fg(FG_MUTED),
                ));
            }
            lines
        }
        Tab::Flatpak => {
            if !app.flatpaks_loaded {
                return vec![Line::styled("Loading Flatpaks…", Style::default().fg(FG_MUTED))];
            }
            let filtered = app.filtered_flatpaks();
            let Some(&idx) = filtered.get(app.selected) else {
                return vec![Line::styled("No matching Flatpaks.", Style::default().fg(FG_MUTED))];
            };
            let fp = app.flatpaks[idx].clone();
            let info = app.get_flatpak_info(&fp.id);
            let mut summary = String::new();
            let mut version = String::new();
            let mut branch = String::new();
            let mut arch = String::new();
            let mut origin = String::new();

            for l in info.lines() {
                let t = l.trim();
                if t.is_empty() {
                    continue;
                }
                if let Some((k, v)) = t.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "Version" => version = val.to_string(),
                        "Branch" => branch = val.to_string(),
                        "Arch" => arch = val.to_string(),
                        "Origin" => origin = val.to_string(),
                        _ => {}
                    }
                } else if summary.is_empty() {
                    summary = t
                        .split_once(" - ")
                        .map(|(_, s)| s.trim().to_string())
                        .unwrap_or_else(|| t.to_string());
                }
            }

            let mut lines = vec![Line::from(vec![Span::styled(
                fp.name,
                Style::default().fg(FG).add_modifier(Modifier::BOLD),
            )])];
            if !summary.is_empty() {
                lines.push(Line::styled(summary, Style::default().fg(FG_MUTED)));
            }
            lines.push(Line::raw(""));

            let pid_str = String::new();

            for (label, val) in [
                ("App ID   ", fp.id),
                ("Version  ", version),
                ("Size     ", fp.size),
                ("Scope    ", fp.scope),
                ("Origin   ", origin),
                ("Branch   ", branch),
                ("Arch     ", arch),
                ("PIDs     ", pid_str),
            ] {
                if !val.is_empty() {
                    lines.push(Line::from(vec![
                        Span::styled(format!("{label}: "), Style::default().fg(FG_MUTED)),
                        Span::styled(val, Style::default().fg(FG)),
                    ]));
                }
            }
            lines
        }
        Tab::Rpm => {
            if !app.rpms_loaded {
                return vec![Line::styled("Loading RPMs…", Style::default().fg(FG_MUTED))];
            }
            let filtered = app.filtered_rpms();
            let Some(&idx) = filtered.get(app.selected) else {
                return vec![Line::styled("No matching RPMs.", Style::default().fg(FG_MUTED))];
            };
            let pkg_name = app.rpms[idx].name.clone();
            let info = app.get_rpm_info(&pkg_name);
            let mut version = String::new();
            let mut release = String::new();
            let mut arch = String::new();
            let mut size_bytes: Option<u64> = None;
            let mut installed = String::new();
            let mut license = String::new();
            let mut summary = String::new();
            let mut desc_lines: Vec<String> = Vec::new();
            let mut in_desc = false;

            for l in info.lines() {
                if in_desc {
                    desc_lines.push(l.to_string());
                    continue;
                }
                if let Some((k, v)) = l.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "Version" => version = val.to_string(),
                        "Release" => release = val.to_string(),
                        "Architecture" => arch = val.to_string(),
                        "Size" => size_bytes = val.parse().ok(),
                        "Install Date" => installed = val.to_string(),
                        "License" => license = val.to_string(),
                        "Summary" => summary = val.to_string(),
                        "Description" => in_desc = true,
                        _ => {}
                    }
                }
            }

            let ver_str = if !release.is_empty() {
                format!("{version}-{release}")
            } else {
                version
            };
            let size_str = match size_bytes {
                Some(b) if b >= 1024 * 1024 => format!("{:.1} MiB", b as f64 / (1024.0 * 1024.0)),
                Some(b) if b >= 1024 => format!("{:.0} KiB", b as f64 / 1024.0),
                Some(b) => format!("{b} B"),
                None => "-".to_string(),
            };

            let mut lines = vec![Line::from(vec![
                if is_critical_pkg(&pkg_name) {
                    Span::styled("⚠ ", Style::default().fg(ACCENT_RED))
                } else {
                    Span::raw("")
                },
                Span::styled(
                    pkg_name,
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                ),
            ])];
            if !summary.is_empty() {
                lines.push(Line::styled(summary, Style::default().fg(FG_MUTED)));
            }
            lines.push(Line::raw(""));
            for (label, val) in [
                ("Version  ", ver_str),
                ("Size     ", size_str),
                ("Arch     ", arch),
                ("License  ", license),
                ("Installed", installed),
            ] {
                if !val.is_empty() {
                    lines.push(Line::from(vec![
                        Span::styled(format!("{label}: "), Style::default().fg(FG_MUTED)),
                        Span::styled(val, Style::default().fg(FG)),
                    ]));
                }
            }
            if !desc_lines.is_empty() {
                lines.push(Line::raw(""));
                for d in desc_lines.into_iter().take(6) {
                    lines.push(Line::styled(d, Style::default().fg(FG_MUTED)));
                }
            }
            lines
        }
    }
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let border_color = if app.searching { FG } else { BORDER_DIM };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(border_color));

    if app.searching {
        let line = Line::from(vec![
            Span::styled(" / ", Style::default().fg(FG).add_modifier(Modifier::BOLD)),
            Span::styled(app.query.clone(), Style::default().fg(FG)),
            Span::styled("█", Style::default().fg(FG)),
            Span::styled(
                "   (Enter: keep filter  Esc: clear)",
                Style::default().fg(FG_MUTED),
            ),
        ]);
        frame.render_widget(Paragraph::new(line).block(block), area);
        return;
    }

    let content = if let Some((ref msg, is_err)) = app.status {
        Line::from(Span::styled(
            format!(" {msg}"),
            Style::default().fg(if is_err { ACCENT_RED } else { ACCENT_GREEN }),
        ))
    } else {
        let mut spans = vec![
            key("1-3/Tab"),
            desc("switch  "),
            key("/"),
            desc("search  "),
        ];
        match app.tab {
            Tab::Running => {
                spans.extend([key("k"), desc("kill  "), key("K"), desc("force kill  ")]);
            }
            Tab::Flatpak => {
                spans.extend([key("u"), desc("uninstall  ")]);
            }
            Tab::Rpm => {
                spans.extend([key("u"), desc("remove  ")]);
            }
        }
        spans.extend([key("r"), desc("refresh  "), key("q"), desc("quit")]);
        Line::from(spans)
    };
    frame.render_widget(Paragraph::new(content).block(block), area);
}

const CRITICAL_PKGS: &[&str] = &[
    "niri",
    "noctalia",
    "kitty",
    "greetd",
    "gdm",
    "gnome-shell",
    "gnome-session",
    "gnome-control-center",
    "nautilus",
    "pipewire",
    "wireplumber",
    "NetworkManager",
    "polkit",
    "xdg-desktop-portal",
    "wayland",
    "xorg-x11-server-Xwayland",
    "mesa",
    "sudo",
    "systemd",
    "dbus",
];

pub fn detect_rpm_warnings(preview: &[String]) -> (Vec<String>, bool) {
    let mut hits: Vec<String> = Vec::new();
    let mut has_dependents = false;
    let mut section = "";

    for raw in preview {
        let trimmed = raw.trim();
        if trimmed == "Removing:" && section != "summary" {
            section = "remove";
        } else if trimmed == "Removing dependent packages:" {
            section = "dep";
            has_dependents = true;
        } else if trimmed == "Removing unused dependencies:" {
            section = "unused";
        } else if trimmed == "Transaction Summary:" {
            section = "summary";
        } else if matches!(section, "remove" | "dep" | "unused") && raw.starts_with(' ') {
            if let Some(pkg) = raw.trim_start().split_whitespace().next() {
                if is_critical_pkg(pkg) && !hits.iter().any(|h| h == pkg) {
                    hits.push(pkg.to_string());
                }
            }
        }
    }
    (hits, has_dependents)
}

fn draw_rpm_remove_view(
    frame: &mut Frame,
    name: &str,
    preview: &[String],
    critical_hits: &[String],
    area: Rect,
) {
    let (_hits, has_dependents) = detect_rpm_warnings(preview);
    let is_danger = !critical_hits.is_empty();

    let block = Block::default()
        .title(Span::styled(
            format!(" Remove {name} "),
            Style::default().fg(FG).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(BORDER_DIM));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Friendly summary line extracted from DNF output
    let freed_line = preview
        .iter()
        .find(|l| l.trim().starts_with("After this operation"))
        .map(|l| l.trim().to_string())
        .unwrap_or_default();
    let count_line = preview
        .iter()
        .skip_while(|l| l.trim() != "Transaction Summary:")
        .find(|l| l.trim().starts_with("Removing:"))
        .map(|l| l.trim().trim_start_matches("Removing:").trim().to_string())
        .unwrap_or_default();

    let summary_h: u16 = if is_danger || has_dependents { 4 } else { 3 };
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(summary_h), // clean header + summary
            Constraint::Length(1),         // subtle divider
            Constraint::Min(4),            // readable DNF table
            Constraint::Length(1),         // subtle divider
            Constraint::Length(2),         // action bar
        ])
        .split(inner);

    let mut head_lines = vec![
        Line::from(vec![
            Span::styled(" Package: ", Style::default().fg(FG_MUTED)),
            Span::styled(
                name.to_string(),
                Style::default().fg(FG).add_modifier(Modifier::BOLD),
            ),
            if !count_line.is_empty() {
                Span::styled(format!("   ·   {count_line}"), Style::default().fg(FG_MUTED))
            } else {
                Span::raw("")
            },
        ]),
    ];
    if !freed_line.is_empty() {
        head_lines.push(Line::styled(
            format!(" {freed_line}"),
            Style::default().fg(ACCENT_GREEN),
        ));
    }
    if is_danger {
        head_lines.push(Line::from(vec![
            Span::styled(
                " ⚠ Core package: ",
                Style::default()
                    .fg(ACCENT_RED)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(critical_hits.join(", "), Style::default().fg(FG)),
        ]));
    } else if has_dependents {
        head_lines.push(Line::styled(
            " ⚠ Removes dependent packages — check list below",
            Style::default().fg(ACCENT_YELLOW),
        ));
    }
    head_lines.push(Line::raw(""));
    frame.render_widget(Paragraph::new(head_lines), sections[0]);

    let sep = "─".repeat(inner.width as usize);
    frame.render_widget(
        Paragraph::new(Line::styled(sep.clone(), Style::default().fg(BORDER_DIM))),
        sections[1],
    );

    let mut section = "";
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(preview.len() + 6);
    for raw in preview {
        let trimmed = raw.trim();
        if trimmed == "Transaction Summary:" || trimmed.starts_with("After this operation") {
            section = "summary";
            continue;
        }
        if section == "summary" {
            continue;
        }
        if trimmed.starts_with("Package ") && trimmed.contains("Repository") {
            lines.push(Line::styled(
                format!(" {raw}"),
                Style::default().fg(FG_MUTED).add_modifier(Modifier::BOLD),
            ));
            lines.push(Line::raw(""));
        } else if trimmed == "Removing:" {
            section = "remove";
            lines.push(Line::styled(
                " Removing",
                Style::default()
                    .fg(ACCENT_RED)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if trimmed == "Removing dependent packages:" {
            section = "dep";
            lines.push(Line::raw(""));
            lines.push(Line::styled(
                " Dependent packages (also removed)",
                Style::default()
                    .fg(ACCENT_RED)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if trimmed == "Removing unused dependencies:" {
            section = "unused";
            lines.push(Line::raw(""));
            lines.push(Line::styled(
                " Unused dependencies (cleaned up)",
                Style::default()
                    .fg(ACCENT_YELLOW)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if matches!(section, "remove" | "dep" | "unused") && raw.starts_with(' ') {
            let pkg_color = if section == "unused" {
                ACCENT_YELLOW
            } else {
                ACCENT_RED
            };
            let rest = raw.trim_start();
            let (pkg, tail) = rest
                .split_once(' ')
                .map(|(p, t)| (p, format!(" {t}")))
                .unwrap_or((rest, String::new()));
            let badge = if is_critical_pkg(pkg) {
                Span::styled(" ⚠ ", Style::default().fg(ACCENT_RED))
            } else {
                Span::raw("   ")
            };
            lines.push(Line::from(vec![
                badge,
                Span::styled(pkg.to_string(), Style::default().fg(pkg_color)),
                Span::styled(tail, Style::default().fg(FG_MUTED)),
            ]));
        }
    }

    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: false }),
        sections[2],
    );

    frame.render_widget(
        Paragraph::new(Line::styled(sep, Style::default().fg(BORDER_DIM))),
        sections[3],
    );

    let bar = Paragraph::new(Line::from(vec![
        key("y / Enter"),
        desc(" remove via auth popup    "),
        key("n / Esc"),
        desc(" cancel"),
    ]))
    .alignment(Alignment::Center);
    frame.render_widget(bar, sections[4]);
}

fn draw_confirm_modal(frame: &mut Frame, confirm: &ConfirmAction, area: Rect) {
    let remaining = confirm.remaining_secs();
    let ratio = confirm.timer_ratio();
    let (title, lines, w, h, is_danger, confirm_label) = match confirm {
        ConfirmAction::KillApp {
            name,
            pids,
            force,
            critical,
            ..
        } => {
            let mode = if *force { "Force kill (-9)" } else { "Close" };
            let mut l = vec![
                Line::raw(""),
                Line::styled(
                    format!("{mode} {name} ({} proc)?", pids.len()),
                    Style::default().fg(FG),
                )
                .alignment(Alignment::Center),
            ];
            let mut height = 7u16;
            if *critical {
                l.push(
                    Line::styled(
                        "This is a core desktop/session process.",
                        Style::default().fg(FG_MUTED),
                    )
                    .alignment(Alignment::Center),
                );
                height = 10;
            }
            (
                if *critical {
                    format!(" ⚠ {mode} ")
                } else {
                    format!(" {mode} ")
                },
                l,
                54u16,
                height,
                *critical || *force,
                "confirm",
            )
        }
        ConfirmAction::UninstallFlatpak {
            name,
            id,
            scope,
            size,
        } => (
            " Uninstall Flatpak ".to_string(),
            vec![
                Line::raw(""),
                Line::styled(format!("Uninstall {name} ({size}, {scope})?"), Style::default().fg(FG))
                    .alignment(Alignment::Center),
                Line::styled(id.clone(), Style::default().fg(FG_MUTED)).alignment(Alignment::Center),
            ],
            58u16,
            8u16,
            false,
            "confirm",
        ),
        ConfirmAction::CriticalRpmGate { name, critical, .. } => {
            let n = critical.len();
            let word = if n == 1 { "package" } else { "packages" };
            (
                " ⚠ Core Package Warning ".to_string(),
                vec![
                    Line::raw(""),
                    Line::from(vec![
                        Span::styled(name.clone(), Style::default().fg(FG).add_modifier(Modifier::BOLD)),
                        Span::styled(
                            format!(" affects {n} core {word}."),
                            Style::default().fg(FG),
                        ),
                    ])
                    .alignment(Alignment::Center),
                    Line::styled(
                        "Removing it may break your desktop or terminal.",
                        Style::default().fg(FG_MUTED),
                    )
                    .alignment(Alignment::Center),
                    Line::styled(
                        "Full tagged list shown on the next screen.",
                        Style::default().fg(FG_MUTED),
                    )
                    .alignment(Alignment::Center),
                ],
                56u16,
                11u16,
                true,
                "review list",
            )
        }
        ConfirmAction::RemoveRpm { name, .. } => (
            " Remove RPM ".to_string(),
            vec![Line::styled(name.clone(), Style::default().fg(FG))],
            52u16,
            7u16,
            false,
            "confirm",
        ),
    };

    let border_color = if is_danger { ACCENT_RED } else { FG };
    let w = w.min(area.width.saturating_sub(4));
    let h = h.min(area.height.saturating_sub(2));
    let x = (area.width.saturating_sub(w)) / 2;
    let y = (area.height.saturating_sub(h)) / 2;
    let rect = Rect::new(x, y, w, h);

    frame.render_widget(Clear, rect);

    let block = Block::default()
        .title(Span::styled(
            title,
            Style::default()
                .fg(border_color)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(border_color));

    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let has_timer = remaining > 0;
    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints(if has_timer {
            vec![
                Constraint::Min(3),    // message text
                Constraint::Length(1), // gap
                Constraint::Length(1), // countdown bar
                Constraint::Length(1), // gap
                Constraint::Length(1), // buttons
            ]
        } else {
            vec![
                Constraint::Min(3),    // message text
                Constraint::Length(1), // gap
                Constraint::Length(1), // buttons
            ]
        })
        .split(inner);

    frame.render_widget(Paragraph::new(lines), parts[0]);

    if has_timer {
        let timer_bar = Gauge::default()
            .ratio(ratio)
            .label(format!("{remaining}s"))
            .gauge_style(Style::default().fg(ACCENT_RED).bg(SURFACE_HI))
            .use_unicode(true);
        let padded = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(10),
                Constraint::Length(3),
            ])
            .split(parts[2]);
        frame.render_widget(timer_bar, padded[1]);

        let bar = Line::from(vec![
            Span::styled(" wait… ", Style::default().fg(FG_MUTED)),
            desc("    "),
            key("n / Esc"),
            desc(" cancel"),
        ])
        .alignment(Alignment::Center);
        frame.render_widget(Paragraph::new(bar), parts[4]);
    } else {
        let bar = Line::from(vec![
            key("y / Enter"),
            desc(if confirm_label == "review list" {
                " review list    "
            } else {
                " confirm    "
            }),
            key("n / Esc"),
            desc(" cancel"),
        ])
        .alignment(Alignment::Center);
        frame.render_widget(Paragraph::new(bar), parts[2]);
    }
}

fn key(s: &'static str) -> Span<'static> {
    Span::styled(
        format!(" {s} "),
        Style::default().fg(FG).bg(SURFACE_HI).add_modifier(Modifier::BOLD),
    )
}

fn desc(s: &'static str) -> Span<'static> {
    Span::styled(format!(" {s}"), Style::default().fg(FG_MUTED))
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
