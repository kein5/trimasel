//! A snapshot of a user-edited file, read only when the user opens Phrases.
//! Keep the original line ranges so deleting one entry preserves every other byte.
use crate::menu::Menu;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::ops::Range;
use std::path::Path;
use trimasel_platform::FocusToken;
use trimasel_protocol::server::FieldOpening;
use trimasel_ui::{ButtonLook, PanelButton, PanelView, Target, layout::MENU_ITEMS, wrap_text};

const MAX_BYTES: u64 = 64 * 1024;
const MAX_CHARS: usize = 140;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Window(FocusToken),
    Field(FieldOpening),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Screen {
    List(usize),
    Preview(usize),
    Delete(usize),
    Help(usize),
    Error(Problem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Read,
    Invalid(usize),
    Changed,
    Write,
}

pub(super) struct Phrases {
    pub destination: Destination,
    pub screen: Screen,
    source: String,
    entries: Vec<Range<usize>>,
}

// No file contents in diagnostics, even while previewing a phrase.
impl std::fmt::Debug for Phrases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Phrases").field(&self.screen).finish()
    }
}

pub(super) enum Action {
    Stay,
    Close,
    Insert(String),
}

fn read(path: &Path) -> Result<String, Problem> {
    let mut data = String::new();
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(data),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => {}
        _ => return Err(Problem::Read),
    }
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_string(&mut data))
        .map_err(|_| Problem::Read)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(Problem::Read);
    }
    Ok(data)
}

fn entries(source: &str) -> Result<Vec<Range<usize>>, Problem> {
    let data = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut start = source.len() - data.len();
    let mut lines = Vec::new();
    for (i, line) in data.split_inclusive('\n').enumerate() {
        let text = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'))
            .unwrap_or(line);
        if text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
            || text.trim().chars().count() > MAX_CHARS
        {
            return Err(Problem::Invalid(i + 1));
        }
        let end = start + line.len();
        if !text.trim().is_empty() {
            lines.push(start..end);
        }
        start = end;
    }
    Ok(lines)
}

impl Phrases {
    pub fn open(path: &Path, destination: Destination) -> Self {
        let mut panel = Self {
            destination,
            screen: Screen::List(0),
            source: String::new(),
            entries: Vec::new(),
        };
        match read(path).and_then(|source| Ok((entries(&source)?, source))) {
            Ok((lines, source)) => {
                panel.source = source;
                panel.entries = lines;
            }
            Err(problem) => panel.screen = Screen::Error(problem),
        }
        panel
    }

    fn text(&self, i: usize) -> &str {
        self.source[self.entries[i].clone()].trim()
    }

    fn last_page(&self) -> usize {
        self.entries.len().saturating_sub(1) / MENU_ITEMS
    }

    fn remove(&mut self, path: &Path, index: usize) -> Screen {
        let mut updated = self.source.clone();
        updated.replace_range(self.entries[index].clone(), "");
        match crate::settings::write_atomic(path, updated.as_bytes(), || {
            read(path).as_ref() == Ok(&self.source)
        }) {
            Err(_) => Screen::Error(Problem::Write),
            Ok(false) => Screen::Error(Problem::Changed),
            Ok(true) => {
                *self = Self::open(path, self.destination.clone());
                match self.screen {
                    Screen::List(_) => Screen::List((index / MENU_ITEMS).min(self.last_page())),
                    screen => screen,
                }
            }
        }
    }

