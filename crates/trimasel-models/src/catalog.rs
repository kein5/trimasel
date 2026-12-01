//! Pinned optional models (design Sections 5.3, 6.1, and 6.2).
//!
//! Every model TRIMASEL can download is pinned by source revision, file
//! name, byte size, and SHA-256. Change an entry only after repeating the
//! license check of design Section 6.1 for the new revision.

/// Display language of user-facing text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ja,
}

/// One downloadable model file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    /// Stable identifier (`zenz-v3.2-small`).
    pub id: &'static str,
    /// Name shown in English text.
    pub name_en: &'static str,
    /// Name shown in Japanese text.
    pub name_ja: &'static str,
    /// Model author as named on the source page.
    pub author: &'static str,
    /// Page of the model on the source site.
    pub page_url: &'static str,
    /// Pinned source revision.
    pub revision: &'static str,
    /// Download URL pinned to `revision`.
    pub download_url: &'static str,
    /// File name at the source.
    pub upstream_file_name: &'static str,
    /// File name in TRIMASEL's model folder. Mozkey's scorer looks for this
    /// name (`zenz_scorer/main.cc`, `models\zenz-v3.2-small-Q5_K_M.gguf`).
    pub local_file_name: &'static str,
    /// Companion attribution file next to the model (design Section 6.2,
    /// place 3).
    pub attribution_file_name: &'static str,
    /// Exact size in bytes.
    pub size: u64,
    /// SHA-256 of the file, lowercase hex.
    pub sha256: &'static str,
    /// License name in English text.
    pub license_en: &'static str,
    /// License name in Japanese text.
    pub license_ja: &'static str,
    /// License text for English readers.
    pub license_url_en: &'static str,
    /// License text for Japanese readers.
    pub license_url_ja: &'static str,
    /// Required attribution, English (design Section 6.2).
    pub attribution_en: &'static str,
    /// Required attribution, Japanese (design Section 6.2).
    pub attribution_ja: &'static str,
}

impl ModelSpec {
    pub fn name(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.name_en,
            Lang::Ja => self.name_ja,
        }
    }

    pub fn license(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.license_en,
            Lang::Ja => self.license_ja,
        }
    }

    pub fn license_url(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.license_url_en,
            Lang::Ja => self.license_url_ja,
        }
    }

    pub fn attribution(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.attribution_en,
            Lang::Ja => self.attribution_ja,
        }
    }

    /// Contents of the companion attribution file: the English text, then
    /// the Japanese text.
    pub fn attribution_file_text(&self) -> String {
        format!(
            "{}\n\n----------------------------------------------------------------------\n\n{}\n",
            self.attribution_en, self.attribution_ja
        )
    }
}

const ZENZ_ATTRIBUTION_EN: &str = r#"Zenz v3.2 small (GGUF, Q5_K_M) - optional download, not included in TRIMASEL
Author: Miwa-Keita (Hugging Face)
Source: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        revision ef3e66e3665fe6a19598e6578e9b88a994b647fd, file ggml-model-Q5_K_M.gguf
        73,871,936 bytes, SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
License: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)
         https://creativecommons.org/licenses/by-sa/4.0/legalcode
Based on: ku-nlp/gpt2-small-japanese-char (CC BY-SA 4.0)
          https://huggingface.co/ku-nlp/gpt2-small-japanese-char
Modifications: none. TRIMASEL downloads the file as published and only checks its SHA-256.
The model is provided "as is", without warranties (see Section 5 of the license).
TRIMASEL's MIT License does not apply to this model."#;

const ZENZ_ATTRIBUTION_JA: &str = r#"Zenz v3.2 small（GGUF、Q5_K_M）— 任意でダウンロードするモデル（TRIMASELには含まれません）
作者: Miwa-Keita（Hugging Face）
入手元: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        リビジョン ef3e66e3665fe6a19598e6578e9b88a994b647fd、ファイル ggml-model-Q5_K_M.gguf
        73,871,936バイト、SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
