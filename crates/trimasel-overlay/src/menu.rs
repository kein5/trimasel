//! The menu and the screens behind it: typing a password or secret,
//! erasing conversion learning, the optional Zenz model with its download
//! consent, the licenses, and erasing saved data before an uninstall.
//!
//! Every screen is a [`PanelView`]: a title, lines of text or large
//! choices, and a row of buttons. What the screens need from the
//! application (the model folder, the licenses, the data folder) comes
//! through [`MenuServices`], so this module has no file or network access
//! of its own.

use trimasel_ui::{ButtonLook, PanelButton, PanelText, PanelView, Target, wrap_text};

use crate::settings::{ConversionPreferences, UiLanguage};
use trimasel_conversion::HistoryMode;

/// State of the optional Zenz model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelStatus {
    /// This setup cannot use the model (no Mozkey conversion bundle).
    Unavailable,
    /// The local files are being checked.
    Checking,
    /// No verified model file is present.
    Missing,
    Downloading {
        received: u64,
        total: u64,
    },
    /// A verified model is present. `active` is `false` when it was added
    /// while TRIMASEL was running. Neither state confirms scorer activity.
    Ready {
        active: bool,
    },
    /// A file is in the model folder, but its size or SHA-256 does not
    /// match, so it is not used. The message is a technical detail.
    Invalid(String),
    /// Checking the local model folder failed (file read or write error).
    /// The message is a technical detail shown below the explanation.
    CheckFailed(String),
    /// The last download or worker start failed. The message is a technical
    /// detail shown below the explanation.
    Failed(String),
}

impl ModelStatus {
    fn can_edit_conversion(&self) -> bool {
        !matches!(self, Self::Unavailable | Self::Checking)
    }
}

/// What the download consent screen shows, in one language.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsentText {
    pub title: String,
    /// Everything the user must be able to read before choosing: what is
    /// downloaded, its exact size, its SHA-256, its source, its license,
    /// where it is saved, and the attribution.
    pub body: String,
    pub accept: String,
    pub decline: String,
    /// Button that looks for a file the user copied into the model folder.
    pub check_file: String,
}

/// One block of the license screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LicenseText {
    pub title: String,
    pub body: String,
}

/// What the menu needs from the application.
pub trait MenuServices {
    /// Apply all changes in one server request before saving them.
    fn apply_conversion(&self, _preferences: ConversionPreferences) -> bool {
        false
    }
    /// The conversion server stopped and automatic retries are exhausted.
    fn needs_conversion_restart(&self) -> bool {
        false
    }
    /// Check again on release. A successful request starts recovery without
    /// changing any conversion preferences.
    fn restart_conversion(&self) -> bool {
        false
    }
    /// Current state of the optional model.
    fn model_status(&self) -> ModelStatus;
    /// Contents of the download consent screen.
    fn model_consent(&self, language: UiLanguage) -> ConsentText;
    /// The user chose the accept button of the consent screen. Nothing
    /// else may start a download.
    fn accept_model_download(&self);
    fn cancel_model_download(&self);
    /// Looks for a model file the user copied into the model folder.
    fn check_model_file(&self);
    /// The folder a model file is saved in, where a file the user copied
    /// is looked for.
    fn model_folder(&self) -> String;
    /// The licenses to show, in display order.
    fn licenses(&self, language: UiLanguage) -> Vec<LicenseText>;
    /// The folder that "erase saved data" deletes, for the question.
    fn data_folder(&self) -> String;
    /// Stops conversion and deletes TRIMASEL's saved data. TRIMASEL quits
    /// after `Ok`.
    fn remove_user_data(&self) -> Result<(), String>;
}

/// Services of a setup without a model folder, licenses, or data folder
/// (tests of other parts).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoServices;

impl MenuServices for NoServices {
    fn model_status(&self) -> ModelStatus {
        ModelStatus::Unavailable
    }
    fn model_consent(&self, _: UiLanguage) -> ConsentText {
        ConsentText::default()
    }
    fn accept_model_download(&self) {}
    fn cancel_model_download(&self) {}
    fn check_model_file(&self) {}
    fn model_folder(&self) -> String {
        String::new()
    }
    fn licenses(&self, _: UiLanguage) -> Vec<LicenseText> {
        Vec::new()
    }
    fn data_folder(&self) -> String {
        String::new()
    }
    fn remove_user_data(&self) -> Result<(), String> {
        Err("no data folder".into())
    }
}

/// Words of the menu and its screens. They say what happens in plain
/// words, so no screen needs a manual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuText {
    pub menu_title: &'static str,
    pub private_label: &'static str,
    pub private_off: &'static str,
    pub private_on: &'static str,
    pub clear_label: &'static str,
    pub clear_detail: &'static str,
    pub model_label: &'static str,
    pub model_unavailable: &'static str,
    pub model_checking: &'static str,
    pub model_missing: &'static str,
    pub model_downloading: &'static str,
    pub model_ready: &'static str,
    pub model_ready_next: &'static str,
    pub model_failed: &'static str,
    pub model_check_failed: &'static str,
    pub model_invalid: &'static str,
    pub license_label: &'static str,
    pub license_detail: &'static str,
    pub remove_label: &'static str,
    pub remove_detail: &'static str,
    pub back_to_keyboard: &'static str,
    pub back_to_menu: &'static str,
    pub try_again: &'static str,
    pub cancel: &'static str,
    pub previous_page: &'static str,
    pub next_page: &'static str,
    pub previous_section: &'static str,
    pub next_section: &'static str,
    pub page: &'static str,
    pub section: &'static str,
    pub read_to_the_end: &'static str,

    pub clear_question: &'static str,
    pub clear_explanation: &'static [&'static str],
    pub clear_confirm: &'static str,
    pub clear_done: &'static str,
    pub clear_done_lines: &'static [&'static str],
    pub clear_failed: &'static str,
    pub clear_failed_lines: &'static [&'static str],

    pub remove_question: &'static str,
    pub remove_explanation: &'static [&'static str],
    pub remove_location: &'static str,
    pub remove_confirm: &'static str,
    pub remove_failed: &'static str,
    pub remove_failed_lines: &'static [&'static str],

    pub model_unavailable_title: &'static str,
    pub model_unavailable_lines: &'static [&'static str],
    pub model_ready_title: &'static str,
    pub model_ready_lines: &'static [&'static str],
    pub model_ready_next_lines: &'static [&'static str],
    pub model_progress_title: &'static str,
    pub model_progress_lines: &'static [&'static str],
    pub model_stop: &'static str,
    pub model_added_title: &'static str,
    pub model_failed_title: &'static str,
    pub model_failed_lines: &'static [&'static str],
    pub model_check_failed_title: &'static str,
    pub model_check_failed_lines: &'static [&'static str],
    pub model_not_found_title: &'static str,
    pub model_not_found_lines: &'static [&'static str],
    pub model_invalid_title: &'static str,
    pub model_invalid_lines: &'static [&'static str],
    pub model_location: &'static str,
    pub detail: &'static str,

    pub blocked_title: &'static str,
    pub blocked_key_title: &'static str,
    pub blocked_lines: &'static [&'static str],
    pub refused_title: &'static str,
    pub refused_lines: &'static [&'static str],
    pub not_sent: &'static str,
    pub characters: &'static str,
    pub send_again: &'static str,
    pub discard_text: &'static str,
    pub close_notice: &'static str,
}

impl MenuText {
    pub fn for_language(language: UiLanguage) -> Self {
        match language {
            UiLanguage::Japanese => Self::japanese(),
            UiLanguage::English => Self::english(),
        }
    }