    pub fn activate(&mut self, path: &Path, target: Target) -> Action {
        use Screen::*;
        use Target::{MenuItem as Item, PanelButton as Button};
        self.screen = match (self.screen, target) {
            (_, Button(2)) => return Action::Close,
            (List(page), Item(slot))
                if slot < MENU_ITEMS && page * MENU_ITEMS + slot < self.entries.len() =>
            {
                Preview(page * MENU_ITEMS + slot)
            }
            (List(page), Button(0)) if page > 0 => List(page - 1),
            (List(page), Button(1)) if page < self.last_page() => List(page + 1),
            (List(page), Button(4)) if !self.entries.is_empty() => Help(page),
            (Help(page), Button(1)) => List(page),
            (Preview(index), Button(1)) => List(index / MENU_ITEMS),
            (Preview(index), Button(4)) => Delete(index),
            (Delete(index), Button(1)) => Preview(index),
            (Preview(index) | Delete(index), Button(0)) => {
                // A saved edit outside VR invalidates the entire displayed list.
                if read(path).as_ref() != Ok(&self.source) {
                    Error(Problem::Changed)
                } else if matches!(self.screen, Preview(_)) {
                    return Action::Insert(self.text(index).to_owned());
                } else {
                    self.remove(path, index)
                }
            }
            _ => self.screen,
        };
        Action::Stay
    }