ライセンス: クリエイティブ・コモンズ 表示-継承 4.0 国際（CC BY-SA 4.0）
            https://creativecommons.org/licenses/by-sa/4.0/legalcode.ja
基盤モデル: ku-nlp/gpt2-small-japanese-char（CC BY-SA 4.0）
            https://huggingface.co/ku-nlp/gpt2-small-japanese-char
改変: なし。公開されているファイルをそのままダウンロードし、SHA-256を照合するだけです。
このモデルは無保証で提供されます（ライセンス第5条）。
このモデルにはTRIMASELのMITライセンスは適用されません。"#;

/// Zenz v3.2 small, pinned to Hugging Face revision `ef3e66e` (V1 verified
/// 2026-11-29; `CC-BY-SA-4.0`; D2, D12).
pub const ZENZ_V3_2_SMALL: ModelSpec = ModelSpec {
    id: "zenz-v3.2-small",
    name_en: "Zenz v3.2 small (GGUF, Q5_K_M)",
    name_ja: "Zenz v3.2 small（GGUF、Q5_K_M）",
    author: "Miwa-Keita (Hugging Face)",
    page_url: "https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf",
    revision: "ef3e66e3665fe6a19598e6578e9b88a994b647fd",
    download_url: "https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf",
    upstream_file_name: "ggml-model-Q5_K_M.gguf",
    local_file_name: "zenz-v3.2-small-Q5_K_M.gguf",
    attribution_file_name: "zenz-v3.2-small-gguf.ATTRIBUTION.txt",
    size: 73_871_936,
    sha256: "29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673",
    license_en: "Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)",
    license_ja: "クリエイティブ・コモンズ 表示-継承 4.0 国際（CC BY-SA 4.0）",
    license_url_en: "https://creativecommons.org/licenses/by-sa/4.0/legalcode",
    license_url_ja: "https://creativecommons.org/licenses/by-sa/4.0/legalcode.ja",
    attribution_en: ZENZ_ATTRIBUTION_EN,
    attribution_ja: ZENZ_ATTRIBUTION_JA,
};

/// Every model TRIMASEL offers for download.
pub const CATALOG: &[&ModelSpec] = &[&ZENZ_V3_2_SMALL];

/// Groups digits by thousands (`73,871,936`).
pub(crate) fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zenz_entry_matches_its_attribution_text() {
        let z = &ZENZ_V3_2_SMALL;
        assert!(z.download_url.starts_with("https://huggingface.co/"));
        assert!(z.download_url.contains(z.revision));
        assert!(z.download_url.ends_with(z.upstream_file_name));
        assert!(z.download_url.starts_with(z.page_url));
        assert_eq!(z.sha256.len(), 64);
        assert!(
            z.sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        for lang in [Lang::En, Lang::Ja] {
            let text = z.attribution(lang);
            assert!(text.contains(z.revision), "{lang:?}");
            assert!(text.contains(z.sha256), "{lang:?}");
            assert!(text.contains(&group_thousands(z.size)), "{lang:?}");
            assert!(text.contains(z.upstream_file_name), "{lang:?}");
            assert!(text.contains(z.page_url), "{lang:?}");
            assert!(text.contains(z.license_url(lang)), "{lang:?}");
            assert!(text.contains(z.license(lang)), "{lang:?}");
            assert!(text.starts_with(z.name(lang)), "{lang:?}");
        }
    }

    #[test]
    fn attribution_file_carries_both_languages() {
        let text = ZENZ_V3_2_SMALL.attribution_file_text();
        assert!(text.starts_with(ZENZ_ATTRIBUTION_EN));
        assert!(text.contains(ZENZ_ATTRIBUTION_JA));
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn groups_thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_000), "1,000");
        assert_eq!(group_thousands(73_871_936), "73,871,936");
    }
}
