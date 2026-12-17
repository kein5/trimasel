//! Download consent (D2, D12; design Sections 5.3 and 6.2, place 1).
//!
//! [`ModelStore::download`](crate::ModelStore::download) takes a [`Consent`],
//! and the only way to make one is [`ConsentRequest::accept`], which the UI
//! calls from the dialog's accept button. A code path that never showed the
//! dialog therefore cannot start a download.

use std::path::{Path, PathBuf};

use crate::catalog::{Lang, ModelSpec, group_thousands};

/// The question shown before any network request: which file, how large,
/// its checksum, where it comes from, its license, and its attribution.
#[derive(Debug)]
pub struct ConsentRequest<'a> {
    spec: &'a ModelSpec,
    folder: PathBuf,
}

/// Your explicit agreement to download one model. Created only by
/// [`ConsentRequest::accept`]; consumed by one download.
#[derive(Debug)]
pub struct Consent<'a> {
    spec: &'a ModelSpec,
    folder: PathBuf,
}

impl<'a> Consent<'a> {
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// The model this consent covers.
    pub fn spec(&self) -> &'a ModelSpec {
        self.spec
    }
}

/// One labeled value in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentField {
    pub label: &'static str,
    pub value: String,
}

/// Everything the consent dialog shows, in one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsentDialog {
    pub title: &'static str,
    /// Explanation paragraphs, in order.
    pub paragraphs: Vec<&'static str>,
    /// Model name, author, exact size, SHA-256, source URL, license, and
    /// destination folder.
    pub fields: Vec<ConsentField>,
    pub attribution_heading: &'static str,
    /// Required attribution text (design Section 6.2), shown verbatim.
    pub attribution: &'static str,
    /// How to add the file without network access.
    pub offline_hint: &'static str,
    pub accept_label: String,
    pub decline_label: &'static str,
    pub add_file_label: &'static str,
}