    pub fn japanese() -> Self {
        Self {
            menu_title: "メニュー",
            private_label: "パスワードなどを入力する",
            private_off: "オフ",
            private_on: "オン：変換せず、覚えません",
            clear_label: "変換の学習を消す",
            clear_detail: "よく使う変換と「英／あ」の選び方",
            model_label: "文脈から漢字を選ぶ（Zenz）",
            model_unavailable: "この構成では使えません",
            model_checking: "確認中…",
            model_missing: "モデル未導入",
            model_downloading: "ダウンロード中",
            model_ready: "モデル照合済み",
            model_ready_next: "追加済み：再起動時に再照合",
            model_failed: "入れられませんでした：もう一度試せます",
            model_check_failed: "確認できませんでした：もう一度試せます",
            model_invalid: "ファイルが合いません：入れ直せます",
            license_label: "ライセンス",
            license_detail: "TRIMASELと同梱物の表記",
            remove_label: "保存データを消して終了",
            remove_detail: "TRIMASELを削除する前に使います",
            back_to_keyboard: "キーボードに戻る",
            back_to_menu: "メニューに戻る",
            try_again: "もう一度試す",
            cancel: "やめる",
            previous_page: "前のページ",
            next_page: "次のページ",
            previous_section: "前の項目",
            next_section: "次の項目",
            page: "ページ",
            section: "項目",
            read_to_the_end: "最後のページまで読むとダウンロードを選べます",

            clear_question: "変換の学習を消しますか？",
            clear_explanation: &[
                "これまでに覚えた、よく使う変換の順番と、単語ごとの「英／あ」の選び方を消します。",
                "設定は消しません。",
                "消したあとは元に戻せません。",
            ],
            clear_confirm: "消す",
            clear_done: "変換の学習を消しました",
            clear_done_lines: &["変換の順番は最初の状態に戻りました。"],
            clear_failed: "消せなかったものがあります",
            clear_failed_lines: &[
                "変換の学習の一部を消せませんでした。",
                "日本語変換が止まっているときは消せません。動いているときに、もう一度試してください。",
            ],

            remove_question: "保存データをすべて消して終了しますか？",
            remove_explanation: &[
                "消すもの：設定、定型文、変換の学習、ユーザー辞書、ダウンロードしたモデル",
                "TRIMASELを削除する前に使う操作です。消したあとは元に戻せません。",
                "TRIMASEL本体のフォルダーは消えません。終了したあとで、そのフォルダーを削除してください。",
            ],
            remove_location: "場所：",
            remove_confirm: "消して終了",
            remove_failed: "保存データを消せませんでした",
            remove_failed_lines: &["TRIMASELを終了してから、下のフォルダーを削除してください。"],

            model_unavailable_title: "この構成ではZenzを使えません",
            model_unavailable_lines: &[
                "Zenzは、同梱の日本語変換（Mozkey）と一緒に動きます。",
                "この構成にはMozkeyが入っていないため、使えません。日本語入力はそのまま使えます。",
            ],
            model_ready_title: "Zenzモデルは入っています",
            model_ready_lines: &["ファイルを照合しました。文脈補正の動作は確認できません。"],
            model_ready_next_lines: &[
                "次の起動時にモデルを再照合し、変換エンジンに保存先を伝えます。",
            ],
            model_progress_title: "Zenzモデルをダウンロードしています",
            model_progress_lines: &["終わるまで、キーボードに戻って入力を続けられます。"],
            model_stop: "中止する",
            model_added_title: "Zenzモデルを入れました",
            model_failed_title: "Zenzモデルを入れられませんでした",
            model_failed_lines: &[
                "モデルは使えませんが、日本語入力はそのまま使えます。",
                "ネットワークと空き容量を確かめてから、もう一度試してください。",
            ],
            model_check_failed_title: "ファイルを確認できませんでした",
            model_check_failed_lines: &[
                "下のフォルダーのファイルを読み書きできませんでした。日本語入力はそのまま使えます。",
                "ファイルのコピー中やほかのアプリで使用中のときは、終わってからもう一度試してください。",
                "モデルのファイルは、下のフォルダーに直接置いてください。",
            ],
            model_not_found_title: "ファイルが見つかりませんでした",
            model_not_found_lines: &[
                "保存先のフォルダーに、サイズとSHA-256が合うファイルがありませんでした。",
                "ファイルを保存先のフォルダーに置いてから、もう一度選んでください。",
            ],
            model_invalid_title: "ファイルが合いませんでした",
            model_invalid_lines: &[
                "保存先のフォルダーにあるファイルは、サイズかSHA-256が合わないため使いません。",
                "正しいファイルに置き換えるか、ダウンロードを選んでください。日本語入力はそのまま使えます。",
            ],
            model_location: "保存先：",
            detail: "詳細：",

            blocked_title: "文字を送れませんでした",
            blocked_key_title: "キーを送れませんでした",
            blocked_lines: &[
                "入力先のウィンドウが受け取りませんでした。",
                "管理者として動いているアプリや、Windowsの確認画面には送れません。",
                "入力したいウィンドウをクリックして選んでから、もう一度試してください。",
            ],
            refused_title: "入力先が文字を受け取りませんでした",
            refused_lines: &["入力先のアプリが、送った文字を受け取りませんでした。"],
            not_sent: "まだ送れていない文字：",
            characters: "文字",
            send_again: "もう一度送る",
            discard_text: "この文字を捨てる",
            close_notice: "閉じる",
        }
    }

    pub fn english() -> Self {
        Self {
            menu_title: "Menu",
            private_label: "Type a password or secret",
            private_off: "Off",
            private_on: "On: typed as is, not remembered",
            clear_label: "Erase conversion learning",
            clear_detail: "Favorite conversions and 英 / あ choices",
            model_label: "Pick kanji from context (Zenz)",
            model_unavailable: "Not available in this setup",
            model_checking: "Checking...",
            model_missing: "No model installed",
            model_downloading: "Downloading",
            model_ready: "Model verified",
            model_ready_next: "Added. Recheck on restart",
            model_failed: "Could not be added: try again",
            model_check_failed: "Could not check the file: try again",
            model_invalid: "The file does not match: add it again",
            license_label: "Licenses",
            license_detail: "TRIMASEL and bundled components",
            remove_label: "Erase saved data and quit",
            remove_detail: "Use before you delete TRIMASEL",
            back_to_keyboard: "Back to the keyboard",
            back_to_menu: "Back to the menu",
            try_again: "Try again",
            cancel: "Cancel",
            previous_page: "Previous page",
            next_page: "Next page",
            previous_section: "Previous part",
            next_section: "Next part",
            page: "Page",
            section: "Part",
            read_to_the_end: "Read to the last page to choose Download",

            clear_question: "Erase conversion learning?",
            clear_explanation: &[
                "This erases the order of the conversions you use often and your 英 / あ choice \
                 for each word.",
                "Your settings are kept.",
                "This cannot be undone.",
            ],
            clear_confirm: "Erase",
            clear_done: "Conversion learning was erased",
            clear_done_lines: &["Conversions are back in their original order."],
            clear_failed: "Some of it could not be erased",
            clear_failed_lines: &[
                "Part of the conversion learning could not be erased.",
                "It cannot be erased while Japanese conversion is stopped. Try again while it \
                 is running.",
            ],

            remove_question: "Erase all saved data and quit?",
            remove_explanation: &[
                "Erased: settings, phrases, conversion learning, the user dictionary, and downloaded models",
                "Use this before you delete TRIMASEL. It cannot be undone.",
                "The TRIMASEL folder itself stays. Delete it after TRIMASEL has quit.",
            ],
            remove_location: "Location: ",
            remove_confirm: "Erase and quit",
            remove_failed: "The saved data could not be erased",
            remove_failed_lines: &["Quit TRIMASEL, then delete the folder below."],

            model_unavailable_title: "Zenz is not available in this setup",
            model_unavailable_lines: &[
                "Zenz works together with the bundled Japanese conversion (Mozkey).",
                "This setup has no Mozkey, so Zenz cannot be used. Japanese input works without it.",
            ],
            model_ready_title: "The Zenz model is on your PC",
            model_ready_lines: &[
                "File verified. TRIMASEL cannot confirm that context correction is running.",
            ],
            model_ready_next_lines: &[
                "At startup, TRIMASEL checks the file again and tells the engine where to find it.",
            ],
            model_progress_title: "Downloading the Zenz model",
            model_progress_lines: &["You can go back to the keyboard and keep typing meanwhile."],
            model_stop: "Stop",
            model_added_title: "The Zenz model was added",
            model_failed_title: "The Zenz model could not be added",
            model_failed_lines: &[
                "The model is not in use. Japanese input works without it.",
                "Check your network and free disk space, then try again.",
            ],
            model_check_failed_title: "The file could not be checked",
            model_check_failed_lines: &[
                "Files in the folder below could not be read or written. Japanese input works \
                 without them.",
                "If a file is being copied or is open in another app, wait until that is \
                 finished, then try again.",
                "Put the model file directly into the folder below.",
            ],
            model_not_found_title: "The file was not found",
            model_not_found_lines: &[
                "The folder below has no file whose size and SHA-256 match.",
                "Put the file into that folder, then choose this again.",
            ],
            model_invalid_title: "The file does not match",
            model_invalid_lines: &[
                "The file in the folder below is not used: its size or SHA-256 does not match.",
                "Replace it with the right file, or choose Download. Japanese input works \
                 without it.",
            ],
            model_location: "Saved in: ",
            detail: "Detail: ",

            blocked_title: "The text was not sent",
            blocked_key_title: "The key was not sent",
            blocked_lines: &[
                "The window you are typing into did not take it.",
                "Apps that run as administrator and Windows confirmation screens cannot \
                 receive it.",
                "Click the window you want to type into, then try again.",
            ],
            refused_title: "The app did not take the text",
            refused_lines: &["The app you are typing into did not accept the text."],
            not_sent: "Not sent yet: ",
            characters: " characters",
            send_again: "Send again",
            discard_text: "Discard this text",
            close_notice: "Close",
        }
    }
}

/// What the keyboard should do after a press on a menu screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRequest {
    SaveConversion(ConversionPreferences),
    None,
    /// Flip the "type a password or secret" switch.
    TogglePrivate,
    /// Erase conversion learning, then call [`Menu::learning_cleared`].
    ClearLearning,
    /// Saved data was erased: quit.
    Exit,
}

/// A long text cut into pages.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pages {
    lines: Vec<String>,
    per_page: usize,
    page: usize,
}

impl Pages {
    fn new(text: &str, per_page: usize) -> Self {
        Self {
            lines: wrap_text(text, PanelText::Small.columns()),
            per_page: per_page.max(1),
            page: 0,
        }
    }

