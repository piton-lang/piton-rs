//! The settings window without a terminal: what it shows, what each key
//! writes, and how it reads a number.

use super::*;

fn config(name: &str, file: &str) -> Config {
    let dir = std::env::temp_dir().join(format!("piton-settings-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("chat.toml");
    std::fs::write(&path, file).unwrap();
    again(&path)
}

fn again(path: &std::path::Path) -> Config {
    Config::merge(piton_chat_core::config::read_user(path).unwrap(), Default::default(), path.to_path_buf(), None)
}

fn press(sheet: &mut Sheet, code: KeyCode) -> Outcome {
    sheet.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Finds a setting by a search, presses the keys, and saves as the
/// application does.
fn change(sheet: &mut Sheet, config: &Config, search: &str, keys: &[KeyCode]) -> Config {
    sheet.filter = search.into();
    sheet.row = 0;
    sheet.open = None;
    let mut config = config.clone();
    for key in keys {
        if let Outcome::Settings(Act::Write(key, setting)) = press(sheet, *key) {
            piton_chat_core::settings::set(&config.user_path, key, setting).unwrap();
            let commands = !config.harness.spec_first;
            config = again(&config.user_path);
            config.harness.spec_first = !commands;
            sheet.refresh(&config);
        }
    }
    config
}

fn typed(text: &str) -> Vec<KeyCode> {
    text.chars().map(KeyCode::Char).chain([KeyCode::Enter]).collect()
}

fn shown(sheet: &Sheet, key: &str) -> String {
    let info = INFOS.iter().find(|i| i.key == key).unwrap();
    sheet.data.shown(info, sheet.data.value(key))
}

fn screen(sheet: &mut Sheet, width: u16, height: u16) -> String {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, sheet, f.area(), &Theme::plain())).unwrap();
    let buffer = terminal.backend().buffer().clone();
    (0..height).map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect::<String>() + "\n").collect()
}

// piton: SettingsWindow.layout
#[test]
fn each_setting_has_a_default_a_section_and_words() {
    let config = config("words", "");
    let sheet = Sheet::new(&config);
    for info in INFOS {
        assert!(SECTIONS.contains(&info.section), "{}", info.key);
        let value = shown(&sheet, info.key);
        assert!(!value.is_empty() && !value.contains("null"), "{} shows `{value}`", info.key);
    }
    // Each limit and each part of the appearance has its row, so a new one is
    // not forgotten. max_turns no longer applies, and there is
    // one theme.
    for table in ["limits", "appearance", "permissions"] {
        for key in sheet.data.defaults[table].as_object().unwrap().keys().filter(|k| !["max_turns", "theme"].contains(&k.as_str())) {
            assert!(INFOS.iter().any(|i| i.key == format!("{table}.{key}")), "{table}.{key} has no row");
        }
    }
    let values = ["limits.compact_at", "limits.request_timeout", "limits.max_cost", "limits.compact_tokens"].map(|k| shown(&sheet, k));
    assert_eq!(values, ["75 %", "20 minutes", "no limit", "no limit"]);
}

// piton: SettingsWindow.changes
#[test]
fn each_kind_of_setting_changes_in_its_row() {
    let mut now = config("change", "# my file\nmodel = \"opus\" # the best\n");
    let mut sheet = Sheet::new(&now);
    let key = KeyCode::Enter;
    now = change(&mut sheet, &now, "summary after", &[KeyCode::Right]);
    assert!(!now.appearance.turn_summary);
    now = change(&mut sheet, &now, "cost of a session", &[vec![key], typed("$5")].concat());
    assert_eq!((now.limits.max_cost, shown(&sheet, "limits.max_cost")), (Some(5.0), "$5.00".to_string()));
    now = change(&mut sheet, &now, "cost of a session", &[KeyCode::Delete]);
    assert_eq!(now.limits.max_cost, None);
    assert!(sheet.infos().all(|i| i.section != "Advanced" || i.key == "log_requests" || i.key == "@file"), "only what a user changes shows");
    now.harness.spec_first = false;
    sheet.refresh(&now);
    now = change(&mut sheet, &now, "allowed kinds", &[key, KeyCode::Char(' '), KeyCode::Down, KeyCode::Char(' '), KeyCode::Up, KeyCode::Char(' ')]);
    assert_eq!(now.allow_groups, ["build"]);
    // Two items one after the other, then the first one goes.
    now = change(&mut sheet, &now, "allowed commands", &[vec![key, key], typed("cargo test"), vec![key], typed("git status"), vec![KeyCode::Home, KeyCode::Delete]].concat());
    assert_eq!(now.allow_commands, ["git status"]);
    let text = std::fs::read_to_string(&now.user_path).unwrap();
    assert!(text.starts_with("# my file\nmodel = \"opus\" # the best"), "{text}");
}

#[test]
fn a_wrong_value_stays_with_its_reason() {
    // A rare setting shows because the file has it.
    let config = config("wrong", "[limits]\ncompact_at = 0.5\n");
    let mut sheet = Sheet::new(&config);
    sheet.filter = "shorten when".into();
    press(&mut sheet, KeyCode::Enter);
    for key in [KeyCode::Char('9'), KeyCode::Enter] {
        assert_eq!(press(&mut sheet, key), Outcome::Stay);
    }
    assert!(sheet.error.as_deref().unwrap().contains("10 % to 95 %") && sheet.input.is_some());
    press(&mut sheet, KeyCode::Esc);
    assert!(sheet.input.is_none() && !sheet.filter.is_empty());
    press(&mut sheet, KeyCode::Esc);
    assert_eq!(press(&mut sheet, KeyCode::Esc), Outcome::Close);
}

#[test]
fn a_number_reads_as_a_person_writes_it() {
    for (text, unit, want) in [
        ("75 %", Unit::Percent, Setting::Number(0.75)),
        ("0.5", Unit::Percent, Setting::Number(0.5)),
        ("128k", Unit::Tokens, Setting::Integer(128_000)),
        ("30,000", Unit::Bytes, Setting::Integer(30_000)),
        ("2m", Unit::Seconds, Setting::Integer(120)),
        ("90s", Unit::Seconds, Setting::Integer(90)),
        ("$2.50", Unit::Dollars, Setting::Number(2.5)),
        ("", Unit::Dollars, Setting::Unset),
        ("No limit", Unit::Tokens, Setting::Integer(0)),
    ] {
        assert_eq!(number(text, unit, "no limit"), Ok(want), "{text}");
    }
    for (text, unit) in [("-1", Unit::Tokens), ("1.5", Unit::Seconds), ("0", Unit::Seconds), ("0", Unit::Dollars), ("abc", Unit::Tokens), ("nan", Unit::Dollars)] {
        assert!(number(text, unit, "").is_err(), "{text}");
    }
}

// piton: SettingsWindow.layout
#[test]
fn the_window_shows_the_explanation_in_each_size() {
    let config = config("sizes", "[appearance]\nreasoning = \"hidden\"\n");
    let mut sheet = Sheet::new(&config);
    for (width, height) in [(110, 40), (80, 24), (50, 16)] {
        for section in 0..SECTIONS.len() {
            sheet.section = section;
            let text = screen(&mut sheet, width, height);
            assert!(text.contains(SECTIONS[section]), "{text}");
            assert!(text.contains(sheet.rows()[0].name), "{text}");
        }
    }
    sheet.section = 1;
    let text = screen(&mut sheet, 110, 40);
    assert!(text.contains("* Hidden") || text.contains("* ‹ Hidden ›"), "{text}");
    assert!(text.contains("you set this; the default is First lines"), "{text}");
}