/// Decimal megabytes with one decimal place (`73.9 MB`).
fn megabytes(bytes: u64) -> String {
    let tenths = (u128::from(bytes) + 50_000) / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

impl<'a> ConsentRequest<'a> {
    /// A request to download `spec` into `folder` (TRIMASEL's model folder).
    pub fn new(spec: &'a ModelSpec, folder: impl AsRef<Path>) -> Self {
        Self {
            spec,
            folder: folder.as_ref().to_path_buf(),
        }
    }

    pub fn spec(&self) -> &'a ModelSpec {
        self.spec
    }

    /// Dialog contents in `lang`.
    pub fn dialog(&self, lang: Lang) -> ConsentDialog {
        let s = self.spec;
        let size = group_thousands(s.size);
        let mb = megabytes(s.size);
        let folder = self.folder.display().to_string();
        let license = format!("{}\n{}", s.license(lang), s.license_url(lang));
        match lang {
            Lang::En => ConsentDialog {
                title: "Download the Zenz model?",
                paragraphs: vec![
                    "Zenz looks at the words around what you type to choose better kanji. \
                     It is optional: Japanese input works without it.",
                    "If you choose Download, your PC requests this one file from Hugging Face. \
                     Nothing you type is sent.",
                    "TRIMASEL uses the file only if its size and SHA-256 match the values below. \
                     If they do not match, or if you cancel, the partly downloaded file is deleted.",
                ],
                fields: vec![
                    ConsentField {
                        label: "Model",
                        value: s.name_en.to_owned(),
                    },
                    ConsentField {
                        label: "Author",
                        value: s.author.to_owned(),
                    },
                    ConsentField {
                        label: "Download size",
                        value: format!("{size} bytes ({mb})"),
                    },
                    ConsentField {
                        label: "SHA-256",
                        value: s.sha256.to_owned(),
                    },
                    ConsentField {
                        label: "Source",
                        value: s.download_url.to_owned(),
                    },
                    ConsentField {
                        label: "License",
                        value: license,
                    },
                    ConsentField {
                        label: "Saved in",
                        value: folder,
                    },
                ],
                attribution_heading: "Attribution and license",
                attribution: s.attribution_en,
                offline_hint: "No internet on your PC? Download the file on another device, \
                               check its SHA-256, copy it to your PC, and choose Add from file.",
                accept_label: format!("Download ({mb})"),
                decline_label: "Not now",
                add_file_label: "Add from file…",
            },
            Lang::Ja => ConsentDialog {
                title: "Zenzモデルをダウンロードしますか？",
                paragraphs: vec![
                    "Zenzは、入力中の語の前後にある文章から、より適した漢字を選ぶ機能です。\
                     使うかどうかは任意で、Zenzがなくても日本語入力はそのまま使えます。",
                    "「ダウンロード」を選ぶと、お使いのPCがHugging Faceからこのファイルを1つ取得します。\
                     入力した文章は送信しません。",
                    "ファイルのサイズとSHA-256が下の値と一致したときだけ使います。\
                     一致しないときや途中で取り消したときは、途中まで取得したファイルを削除します。",
                ],
                fields: vec![
                    ConsentField {
                        label: "モデル",
                        value: s.name_ja.to_owned(),
                    },
                    ConsentField {
                        label: "作者",
                        value: s.author.to_owned(),
                    },
                    ConsentField {
                        label: "ダウンロードサイズ",
                        value: format!("{size}バイト（{mb}）"),
                    },
                    ConsentField {
                        label: "SHA-256",
                        value: s.sha256.to_owned(),
                    },
                    ConsentField {
                        label: "入手元",
                        value: s.download_url.to_owned(),
                    },
                    ConsentField {
                        label: "ライセンス",
                        value: license,
                    },
                    ConsentField {
                        label: "保存先",
                        value: folder,
                    },
                ],
                attribution_heading: "帰属表示とライセンス",
                attribution: s.attribution_ja,
                offline_hint: "お使いのPCがインターネットにつながらない場合は、別の端末でファイルをダウンロードして\
                               SHA-256を確認し、お使いのPCにコピーしてから「ファイルから追加」を選びます。",
                accept_label: format!("ダウンロード（{mb}）"),
                decline_label: "今はしない",
                add_file_label: "ファイルから追加…",
            },
        }
    }

    /// Records your choice of the dialog's accept button. Call this only
    /// from that button's handler.
    pub fn accept(self) -> Consent<'a> {
        Consent {
            spec: self.spec,
            folder: self.folder,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ZENZ_V3_2_SMALL;

    #[test]
    fn dialog_shows_everything_d2_requires_before_download() {
        let req = ConsentRequest::new(&ZENZ_V3_2_SMALL, "C:/Users/u/AppData/Local/trimasel/models");
        for lang in [Lang::En, Lang::Ja] {
            let d = req.dialog(lang);
            let all: String = d
                .fields
                .iter()
                .map(|f| format!("{}: {}\n", f.label, f.value))
                .collect();
            assert!(all.contains(ZENZ_V3_2_SMALL.name(lang)), "{lang:?}");
            assert!(all.contains("73,871,936"), "{lang:?}: exact byte size");
            assert!(all.contains(ZENZ_V3_2_SMALL.sha256), "{lang:?}");
            assert!(all.contains(ZENZ_V3_2_SMALL.download_url), "{lang:?}");
            assert!(all.contains(ZENZ_V3_2_SMALL.license(lang)), "{lang:?}");
            assert!(all.contains(ZENZ_V3_2_SMALL.license_url(lang)), "{lang:?}");
            assert!(all.contains("trimasel/models"), "{lang:?}");
            assert_eq!(d.attribution, ZENZ_V3_2_SMALL.attribution(lang));
            assert!(d.accept_label.contains("73.9 MB"), "{lang:?}");
        }
    }

    #[test]
    fn accept_turns_the_request_into_consent_for_the_same_model() {
        let consent = ConsentRequest::new(&ZENZ_V3_2_SMALL, "models").accept();
        assert_eq!(consent.spec().id, "zenz-v3.2-small");
    }

    #[test]
    fn megabytes_rounds_to_one_decimal() {
        assert_eq!(megabytes(u64::MAX), "18446744073709.6 MB");
        assert_eq!(megabytes(73_871_936), "73.9 MB");
        assert_eq!(megabytes(49_999), "0.0 MB");
        assert_eq!(megabytes(50_000), "0.1 MB");
        assert_eq!(megabytes(1_000_000), "1.0 MB");
    }
}