    /// Keep a long download address with its label, wrapping at path
    /// separators so the file name can be copied as a whole.
    fn consent(text: &str, per_page: usize) -> Self {
        let columns = PanelText::Small.columns();
        let mut pages = Self::new("", per_page);
        for line in text.split_inclusive('\n') {
            let wrapped = wrap_text(line, columns);
            let Some(start) = line.find("https://").filter(|_| wrapped.len() > 1) else {
                pages.lines.extend(wrapped);
                continue;
            };
            let (label, url) = line.trim_end().split_at(start);
            let mut group = wrap_text(label.trim_end(), columns);
            let mut row = String::new();
            for part in url.split_inclusive('/') {
                if row.len() + part.len() > columns && !row.is_empty() {
                    group.extend(wrap_text(&row, columns));
                    row.clear();
                }
                row.push_str(part);
            }
            group.extend(wrap_text(&row, columns));
            let remaining = pages.per_page - pages.lines.len() % pages.per_page;
            if group.len() > remaining && group.len() <= pages.per_page {
                pages
                    .lines
                    .resize(pages.lines.len() + remaining, String::new());
            }
            pages.lines.extend(group);
        }
        pages
    }

    fn count(&self) -> usize {
        self.lines.len().div_ceil(self.per_page).max(1)
    }

    fn is_last(&self) -> bool {
        self.page + 1 >= self.count()
    }

    fn visible(&self) -> Vec<String> {
        self.lines
            .iter()
            .skip(self.page * self.per_page)
            .take(self.per_page)
            .cloned()
            .collect()
    }

    fn turn(&mut self, forward: bool) {
        if forward && !self.is_last() {
            self.page += 1;
        } else if !forward && self.page > 0 {
            self.page -= 1;
        }
    }
}

/// Actions that require a fresh press on the first panel button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Confirmation {
    Download,
    ClearLearning,
    RemoveData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Conversion(ConversionPreferences),
    Menu,
    ConfirmClear,
    ConfirmRemove,
    Notice {
        title: String,
        lines: Vec<String>,
        /// Show a "Try again" button that opens the model consent screen.
        retry_model: bool,
    },
    Consent {
        text: ConsentText,
        pages: Pages,
        /// The last page was shown, so everything was readable.
        read: bool,
    },
    /// Download or file check in progress.
    ModelProgress {
        /// A file check, not a download.
        file_check: bool,
    },
    License {
        sections: Vec<(String, Pages)>,
        section: usize,
    },
}

enum ModelProblem<'a> {
    Invalid(&'a str),
    CheckFailed(&'a str),
    Failed(&'a str),
}

// Menu items, in display order.
const ITEM_PRIVATE: usize = 0;
const ITEM_CLEAR: usize = 1;
const ITEM_MODEL: usize = 2;
const ITEM_LICENSE: usize = 3;
const ITEM_REMOVE: usize = 4;
const ITEM_CONVERSION: usize = 5;

/// The menu and its screens.
pub struct Menu {
    pub(crate) conversion: ConversionPreferences,
    services: Box<dyn MenuServices>,
    language: UiLanguage,
    text: MenuText,
    screen: Option<Screen>,
    /// Height of the panel's text area, which sets the lines per page.
    body_height: f32,
}

impl std::fmt::Debug for Menu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Menu")
            .field("open", &self.screen.is_some())
            .finish_non_exhaustive()
    }
}

