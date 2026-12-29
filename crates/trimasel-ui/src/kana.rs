//! Five vowel rows, read from the あ column on the right. Both rendering
//! and laser hit testing use the same map, including the empty cells.

use crate::KeyKind;

pub const COLUMNS: usize = 12;
pub const ROWS: usize = 5;
pub const CELLS: usize = ROWS * COLUMNS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KanaModifier {
    Voiced,
    SemiVoiced,
    Small,
}

/// A modifier selects one character, without rewriting the draft.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KanaPage {
    pub modifier: Option<KanaModifier>,
}

impl KanaPage {
    pub fn toggle(&mut self, modifier: KanaModifier) {
        self.modifier = (self.modifier != Some(modifier)).then_some(modifier);
    }

    pub fn key(self, index: usize) -> Option<KeyKind> {
        use self::KanaModifier::{SemiVoiced, Small, Voiced};
        use KeyKind::*;
        let (row, column) = (index / COLUMNS, index % COLUMNS);
        let letter = |base| Char {
            base,
            shifted: base,
        };
        match column {
            0 if row == 3 && self.modifier.is_some() => None,
            0 => [
                KanaModifier(Voiced),
                KanaModifier(SemiVoiced),
                KanaModifier(Small),
                letter('ー'),
                Clear,
            ]
            .get(row)
            .copied(),
            11 => [Backspace, Left, Right, Space, Enter].get(row).copied(),
            _ => {
                let base = [
                    "わらやまはなたさかあ",
                    "をり みひにちしきい",
                    "んるゆむふぬつすくう",
                    "、れ めへねてせけえ",
                    "。ろよもほのとそこお",
                ]
                .get(row)?
                .chars()
                .nth(column - 1)?;
                let variant = match self.modifier {
                    None if base == ' ' => return None,
                    None => base,
                    Some(Voiced) => replace(
                        base,
                        "かきくけこさしすせそたちつてとはひふへほう",
                        "がぎぐげござじずぜぞだぢづでどばびぶべぼゔ",
                    )?,
                    Some(SemiVoiced) => replace(base, "はひふへほ", "ぱぴぷぺぽ")?,
                    Some(Small) => {
                        replace(base, "あいうえおつやゆよわかけ", "ぁぃぅぇぉっゃゅょゎゕゖ")?
                    }
                };
                Some(letter(variant))
            }
        }
    }
}

fn replace(base: char, plain: &str, variants: &str) -> Option<char> {
    plain
        .chars()
        .zip(variants.chars())
        .find_map(|(from, to)| (base == from).then_some(to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HitContext, Layout, Target};

    #[test]
    fn every_visible_letter_has_one_hit_cell_and_empty_cells_do_nothing() {
        use KanaModifier::*;
        let layout = Layout::standard();
        for (modifier, expected) in [
            (
                None,
                "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをんー、。",
            ),
            (Some(Voiced), "がぎぐげござじずぜぞだぢづでどばびぶべぼゔ"),
            (Some(SemiVoiced), "ぱぴぷぺぽ"),
            (Some(Small), "ぁぃぅぇぉっゃゅょゎゕゖ"),
        ] {
            let page = KanaPage { modifier };
            let ctx = HitContext {
                kana: Some(page),
                ..Default::default()
            };
            let mut letters = String::new();
            for (i, rect) in layout.kana.iter().enumerate() {
                let key = page.key(i);
                let hit = layout.hit(rect.center(), &ctx);
                assert_eq!(hit, key.map(|_| Target::KanaCell(i)));
                if let Some(KeyKind::Char { base, shifted }) = key {
                    assert_eq!(base, shifted);
                    assert!(!letters.contains(base), "duplicate {base}");
                    letters.push(base);
                }
            }
            assert_eq!(letters.chars().count(), expected.chars().count());
            assert!(expected.chars().all(|c| letters.contains(c)));
            assert_eq!(page.key(CELLS), None);
        }
    }

    #[test]
    fn variants_do_not_move_the_letters() {
        let mut page = KanaPage::default();
        let at = |page: KanaPage, index| match page.key(index) {
            Some(KeyKind::Char { base, .. }) => base,
            _ => panic!("missing character at {index}"),
        };
        assert_eq!(at(page, 10), 'あ');
        assert_eq!(at(page, 5), 'は');
        assert_eq!(at(page, 2 * COLUMNS + 7), 'つ');
        page.toggle(KanaModifier::Voiced);
        assert_eq!(at(page, 5), 'ば');
        page.toggle(KanaModifier::SemiVoiced);
        assert_eq!(at(page, 5), 'ぱ');
        page.toggle(KanaModifier::Small);
        assert_eq!(at(page, 2 * COLUMNS + 7), 'っ');
        page.toggle(KanaModifier::Small);
        assert_eq!(page, KanaPage::default());
    }
}