    pub fn panel(&self, menu: &Menu) -> PanelView {
        use Screen::*;
        let words = |ja, en| menu.words(ja, en);
        let button = |ja, en| PanelButton::new(words(ja, en));
        let mut panel = PanelView {
            title: words("定型文を選んで確認", "Choose a phrase to preview").into(),
            buttons: vec![PanelButton::default(); 5],
            modal: true,
            ..PanelView::default()
        };
        panel.buttons[2] = button("閉じる", "Close");
        match self.screen {
            List(page) if !self.entries.is_empty() => {
                panel.note = format!("{} / {}", page + 1, self.last_page() + 1);
                let first = page * MENU_ITEMS;
                panel.items = (first..(first + MENU_ITEMS).min(self.entries.len()))
                    .map(|i| {
                        let text = self.text(i);
                        if text.chars().count() <= 15 {
                            return PanelButton::new(text);
                        }
                        let lines = wrap_text(text, 20);
                        let label = PanelButton::new(&lines[0]);
                        match lines.len() {
                            1 => label,
                            2 => label.detail(&lines[1]),
                            n => label.detail(format!("…{}", lines[n - 1])),
                        }
                    })
                    .collect();
                if self.last_page() > 0 {
                    panel.buttons[0] = button("前のページ", "Previous").enabled(page > 0);
                    panel.buttons[1] =
                        button("次のページ", "Next").enabled(page < self.last_page());
                }
                panel.buttons[4] = button("追加方法", "How to add");
            }
            Preview(i) | Delete(i) => {
                panel.note = format!("{} / {}", i + 1, self.entries.len());
                panel.lines = wrap_text(self.text(i), 46);
                if matches!(self.screen, Delete(_)) {
                    panel.title =
                        words("この定型文を削除しますか？", "Delete this saved phrase?").into();
                    panel.buttons[0] = button("削除する", "Delete").look(ButtonLook::Danger);
                    panel.buttons[1] = button("戻る", "Back");
                } else {
                    panel.title = words("この定型文を入力しますか？", "Insert this phrase?").into();
                    panel.buttons[0] = button("入力する", "Insert").look(ButtonLook::Primary);
                    panel.buttons[1] = button("一覧に戻る", "Back to list");
                    panel.buttons[4] = button("削除…", "Delete…");
                }
            }
            List(_) | Help(_) => {
                panel.title = words("定型文の追加方法", "How to add phrases").into();
                panel.lines = vec![
                    words(
                        "この画面を閉じて、次のファイルをメモ帳で作成または編集します。",
                        "Close this panel and create or edit this file in Notepad.",
                    )
                    .into(),
                    r"%LOCALAPPDATA%\trimasel\phrases.txt".into(),
                    words(
                        "1行に1文ずつ、各140文字以内で書き、UTF-8で保存してください。",
                        "Save as UTF-8 with one phrase per line, up to 140 characters each.",
                    )
                    .into(),
                    words(
                        "パスワードなどの秘密は書かないでください。",
                        "Do not save passwords or other secrets.",
                    )
                    .into(),
                    words(
                        "「定型文」を開き直すと、保存した文を選べます。",
                        "Reopen Phrases to choose a saved phrase.",
                    )
                    .into(),
                ];
                if matches!(self.screen, Help(_)) {
                    panel.buttons[1] = button("一覧に戻る", "Back to list");
                }
            }
            Error(problem) => {
                panel.title = words("定型文を確認してください", "Check your phrases file").into();
                panel.lines = vec![
                    match problem {
                        Problem::Read => words(
                            "ファイルがUTF-8で保存され、64 KiB以内で読み取れるか確認してください。",
                            "Check that the file is readable, UTF-8 and at most 64 KiB.",
                        )
                        .into(),
                        Problem::Invalid(line) => {
                            panel.note = format!("{} {line}", words("行番号", "Line"));
                            words(
                                "1行を140文字以内にし、タブなどの制御文字を除いてください。",
                                "Use up to 140 characters per line. Remove tabs and other control characters."
                            ).into()
                        }
                        Problem::Changed => words(
                            "ファイルが変わったか、読み取れなくなったため操作を取り消しました。",
                            "Action canceled. The file changed or could not be read.",
                        )
                        .into(),
                        Problem::Write => words(
                            "削除できませんでした。ファイルに書き込めるか確認してください。",
                            "Could not delete this phrase. Check that the file is writable.",
                        )
                        .into(),
                    },
                    r"%LOCALAPPDATA%\trimasel\phrases.txt".into(),
                    words(
                        "確認後に「定型文」を開き直してください。",
                        "Reopen Phrases after checking the file.",
                    )
                    .into(),
                ];
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trimasel_ui::{Layout, PanelText};

    #[test]
    fn file_boundaries_preserve_the_original_lines_without_turning_controls_into_keys() {
        let text = "\u{feff}\r\n  雲の上で会おう  \r\n\n帰り道\n帰り道";
        let ranges = entries(text).unwrap();
        let raw: Vec<_> = ranges.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(raw, ["  雲の上で会おう  \r\n", "帰り道\n", "帰り道"]);
        for ch in ['\t', '\r', '\0', '\u{85}', '\u{2028}', '\u{2029}'] {
            assert_eq!(
                entries(&format!("最初\r\n{ch}次")),
                Err(Problem::Invalid(2))
            );
            assert_eq!(entries(&format!("最後{ch}")), Err(Problem::Invalid(1)));
        }
        assert_eq!(entries("　\n \n").unwrap(), []);
        assert_eq!(entries(&"𠮷".repeat(MAX_CHARS)).unwrap().len(), 1);
        assert_eq!(
            entries(&"𠮷".repeat(MAX_CHARS + 1)),
            Err(Problem::Invalid(1))
        );
    }

    #[test]
    fn a_long_phrase_is_reviewed_in_full_and_debug_output_does_not_include_it() {
        let text = "北".repeat(MAX_CHARS);
        let panel = Phrases {
            destination: Destination::Window(FocusToken(1, 1)),
            screen: Screen::Preview(0),
            entries: entries(&text).unwrap(),
            source: text.clone(),
        };
        let layout = Layout::standard();
        let menu = Menu::new(crate::UiLanguage::Japanese, layout.panel_body.h);
        let view = panel.panel(&menu);
        assert_eq!(view.lines.concat(), text);
        assert!(view.lines.len() <= PanelText::Large.lines(layout.panel_body.h));
        assert!(!format!("{panel:?}").contains('北'));
    }

    #[test]
    fn unreadable_or_oversize_files_are_never_rewritten() {
        let path =
            std::env::temp_dir().join(format!("trimasel-phrase-limit-{}.txt", std::process::id()));
        for bytes in [
            vec![b'\n'; MAX_BYTES as usize + 1],
            vec![0xff],
            b"first\nbad\tline".to_vec(),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            let mut panel = Phrases::open(&path, Destination::Window(FocusToken(1, 1)));
            assert!(matches!(panel.screen, Screen::Error(_)));
            assert!(panel.entries.is_empty());
            for t in [
                Target::MenuItem(0),
                Target::PanelButton(4),
                Target::PanelButton(0),
            ] {
                assert!(matches!(panel.activate(&path, t), Action::Stay));
            }
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        std::fs::remove_file(path).unwrap();
    }
}