fn megabytes(bytes: u64) -> String {
    let tenths = (u128::from(bytes) + 50_000) / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

impl Menu {
    /// A closed menu. `body_height` is the height of a panel's text area
    /// in canvas pixels (`Layout::panel_body`).
    pub fn new(language: UiLanguage, body_height: f32) -> Self {
        Self {
            conversion: ConversionPreferences::default(),
            services: Box::new(NoServices),
            language,
            text: MenuText::for_language(language),
            screen: None,
            body_height,
        }
    }

    /// Connects the menu to the application.
    pub fn set_services(&mut self, services: Box<dyn MenuServices>) {
        self.services = services;
    }

    /// Changes the language and the size of the text area. Closes the open
    /// screen, whose text was laid out for the old values.
    pub fn configure(&mut self, language: UiLanguage, body_height: f32) {
        self.language = language;
        self.text = MenuText::for_language(language);
        self.body_height = body_height;
        self.screen = None;
    }

    pub fn text(&self) -> &MenuText {
        &self.text
    }

    pub(super) fn confirmation(&self) -> Option<Confirmation> {
        match self.screen {
            Some(Screen::Consent { read: true, .. }) => Some(Confirmation::Download),
            Some(Screen::ConfirmClear) => Some(Confirmation::ClearLearning),
            Some(Screen::ConfirmRemove) => Some(Confirmation::RemoveData),
            _ => None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    /// The menu button: opens the menu, or closes whatever screen is open.
    pub fn toggle(&mut self) {
        self.screen = match self.screen {
            Some(_) => None,
            None => Some(Screen::Menu),
        };
    }

    pub fn close(&mut self) {
        self.screen = None;
    }

    fn small_lines(&self) -> usize {
        PanelText::Small.lines(self.body_height)
    }

    fn notice(&mut self, title: &str, lines: &[&str], extra: &[String]) {
        self.notice_with_retry(title, lines, extra, false);
    }

    fn notice_with_retry(
        &mut self,
        title: &str,
        lines: &[&str],
        extra: &[String],
        retry_model: bool,
    ) {
        let mut all: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
        all.extend(extra.iter().cloned());
        self.screen = Some(Screen::Notice {
            title: title.to_owned(),
            lines: all,
            retry_model,
        });
    }

    fn show_model_problem(&mut self, problem: ModelProblem<'_>) {
        let t = self.text.clone();
        match problem {
            ModelProblem::Invalid(detail) => {
                let extra = [
                    format!("{}{}", t.model_location, self.services.model_folder()),
                    format!("{}{detail}", t.detail),
                ];
                self.notice_with_retry(t.model_invalid_title, t.model_invalid_lines, &extra, true);
            }
            ModelProblem::CheckFailed(detail) => {
                let extra = [
                    format!("{}{}", t.model_location, self.services.model_folder()),
                    format!("{}{detail}", t.detail),
                ];
                self.notice_with_retry(
                    t.model_check_failed_title,
                    t.model_check_failed_lines,
                    &extra,
                    true,
                );
            }
            ModelProblem::Failed(detail) => {
                let detail = format!("{}{detail}", t.detail);
                self.notice_with_retry(t.model_failed_title, t.model_failed_lines, &[detail], true);
            }
        }
    }

    fn open_consent(&mut self) {
        let text = self.services.model_consent(self.language);
        let pages = Pages::consent(&text.body, self.small_lines());
        let read = pages.is_last();
        self.screen = Some(Screen::Consent { text, pages, read });
    }

    /// Call after erasing conversion learning; shows the result.
    pub fn learning_cleared(&mut self, complete: bool) {
        let t = self.text.clone();
        if complete {
            self.notice(t.clear_done, t.clear_done_lines, &[]);
        } else {
            self.notice(t.clear_failed, t.clear_failed_lines, &[]);
        }
    }

    /// Follows a download or file check to its end. Call once per frame.
    pub fn poll(&mut self) {
        let Some(Screen::ModelProgress { file_check }) = self.screen else {
            return;
        };
        let t = self.text.clone();
        match self.services.model_status() {
            ModelStatus::Checking | ModelStatus::Downloading { .. } => {}
            ModelStatus::Ready { active } => {
                let lines = if active {
                    t.model_ready_lines
                } else {
                    t.model_ready_next_lines
                };
                self.notice(t.model_added_title, lines, &[]);
            }
            ModelStatus::Missing if file_check => {
                let folder = format!("{}{}", t.model_location, self.services.model_folder());
                self.notice(t.model_not_found_title, t.model_not_found_lines, &[folder]);
            }
            ModelStatus::Invalid(detail) => {
                self.show_model_problem(ModelProblem::Invalid(&detail));
            }
            ModelStatus::CheckFailed(detail) => {
                self.show_model_problem(ModelProblem::CheckFailed(&detail));
            }
            ModelStatus::Failed(detail) => {
                self.show_model_problem(ModelProblem::Failed(&detail));
            }
            // Stopped by the user, or nothing to follow any more.
            ModelStatus::Missing | ModelStatus::Unavailable => self.screen = Some(Screen::Menu),
        }
    }

    fn model_detail(&self, status: &ModelStatus) -> String {
        let t = &self.text;
        match status {
            ModelStatus::Unavailable => t.model_unavailable.to_owned(),
            ModelStatus::Checking => t.model_checking.to_owned(),
            ModelStatus::Missing => t.model_missing.to_owned(),
            ModelStatus::Downloading { received, total } => {
                let percent = if *total == 0 {
                    0
                } else {
                    u128::from(*received) * 100 / u128::from(*total)
                };
                format!("{} {percent}%", t.model_downloading)
            }
            ModelStatus::Ready { active: true } => t.model_ready.to_owned(),
            ModelStatus::Ready { active: false } => t.model_ready_next.to_owned(),
            ModelStatus::Invalid(_) => t.model_invalid.to_owned(),
            ModelStatus::CheckFailed(_) => t.model_check_failed.to_owned(),
            ModelStatus::Failed(_) => t.model_failed.to_owned(),
        }
    }

    pub(crate) fn review_page_size(&self) -> usize {
        PanelText::Large.lines(self.body_height)
    }

    pub(crate) fn words(&self, ja: &'static str, en: &'static str) -> &'static str {
        match self.language {
            UiLanguage::Japanese => ja,
            UiLanguage::English => en,
        }
    }

    pub(super) fn no_phrase_target(&mut self) {
        self.notice(
            self.words("入力先が見つかりません", "No focused window"),
            &[self.words(
                "入力先を選んでから「定型文」を開き直してください。",
                "Focus the destination and open Phrases again.",
            )],
            &[],
        );
    }

    pub(crate) fn save_failed(&mut self) {
        self.notice(
            self.words("設定を保存できませんでした", "Could not save settings"),
            &[self.words(
                "変更は適用されましたが、再起動すると元に戻ることがあります。",
                "Changes are in effect but may be lost on restart.",
            )],
            &[],
        );
    }

    fn conversion_panel(&self, p: ConversionPreferences) -> PanelView {
        let words = |ja, en| self.words(ja, en);
        let status = self.services.model_status();
        let mut panel = PanelView {
            title: words("変換の設定", "Conversion settings").into(),
            buttons: vec![PanelButton::default(), PanelButton::new(self.text.cancel)],
            ..PanelView::default()
        };
        let restart = self.services.needs_conversion_restart();
        if restart {
            panel.note = words("変換停止中", "Conversion stopped").into();
            panel
                .buttons
                .push(PanelButton::new(words("変換を再起動", "Restart")));
        }
        // A server without the optional model controls can still be restarted.
        // Keep each action in the same button slot on both screens.
        if !status.can_edit_conversion() {
            if restart {
                panel.lines = wrap_lines(
                    &[
                        words(
                            "日本語変換を自動で再起動できませんでした。",
                            "Japanese conversion could not restart automatically.",
                        ),
                        words(
                            "「変換を再起動」を押して、もう一度試してください。",
                            "Select Restart to try again.",
                        ),
                        words(
                            "起動中も英字を入力できます。",
                            "You can still type in English while it starts.",
                        ),
                    ],
                    &[],
                );
            }
            panel.buttons[1] = PanelButton::new(self.text.back_to_menu);
            return panel;
        }
        panel.buttons[0] = PanelButton::new(words("保存", "Save")).look(ButtonLook::Primary);
        let ready = matches!(status, ModelStatus::Ready { active: true });
        let zenz = p.effective(ready).enabled;
        let switch = |label, on| {
            PanelButton::new(label)
                .detail(if on {
                    words("オン", "On")
                } else {
                    words("オフ", "Off")
                })
                .look(if on {
                    ButtonLook::On
                } else {
                    ButtonLook::Normal
                })
        };
        let mut live = switch(
            words("入力中に自動で変換する", "Convert as you type"),
            p.live_conversion || zenz,
        );
        if zenz {
            live = live
                .detail(words(
                    "オン（Zenz補正に必要）",
                    "On while Zenz correction is on",
                ))
                .enabled(false);
        }
        let mut correction = switch(
            words("入力中にZenzで補正する", "Correct with Zenz as you type"),
            zenz,
        );
        if !ready {
            correction = correction.detail(self.model_detail(&status)).enabled(false);
        }
        let history = match p.history {
            HistoryMode::Learn => words("覚えて使う", "Remember and use"),
            HistoryMode::ReadOnly => words("過去の履歴だけ使う", "Use past choices only"),
            HistoryMode::Off => words("覚えず、使わない", "Do not remember or use"),
        };
        let delay = p.delay_ms.unwrap_or(700);
        let detail = match p.delay_ms {
            Some(ms) => format!("{ms} {}", words("ミリ秒", "ms")),
            None => words(
                "指定なし（標準は700ミリ秒）",
                "Server setting (default 700 ms)",
            )
            .to_owned(),
        };
        PanelView {
            items: vec![
                live,
                correction,
                switch(
                    words(
                        "Zenzで確定した補正を覚えて使う",
                        "Remember and reuse Zenz corrections",
                    ),
                    p.feedback_learning,
                ),
                PanelButton::new(words("変換履歴の学習", "Conversion history")).detail(history),
                PanelButton::new(words(
                    "Zenzの待ち時間を100ミリ秒短く",
                    "Shorten Zenz delay by 100 ms",
                ))
                .detail(&detail)
                .enabled(delay > 0),
                PanelButton::new(words(
                    "Zenzの待ち時間を100ミリ秒長く",
                    "Lengthen Zenz delay by 100 ms",
                ))
                .detail(detail)
                .enabled(delay < 5000),
            ],
            ..panel
        }
    }

    /// The open screen. `private` is the state of the "type a password or
    /// secret" switch; `can_switch_private` is `false` when the input layer
    /// has no such switch.
    pub fn panel(&self, private: bool, can_switch_private: bool) -> Option<PanelView> {
        let t = &self.text;
        let back_to_menu = PanelButton::new(t.back_to_menu);
        Some(match self.screen.as_ref()? {
            Screen::Menu => {
                let status = self.services.model_status();
                let mut items = vec![PanelButton::default(); 6];
                items[ITEM_PRIVATE] = PanelButton::new(t.private_label)
                    .detail(if private { t.private_on } else { t.private_off })
                    .look(if private {
                        ButtonLook::On
                    } else {
                        ButtonLook::Normal
                    })
                    .enabled(can_switch_private);
                items[ITEM_CLEAR] = PanelButton::new(t.clear_label).detail(t.clear_detail);
                items[ITEM_MODEL] = PanelButton::new(t.model_label)
                    .detail(self.model_detail(&status))
                    .enabled(status != ModelStatus::Checking);
                items[ITEM_LICENSE] = PanelButton::new(t.license_label).detail(t.license_detail);
                items[ITEM_REMOVE] = PanelButton::new(t.remove_label).detail(t.remove_detail);
                let restart = self.services.needs_conversion_restart();
                items[ITEM_CONVERSION] =
                    PanelButton::new(self.words("変換の設定", "Conversion settings"))
                        .detail(if restart {
                            self.words("変換を再起動できます", "Restart conversion")
                        } else if status == ModelStatus::Unavailable {
                            t.model_unavailable
                        } else {
                            self.words("入力中の変換と学習", "Live conversion and learning")
                        })
                        .enabled(restart || status.can_edit_conversion());
                PanelView {
                    title: t.menu_title.to_owned(),
                    note: format!("TRIMASEL {}", env!("CARGO_PKG_VERSION")),
                    buttons: vec![PanelButton::new(t.back_to_keyboard)],
                    items,
                    ..PanelView::default()
                }
            }
            Screen::Conversion(p) => self.conversion_panel(*p),
            Screen::ConfirmClear => PanelView {
                title: t.clear_question.to_owned(),
                lines: wrap_lines(t.clear_explanation, &[]),
                buttons: vec![
                    PanelButton::new(t.clear_confirm).look(ButtonLook::Danger),
                    PanelButton::new(t.cancel),
                ],
                ..PanelView::default()
            },
            Screen::ConfirmRemove => PanelView {
                title: t.remove_question.to_owned(),
                lines: wrap_lines(
                    t.remove_explanation,
                    &[format!(
                        "{}{}",
                        t.remove_location,
                        self.services.data_folder()
                    )],
                ),
                buttons: vec![
                    PanelButton::new(t.remove_confirm).look(ButtonLook::Danger),
                    PanelButton::new(t.cancel),
                ],
                ..PanelView::default()
            },
            Screen::Notice {
                title,
                lines,
                retry_model,
            } => PanelView {
                title: title.clone(),
                lines: lines
                    .iter()
                    .flat_map(|l| wrap_text(l, PanelText::Large.columns()))
                    .collect(),
                buttons: if *retry_model {
                    vec![
                        PanelButton::new(t.try_again).look(ButtonLook::Primary),
                        back_to_menu,
                    ]
                } else {
                    vec![back_to_menu]
                },
                ..PanelView::default()
            },
            Screen::Consent { text, pages, read } => PanelView {
                title: text.title.clone(),
                note: if *read {
                    format!("{} {} / {}", t.page, pages.page + 1, pages.count())
                } else {
                    format!(
                        "{} {} / {}   {}",
                        t.page,
                        pages.page + 1,
                        pages.count(),
                        t.read_to_the_end
                    )
                },
                lines: pages.visible(),
                text: PanelText::Small,
                buttons: vec![
                    PanelButton::new(text.accept.as_str())
                        .look(ButtonLook::Primary)
                        .enabled(*read),
                    PanelButton::new(text.check_file.as_str()),
                    PanelButton::new(text.decline.as_str()),
                    PanelButton::new(t.previous_page).enabled(pages.page > 0),
                    PanelButton::new(t.next_page).enabled(!pages.is_last()),
                ],
                ..PanelView::default()
            },
            Screen::ModelProgress { file_check: true } => PanelView {
                title: self
                    .words(
                        "Zenzモデルのファイルを確認しています",
                        "Checking the Zenz model file",
                    )
                    .to_owned(),
                lines: wrap_lines(t.model_progress_lines, &[]),
                buttons: vec![PanelButton::new(t.back_to_keyboard)],
                ..PanelView::default()
            },
            Screen::ModelProgress { file_check: false } => {
                let mut lines = Vec::new();
                match self.services.model_status() {
                    ModelStatus::Downloading { received, total } => {
                        lines.push(format!("{} / {}", megabytes(received), megabytes(total)))
                    }
                    _ => lines.push(t.model_checking.to_owned()),
                }
                lines.extend(t.model_progress_lines.iter().map(|l| (*l).to_owned()));
                PanelView {
                    title: t.model_progress_title.to_owned(),
                    lines,
                    buttons: vec![
                        PanelButton::new(t.back_to_keyboard),
                        PanelButton::new(t.model_stop),
                    ],
                    ..PanelView::default()
                }
            }
            Screen::License { sections, section } => {
                let (title, pages) = &sections[*section];
                PanelView {
                    title: title.clone(),
                    note: format!(
                        "{} {} / {}   {} {} / {}",
                        t.section,
                        section + 1,
                        sections.len(),
                        t.page,
                        pages.page + 1,
                        pages.count()
                    ),
                    lines: pages.visible(),
                    text: PanelText::Small,
                    buttons: vec![
                        PanelButton::new(t.previous_section).enabled(*section > 0),
                        PanelButton::new(t.previous_page).enabled(pages.page > 0),
                        PanelButton::new(t.next_page).enabled(!pages.is_last()),
                        PanelButton::new(t.next_section).enabled(section + 1 < sections.len()),
                        back_to_menu,
                    ],
                    ..PanelView::default()
                }
            }
        })
    }

    /// `true` for buttons that repeat while the trigger is held (turning
    /// pages or adjusting the Zenz delay).
    pub fn repeats(&self, target: Target) -> bool {
        matches!(
            (&self.screen, target),
            (Some(Screen::Conversion(_)), Target::MenuItem(4 | 5))
                | (Some(Screen::Consent { .. }), Target::PanelButton(3 | 4))
                | (Some(Screen::License { .. }), Target::PanelButton(1 | 2))
        )
    }

    fn open_model(&mut self) {
        let t = self.text.clone();
        match self.services.model_status() {
            ModelStatus::Unavailable => {
                self.notice(t.model_unavailable_title, t.model_unavailable_lines, &[]);
            }
            ModelStatus::Checking => {}
            ModelStatus::Downloading { .. } => {
                self.screen = Some(Screen::ModelProgress { file_check: false });
            }
            ModelStatus::Ready { active } => {
                let lines = if active {
                    t.model_ready_lines
                } else {
                    t.model_ready_next_lines
                };
                self.notice(t.model_ready_title, lines, &[]);
            }
            ModelStatus::Missing => self.open_consent(),
            ModelStatus::Invalid(detail) => {
                self.show_model_problem(ModelProblem::Invalid(&detail));
            }
            ModelStatus::CheckFailed(detail) => {
                self.show_model_problem(ModelProblem::CheckFailed(&detail));
            }
            ModelStatus::Failed(detail) => {
                self.show_model_problem(ModelProblem::Failed(&detail));
            }
        }
    }

    fn open_licenses(&mut self) {
        let per_page = self.small_lines();
        let sections: Vec<(String, Pages)> = self
            .services
            .licenses(self.language)
            .into_iter()
            .map(|l| (l.title, Pages::new(&l.body, per_page)))
            .collect();
        if !sections.is_empty() {
            self.screen = Some(Screen::License {
                sections,
                section: 0,
            });
        }
    }

    /// A press on a menu item or a panel button.
    pub fn click(&mut self, target: Target) -> MenuRequest {
        let Some(screen) = self.screen.as_mut() else {
            return MenuRequest::None;
        };
        match (screen, target) {
            (Screen::Menu, Target::MenuItem(i)) => match i {
                ITEM_PRIVATE => return MenuRequest::TogglePrivate,
                ITEM_CLEAR => self.screen = Some(Screen::ConfirmClear),
                ITEM_MODEL => self.open_model(),
                ITEM_LICENSE => self.open_licenses(),
                ITEM_REMOVE => self.screen = Some(Screen::ConfirmRemove),
                ITEM_CONVERSION
                    if self.services.model_status().can_edit_conversion()
                        || self.services.needs_conversion_restart() =>
                {
                    self.screen = Some(Screen::Conversion(self.conversion))
                }
                _ => {}
            },
            (Screen::Menu, Target::PanelButton(0)) => self.screen = None,
            (Screen::Conversion(p), Target::MenuItem(i)) => {
                let status = self.services.model_status();
                if !status.can_edit_conversion() {
                    return MenuRequest::None;
                }
                let ready = matches!(status, ModelStatus::Ready { active: true });
                let delay = p.delay_ms.unwrap_or(700);
                match i {
                    0 if !p.effective(ready).enabled => p.live_conversion = !p.live_conversion,
                    1 if ready => p.zenz = Some(!p.zenz.unwrap_or(true)),
                    2 => p.feedback_learning = !p.feedback_learning,
                    3 => {
                        p.history = match p.history {
                            HistoryMode::Learn => HistoryMode::ReadOnly,
                            HistoryMode::ReadOnly => HistoryMode::Off,
                            HistoryMode::Off => HistoryMode::Learn,
                        }
                    }
                    4 => p.delay_ms = Some(delay.saturating_sub(100)),
                    5 => p.delay_ms = Some((delay + 100).min(5000)),
                    _ => {}
                }
            }
            (Screen::Conversion(_), Target::PanelButton(1)) => self.screen = Some(Screen::Menu),
            (Screen::Conversion(_), Target::PanelButton(2)) => {
                if self.services.restart_conversion()
                    && !self.services.model_status().can_edit_conversion()
                {
                    self.screen = Some(Screen::Menu);
                }
            }
            (Screen::Conversion(p), Target::PanelButton(0))
                if self.services.model_status().can_edit_conversion() =>
            {
                let next = *p;
                if self.services.apply_conversion(next) {
                    self.conversion = next;
                    self.screen = Some(Screen::Menu);
                    return MenuRequest::SaveConversion(next);
                }
                self.notice(
                    self.words(
                        "変換の設定を変更できませんでした",
                        "Could not change conversion settings",
                    ),
                    &[self.words(
                        "日本語変換が使えるときに、もう一度試してください。",
                        "Try again when Japanese conversion is available.",
                    )],
                    &[],
                );
            }
            (Screen::ConfirmClear, Target::PanelButton(0)) => return MenuRequest::ClearLearning,
            (Screen::ConfirmRemove, Target::PanelButton(0)) => {
                match self.services.remove_user_data() {
                    Ok(()) => {
                        self.screen = None;
                        return MenuRequest::Exit;
                    }
                    Err(detail) => {
                        let t = self.text.clone();
                        let extra = [
                            format!("{}{}", t.remove_location, self.services.data_folder()),
                            format!("{}{detail}", t.detail),
                        ];
                        self.notice(t.remove_failed, t.remove_failed_lines, &extra);
                    }
                }
            }
            (Screen::ConfirmClear | Screen::ConfirmRemove, Target::PanelButton(1))
            | (
                Screen::Notice {
                    retry_model: false, ..
                },
                Target::PanelButton(0),
            )
            | (
                Screen::Notice {
                    retry_model: true, ..
                },
                Target::PanelButton(1),
            ) => self.screen = Some(Screen::Menu),
            (
                Screen::Notice {
                    retry_model: true, ..
                },
                Target::PanelButton(0),
            ) => self.open_consent(),
            (Screen::Consent { pages, read, .. }, Target::PanelButton(i)) => match i {
                // Only this button, and only after every page was shown,
                // starts the download.
                0 if *read => {
                    self.services.accept_model_download();
                    self.screen = Some(Screen::ModelProgress { file_check: false });
                }
                1 => {
                    self.services.check_model_file();
                    self.screen = Some(Screen::ModelProgress { file_check: true });
                }
                2 => self.screen = Some(Screen::Menu),
                3 => pages.turn(false),
                4 => {
                    pages.turn(true);
                    *read |= pages.is_last();
                }
                _ => {}
            },
            (Screen::ModelProgress { .. }, Target::PanelButton(0)) => self.screen = None,
            (Screen::ModelProgress { file_check: false }, Target::PanelButton(1)) => {
                self.services.cancel_model_download();
                self.screen = Some(Screen::Menu);
            }
            (Screen::License { sections, section }, Target::PanelButton(i)) => match i {
                0 if *section > 0 => *section -= 1,
                1 => sections[*section].1.turn(false),
                2 => sections[*section].1.turn(true),
                3 if *section + 1 < sections.len() => *section += 1,
                4 => self.screen = Some(Screen::Menu),
                _ => {}
            },
            _ => {}
        }
        MenuRequest::None
    }
}

fn wrap_lines(lines: &[&str], extra: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| (*l).to_owned())
        .chain(extra.iter().cloned())
        .flat_map(|l| wrap_text(&l, PanelText::Large.columns()))
        .collect()
}

/// Why committed text or a key did not arrive, for [`delivery_panel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeliveryProblem {
    /// The focused window refused the input.
    Blocked,
    /// The application on the local protocol refused the text.
    Refused,
}

/// The notice shown when text or a key did not reach its target.
/// `waiting` is the text that was not sent; it is shown only as a number of
/// characters while `private` is on, so a password never appears on the
/// keyboard. Button 0 sends the text again (or closes the notice when
/// nothing waits); button 1 discards the text.
pub(crate) fn delivery_panel(
    t: &MenuText,
    problem: DeliveryProblem,
    waiting: &str,
    private: bool,
) -> PanelView {
    let (title, lines) = match problem {
        DeliveryProblem::Blocked if waiting.is_empty() => (t.blocked_key_title, t.blocked_lines),
        DeliveryProblem::Blocked => (t.blocked_title, t.blocked_lines),
        DeliveryProblem::Refused => (t.refused_title, t.refused_lines),
    };
    let mut extra = Vec::new();
    if !waiting.is_empty() {
        let count = waiting.chars().count();
        // The end of the text, short enough for one line of full-width
        // characters.
        const SHOWN: usize = 32;
        let shown = if private {
            format!("{count}{}", t.characters)
        } else if count > SHOWN {
            let tail: String = waiting.chars().skip(count - SHOWN).collect();
            format!("…{tail}")
        } else {
            waiting.to_owned()
        };
        extra.push(format!("{}{shown}", t.not_sent));
    }
    let buttons = if waiting.is_empty() {
        vec![PanelButton::new(t.close_notice)]
    } else {
        vec![
            PanelButton::new(t.send_again).look(ButtonLook::Primary),
            PanelButton::new(t.discard_text),
        ]
    };
    PanelView {
        title: title.to_owned(),
        lines: wrap_lines(lines, &extra),
        buttons,
        // The text waits for an answer: send it again or discard it.
        modal: true,
        ..PanelView::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    #[derive(Default)]
    struct State {
        status: RefCell<Option<ModelStatus>>,
        accepted: Cell<u32>,
        cancelled: Cell<u32>,
        file_checks: Cell<u32>,
        removed: Cell<u32>,
        needs_restart: Cell<bool>,
        restarts: Cell<u32>,
        remove_fails: Cell<bool>,
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<State>);

    impl MenuServices for Fake {
        fn needs_conversion_restart(&self) -> bool {
            self.0.needs_restart.get()
        }
        fn restart_conversion(&self) -> bool {
            if !self.0.needs_restart.replace(false) {
                return false;
            }
            self.0.restarts.set(self.0.restarts.get() + 1);
            true
        }
        fn model_status(&self) -> ModelStatus {
            self.0
                .status
                .borrow()
                .clone()
                .unwrap_or(ModelStatus::Missing)
        }
        fn model_consent(&self, _: UiLanguage) -> ConsentText {
            ConsentText {
                title: "Download the model?".into(),
                body: (1..=40)
                    .map(|i| format!("line {i}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                accept: "Download (73.9 MB)".into(),
                decline: "Not now".into(),
                check_file: "Add from file".into(),
            }
        }
        fn accept_model_download(&self) {
            self.0.accepted.set(self.0.accepted.get() + 1);
            *self.0.status.borrow_mut() = Some(ModelStatus::Downloading {
                received: 0,
                total: 100,
            });
        }
        fn cancel_model_download(&self) {
            self.0.cancelled.set(self.0.cancelled.get() + 1);
            *self.0.status.borrow_mut() = Some(ModelStatus::Missing);
        }
        fn check_model_file(&self) {
            self.0.file_checks.set(self.0.file_checks.get() + 1);
            *self.0.status.borrow_mut() = Some(ModelStatus::Checking);
        }
        fn model_folder(&self) -> String {
            "C:/Users/you/AppData/Local/trimasel/models".into()
        }
        fn licenses(&self, _: UiLanguage) -> Vec<LicenseText> {
            vec![
                LicenseText {
                    title: "TRIMASEL (MIT License)".into(),
                    body: "MIT License\n\nPermission is hereby granted".into(),
                },
                LicenseText {
                    title: "Third-party notices".into(),
                    body: (1..=50)
                        .map(|i| format!("notice {i}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                },
            ]
        }
        fn data_folder(&self) -> String {
            "C:/Users/you/AppData/Local/trimasel".into()
        }
        fn remove_user_data(&self) -> Result<(), String> {
            if self.0.remove_fails.get() {
                return Err("a file is in use".into());
            }
            self.0.removed.set(self.0.removed.get() + 1);
            Ok(())
        }
    }

    fn menu() -> (Menu, Fake) {
        let fake = Fake::default();
        let mut menu = Menu::new(UiLanguage::Japanese, 510.0);
        menu.set_services(Box::new(fake.clone()));
        (menu, fake)
    }

    fn panel(menu: &Menu) -> PanelView {
        menu.panel(false, true).expect("a screen is open")
    }

    #[test]
    fn consent_keeps_source_and_filename_on_one_page() {
        let url = format!("https://example.org/{}/model.gguf", "a".repeat(100));
        for label in ["入手元：", "Source: "] {
            let prefix = "https://example.org/";
            let short = format!("{label}{prefix}");
            assert_eq!(Pages::consent(&short, 2).visible(), [short]);
            let address = format!(
                "{prefix}{}",
                "a".repeat(PanelText::Small.columns() - prefix.len())
            );
            let mut pages = Pages::consent(&format!("first\n{label}{address}"), 2);
            assert_eq!(pages.visible(), ["first", ""]);
            pages.turn(true);
            assert_eq!(pages.visible(), [label.trim_end(), address.as_str()]);

            let mut pages = Pages::consent(&format!("first\nsecond\n{label}{url}\nend"), 4);
            assert_eq!(pages.visible(), ["first", "second", "", ""]);
            pages.turn(true);
            let lines = pages.visible();
            assert_eq!(lines[0], label.trim_end());
            assert_eq!(lines[1..3].concat(), url);
            assert_eq!(lines[2], "model.gguf");
            assert_eq!(lines[3], "end");
        }
    }

    #[test]
    fn restart_is_separate_from_saving_or_cancelling_conversion_edits() {
        let (mut m, fake) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_CONVERSION));
        m.click(Target::MenuItem(3));
        let edited = panel(&m);
        assert_eq!(edited.items[3].detail, "過去の履歴だけ使う");
        assert_eq!(edited.buttons.len(), 2);
        m.click(Target::PanelButton(2));
        assert_eq!(fake.0.restarts.get(), 0);

        fake.0.needs_restart.set(true);
        let stopped = panel(&m);
        assert_eq!(stopped.buttons[2].label, "変換を再起動");
        assert!(stopped.lines.is_empty());
        assert!(!m.repeats(Target::PanelButton(2)));
        assert_eq!(m.click(Target::PanelButton(2)), MenuRequest::None);
        assert_eq!(fake.0.restarts.get(), 1);
        assert_eq!(panel(&m), edited);
        assert_eq!(m.conversion, ConversionPreferences::default());
        m.click(Target::PanelButton(2));
        assert_eq!(fake.0.restarts.get(), 1);
        m.click(Target::PanelButton(1));
        m.click(Target::MenuItem(ITEM_CONVERSION));
        assert_eq!(panel(&m).items[3].detail, "覚えて使う");
    }

    #[test]
    fn restart_is_reachable_without_model_settings_only_after_retries_end() {
        let fake = Fake::default();
        fake.0.status.replace(Some(ModelStatus::Unavailable));
        let mut m = Menu::new(UiLanguage::English, 510.0);
        m.set_services(Box::new(fake.clone()));
        m.toggle();
        assert!(!panel(&m).items[ITEM_CONVERSION].enabled);
        m.click(Target::MenuItem(ITEM_CONVERSION));
        assert_eq!(panel(&m).title, "Menu");
        fake.0.needs_restart.set(true);
        assert!(panel(&m).items[ITEM_CONVERSION].enabled);
        m.click(Target::MenuItem(ITEM_CONVERSION));
        let view = panel(&m);
        assert_eq!(view.title, "Conversion settings");
        assert!(view.items.is_empty());
        assert!(view.buttons[0].label.is_empty());
        assert_eq!(view.buttons[2].label, "Restart");
        assert!(view.lines.join(" ").contains("Restart"));
        assert!(view.lines.join(" ").contains("English"));
        assert!(view.lines.len() <= m.review_page_size());
        m.click(Target::MenuItem(3));
        m.click(Target::PanelButton(0));
        assert_eq!(panel(&m), view);
        m.click(Target::PanelButton(2));
        assert_eq!(fake.0.restarts.get(), 1);
        assert!(!panel(&m).items[ITEM_CONVERSION].enabled);
    }

    #[test]
    fn conversion_edits_are_bounded_and_discarded_on_cancel_or_rejection() {
        let (mut m, _) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_CONVERSION));
        assert!(!panel(&m).items[1].enabled);
        m.click(Target::MenuItem(1));
        m.click(Target::MenuItem(3));
        m.click(Target::MenuItem(3));
        assert_eq!(panel(&m).items[3].detail, "覚えず、使わない");
        for _ in 0..55 {
            m.click(Target::MenuItem(5));
        }
        assert_eq!(panel(&m).items[4].detail, "5000 ミリ秒");
        assert!(!panel(&m).items[5].enabled);
        for _ in 0..55 {
            m.click(Target::MenuItem(4));
        }
        assert_eq!(panel(&m).items[5].detail, "0 ミリ秒");
        assert!(!panel(&m).items[4].enabled);
        m.click(Target::PanelButton(1));
        m.click(Target::MenuItem(ITEM_CONVERSION));
        assert_eq!(panel(&m).items[3].detail, "覚えて使う");
        m.click(Target::MenuItem(2));
        assert_eq!(m.click(Target::PanelButton(0)), MenuRequest::None);
        assert_eq!(panel(&m).title, "変換の設定を変更できませんでした");
        assert_eq!(m.conversion, ConversionPreferences::default());
    }

    #[test]
    fn the_menu_lists_every_action_with_its_state() {
        let (mut m, fake) = menu();
        assert!(m.panel(false, true).is_none());
        m.toggle();
        let p = panel(&m);
        assert_eq!(p.title, "メニュー");
        assert_eq!(p.note, format!("TRIMASEL {}", env!("CARGO_PKG_VERSION")));
        let labels: Vec<&str> = p.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "パスワードなどを入力する",
                "変換の学習を消す",
                "文脈から漢字を選ぶ（Zenz）",
                "ライセンス",
                "保存データを消して終了",
                "変換の設定"
            ]
        );
        assert_eq!(p.items[ITEM_PRIVATE].detail, "オフ");
        assert_eq!(p.items[ITEM_MODEL].detail, "モデル未導入");
        let p = m.panel(true, true).unwrap();
        assert_eq!(p.items[ITEM_PRIVATE].detail, "オン：変換せず、覚えません");
        assert_eq!(p.items[ITEM_PRIVATE].look, ButtonLook::On);
        // Without a switch in the input layer the item does not react.
        assert!(!m.panel(false, false).unwrap().items[ITEM_PRIVATE].enabled);

        *fake.0.status.borrow_mut() = Some(ModelStatus::Downloading {
            received: 42,
            total: 100,
        });
        assert_eq!(panel(&m).items[ITEM_MODEL].detail, "ダウンロード中 42%");
        for (received, total, expected) in [
            (0, 0, "ダウンロード中 0%"),
            (1 << 62, 1 << 63, "ダウンロード中 50%"),
            (u64::MAX, u64::MAX, "ダウンロード中 100%"),
        ] {
            *fake.0.status.borrow_mut() = Some(ModelStatus::Downloading { received, total });
            assert_eq!(panel(&m).items[ITEM_MODEL].detail, expected);
        }
        *fake.0.status.borrow_mut() = Some(ModelStatus::Ready { active: true });
        let p = panel(&m);
        assert_eq!(p.items[ITEM_MODEL].detail, "モデル照合済み");
        assert_eq!(p.items[ITEM_MODEL].look, ButtonLook::Normal);
        *fake.0.status.borrow_mut() = Some(ModelStatus::Checking);
        assert!(!panel(&m).items[ITEM_MODEL].enabled);

        assert_eq!(
            m.click(Target::MenuItem(ITEM_PRIVATE)),
            MenuRequest::TogglePrivate
        );
        assert!(m.is_open(), "the switch keeps the menu open");
        m.click(Target::PanelButton(0));
        assert!(!m.is_open());
    }

    #[test]
    fn erasing_learning_asks_first_and_reports_the_result() {
        let (mut m, _) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_CLEAR));
        let p = panel(&m);
        assert_eq!(p.title, "変換の学習を消しますか？");
        assert_eq!(p.buttons[0].look, ButtonLook::Danger);
        // "Cancel" changes nothing.
        assert_eq!(m.click(Target::PanelButton(1)), MenuRequest::None);
        assert_eq!(panel(&m).title, "メニュー");

        m.click(Target::MenuItem(ITEM_CLEAR));
        assert_eq!(m.click(Target::PanelButton(0)), MenuRequest::ClearLearning);
        m.learning_cleared(true);
        assert_eq!(panel(&m).title, "変換の学習を消しました");
        m.click(Target::PanelButton(0));
        assert_eq!(panel(&m).title, "メニュー");
        m.learning_cleared(false);
        assert_eq!(panel(&m).title, "消せなかったものがあります");
    }

    #[test]
    fn a_download_starts_only_from_the_accept_button_after_the_last_page() {
        let (mut m, fake) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_MODEL));
        let p = panel(&m);
        assert_eq!(p.title, "Download the model?");
        assert_eq!(p.text, PanelText::Small);
        assert_eq!(p.lines.len(), 17);
        assert!(!p.buttons[0].enabled, "not everything was shown yet");
        assert!(p.note.contains("1 / 3"), "{}", p.note);
        assert!(p.note.contains("最後のページまで読むと"));
        // Pressing the disabled button does nothing.
        m.click(Target::PanelButton(0));
        assert_eq!(fake.0.accepted.get(), 0);
        assert!(m.repeats(Target::PanelButton(4)));
        m.click(Target::PanelButton(4));
        assert!(!panel(&m).buttons[0].enabled);
        m.click(Target::PanelButton(4));
        let p = panel(&m);
        assert_eq!(p.lines.last().unwrap(), "line 40");
        assert!(p.buttons[0].enabled);
        assert!(!p.buttons[4].enabled, "no page after the last one");
        // Going back keeps the choice available.
        m.click(Target::PanelButton(3));
        assert!(panel(&m).buttons[0].enabled);

        // "Not now" downloads nothing.
        m.click(Target::PanelButton(2));
        assert_eq!(fake.0.accepted.get(), 0);
        assert_eq!(panel(&m).title, "メニュー");

        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(0));
        assert_eq!(fake.0.accepted.get(), 1);
        let p = panel(&m);
        assert_eq!(p.title, "Zenzモデルをダウンロードしています");
        assert_eq!(p.buttons[1].label, m.text().model_stop);
        assert_eq!(p.lines[0], "0.0 MB / 0.0 MB");
        // The download goes on while the user types.
        m.click(Target::PanelButton(0));
        assert!(!m.is_open());
        m.toggle();
        m.click(Target::MenuItem(ITEM_MODEL));
        assert_eq!(panel(&m).title, "Zenzモデルをダウンロードしています");
        *fake.0.status.borrow_mut() = Some(ModelStatus::Downloading {
            received: u64::MAX,
            total: u64::MAX,
        });
        assert_eq!(
            panel(&m).lines[0],
            "18446744073709.6 MB / 18446744073709.6 MB"
        );
        *fake.0.status.borrow_mut() = Some(ModelStatus::Ready { active: false });
        m.poll();
        let p = panel(&m);
        assert_eq!(p.title, "Zenzモデルを入れました");
        assert_eq!(
            p.lines,
            ["次の起動時にモデルを再照合し、変換エンジンに保存先を伝えます。"]
        );
    }

    #[test]
    fn a_failed_or_stopped_download_is_explained() {
        let (mut m, fake) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(0));
        *fake.0.status.borrow_mut() = Some(ModelStatus::Failed("timed out".into()));
        m.poll();
        let p = panel(&m);
        assert_eq!(p.title, "Zenzモデルを入れられませんでした");
        assert_eq!(p.lines.last().unwrap(), "詳細：timed out");
        m.click(Target::PanelButton(1));
        assert_eq!(
            panel(&m).items[ITEM_MODEL].detail,
            "入れられませんでした：もう一度試せます"
        );

        // Stop: back to the menu, and the application is told.
        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(0));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(4));
        m.click(Target::PanelButton(0));
        m.click(Target::PanelButton(1));
        assert_eq!(fake.0.cancelled.get(), 1);
        assert_eq!(panel(&m).title, "メニュー");

        // A file check that finds nothing says where to put the file.
        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(1));
        assert_eq!(fake.0.file_checks.get(), 1);
        let progress = panel(&m);
        assert_eq!(progress.title, "Zenzモデルのファイルを確認しています");
        assert_eq!(progress.buttons.len(), 1);
        assert_eq!(progress.buttons[0].label, m.text().back_to_keyboard);
        m.click(Target::PanelButton(1));
        assert_eq!(fake.0.cancelled.get(), 1);
        assert_eq!(panel(&m).title, progress.title);
        *fake.0.status.borrow_mut() = Some(ModelStatus::Missing);
        m.poll();
        let p = panel(&m);
        assert_eq!(p.title, "ファイルが見つかりませんでした");
        assert_eq!(
            p.lines.last().unwrap(),
            "保存先：C:/Users/you/AppData/Local/trimasel/models"
        );

        // A file that does not match is named as such, with where it is.
        m.click(Target::PanelButton(0));
        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(1));
        *fake.0.status.borrow_mut() = Some(ModelStatus::Invalid("size 5, expected 9".into()));
        m.poll();
        let p = panel(&m);
        assert_eq!(p.title, "ファイルが合いませんでした");
        assert_eq!(p.lines.last().unwrap(), "詳細：size 5, expected 9");
        m.click(Target::PanelButton(1));
        assert_eq!(
            panel(&m).items[ITEM_MODEL].detail,
            "ファイルが合いません：入れ直せます"
        );

        // The status itself decides between download failure and file-check
        // failure, regardless of which progress screen is open.
        let folder = "C:/Users/you/AppData/Local/trimasel/models";
        for (language, network, disk, deleted, expected) in [
            (
                UiLanguage::Japanese,
                "ネットワーク",
                "空き容量",
                "削除",
                [
                    ("Zenzモデルを入れられませんでした", ""),
                    ("ファイルを確認できませんでした", "コピー中"),
                ],
            ),
            (
                UiLanguage::English,
                "network",
                "disk space",
                "deleted",
                [
                    ("The Zenz model could not be added", ""),
                    ("The file could not be checked", "being copied"),
                ],
            ),
        ] {
            for file_check in [false, true] {
                for (is_check_failure, (title, advice)) in [false, true].into_iter().zip(expected) {
                    let (mut m, fake) = menu();
                    m.configure(language, 510.0);
                    m.screen = Some(Screen::ModelProgress { file_check });
                    *fake.0.status.borrow_mut() = Some(if is_check_failure {
                        ModelStatus::CheckFailed("denied".into())
                    } else {
                        ModelStatus::Failed("denied".into())
                    });
                    m.poll();
                    let p = panel(&m);
                    assert_eq!(p.title, title);
                    let text = p.lines.join(" ");
                    assert_eq!(text.contains(network), !is_check_failure, "{text}");
                    assert_eq!(text.contains(disk), !is_check_failure, "{text}");
                    assert_eq!(text.contains(folder), is_check_failure, "{text}");
                    assert!(!text.contains(deleted) && text.contains(advice), "{text}");
                    assert!(p.lines.last().unwrap().ends_with("denied"));
                }
            }
        }

        let (mut m, fake) = menu();
        m.configure(UiLanguage::English, 510.0);
        m.toggle();
        m.click(Target::MenuItem(ITEM_MODEL));
        m.click(Target::PanelButton(1));
        assert_eq!(panel(&m).title, "Checking the Zenz model file");
        m.click(Target::PanelButton(0));
        assert!(!m.is_open());
        assert_eq!(fake.0.accepted.get(), 0);
        assert_eq!(fake.0.cancelled.get(), 0);
    }

    #[test]
    fn opening_model_after_background_failure_shows_the_reason_and_retry() {
        for (status, expected_menu_detail, expected_title, expected_detail) in [
            (
                ModelStatus::CheckFailed("file error: denied".into()),
                "確認できませんでした：もう一度試せます",
                "ファイルを確認できませんでした",
                "詳細：file error: denied",
            ),
            (
                ModelStatus::Failed("timed out".into()),
                "入れられませんでした：もう一度試せます",
                "Zenzモデルを入れられませんでした",
                "詳細：timed out",
            ),
            (
                ModelStatus::Invalid("size 5, expected 9".into()),
                "ファイルが合いません：入れ直せます",
                "ファイルが合いませんでした",
                "詳細：size 5, expected 9",
            ),
        ] {
            let (mut m, fake) = menu();
            m.toggle();
            m.click(Target::MenuItem(ITEM_MODEL));
            // Start a check and return to the keyboard before it finishes.
            m.click(Target::PanelButton(1));
            m.click(Target::PanelButton(0));
            assert!(!m.is_open());

            *fake.0.status.borrow_mut() = Some(status);
            m.poll();
            assert!(!m.is_open());

            m.toggle();
            assert_eq!(panel(&m).items[ITEM_MODEL].detail, expected_menu_detail);
            m.click(Target::MenuItem(ITEM_MODEL));
            let p = panel(&m);
            assert_eq!(p.title, expected_title);
            assert_eq!(p.lines.last().unwrap(), expected_detail);
            assert_eq!(p.buttons.len(), 2);
            assert_eq!(p.buttons[0].label, m.text().try_again);
            assert_eq!(p.buttons[0].look, ButtonLook::Primary);
            assert_eq!(p.buttons[1].label, m.text().back_to_menu);

            // Button 1 goes back to the menu.
            m.click(Target::PanelButton(1));
            assert_eq!(panel(&m).title, "メニュー");

            // Opening again still shows the error, and button 0 retries via consent.
            m.click(Target::MenuItem(ITEM_MODEL));
            assert_eq!(panel(&m).title, expected_title);
            m.click(Target::PanelButton(0));
            assert_eq!(panel(&m).title, "Download the model?");
        }

        let (mut m, fake) = menu();
        m.configure(UiLanguage::English, 510.0);
        *fake.0.status.borrow_mut() = Some(ModelStatus::CheckFailed("file error: denied".into()));
        m.toggle();
        assert_eq!(
            panel(&m).items[ITEM_MODEL].detail,
            "Could not check the file: try again"
        );
        m.click(Target::MenuItem(ITEM_MODEL));
        let p = panel(&m);
        assert_eq!(p.title, "The file could not be checked");
        assert_eq!(p.buttons[0].label, "Try again");
        assert_eq!(p.buttons[1].label, "Back to the menu");
    }

    #[test]
    fn licenses_can_be_read_page_by_page() {
        let (mut m, _) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_LICENSE));
        let p = panel(&m);
        assert_eq!(p.title, "TRIMASEL (MIT License)");
        assert_eq!(p.lines[0], "MIT License");
        assert_eq!(p.note, "項目 1 / 2   ページ 1 / 1");
        assert!(!p.buttons[0].enabled && !p.buttons[1].enabled && !p.buttons[2].enabled);
        m.click(Target::PanelButton(3));
        let p = panel(&m);
        assert_eq!(p.title, "Third-party notices");
        assert_eq!(p.note, "項目 2 / 2   ページ 1 / 3");
        assert!(!p.buttons[3].enabled);
        m.click(Target::PanelButton(2));
        assert_eq!(panel(&m).lines[0], "notice 18");
        assert!(m.repeats(Target::PanelButton(2)));
        assert!(!m.repeats(Target::PanelButton(3)));
        m.click(Target::PanelButton(4));
        assert_eq!(panel(&m).title, "メニュー");
    }

    #[test]
    fn erasing_saved_data_asks_first_and_quits_only_on_success() {
        let (mut m, fake) = menu();
        m.toggle();
        m.click(Target::MenuItem(ITEM_REMOVE));
        let p = panel(&m);
        assert_eq!(p.title, "保存データをすべて消して終了しますか？");
        assert!(
            p.lines
                .iter()
                .any(|l| l == "場所：C:/Users/you/AppData/Local/trimasel")
        );
        assert_eq!(p.buttons[0].label, "消して終了");
        m.click(Target::PanelButton(1));
        assert_eq!(fake.0.removed.get(), 0);

        fake.0.remove_fails.set(true);
        m.click(Target::MenuItem(ITEM_REMOVE));
        assert_eq!(m.click(Target::PanelButton(0)), MenuRequest::None);
        let p = panel(&m);
        assert_eq!(p.title, "保存データを消せませんでした");
        assert_eq!(p.lines.last().unwrap(), "詳細：a file is in use");

        fake.0.remove_fails.set(false);
        m.click(Target::PanelButton(0));
        m.click(Target::MenuItem(ITEM_REMOVE));
        assert_eq!(m.click(Target::PanelButton(0)), MenuRequest::Exit);
        assert_eq!(fake.0.removed.get(), 1);
    }

    #[test]
    fn delivery_notices_never_show_private_text() {
        let t = MenuText::japanese();
        let p = delivery_panel(&t, DeliveryProblem::Blocked, "こんにちは", false);
        assert_eq!(p.title, "文字を送れませんでした");
        assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：こんにちは");
        assert_eq!(p.buttons.len(), 2);
        assert!(p.modal, "the notice waits for an answer");
        let p = delivery_panel(&t, DeliveryProblem::Blocked, "hunter2", true);
        assert_eq!(p.lines.last().unwrap(), "まだ送れていない文字：7文字");
        assert!(p.lines.iter().all(|l| !l.contains("hunter2")));
        let long = "あ".repeat(60);
        let p = delivery_panel(&t, DeliveryProblem::Refused, &long, false);
        assert_eq!(
            p.lines.last().unwrap(),
            &format!("まだ送れていない文字：…{}", "あ".repeat(32))
        );
        // A key has nothing to send again.
        let p = delivery_panel(&t, DeliveryProblem::Blocked, "", false);
        assert_eq!(p.title, "キーを送れませんでした");
        assert_eq!(p.buttons.len(), 1);
        let p = delivery_panel(&MenuText::english(), DeliveryProblem::Refused, "abc", false);
        assert_eq!(p.title, "The app did not take the text");
        assert_eq!(p.buttons[1].label, "Discard this text");
    }

    #[test]
    fn both_languages_fill_every_screen() {
        for t in [MenuText::japanese(), MenuText::english()] {
            for lines in [
                t.clear_explanation,
                t.remove_explanation,
                t.blocked_lines,
                t.model_failed_lines,
                t.model_check_failed_lines,
            ] {
                assert!(!lines.is_empty());
            }
            assert!(
                !t.menu_title.is_empty()
                    && !t.read_to_the_end.is_empty()
                    && !t.model_check_failed.is_empty()
                    && !t.try_again.is_empty()
            );
        }
    }
}
