//! The gojuon and flick keyboards share the same kana and editing keys.

use crate::KeyKind;

pub const COLUMNS: usize = 12;
pub const ROWS: usize = 5;
pub const CELLS: usize = ROWS * COLUMNS;
pub const FLICK_COLUMNS: usize = 3;
pub const FLICK_ROWS: usize = 4;
pub const FLICK_PADS: usize = FLICK_COLUMNS * FLICK_ROWS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KanaLayout {
    #[default]
    Gojuon,
    Flick,
}

/// In vowel order, matching the rows on the gojuon face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlickDirection {
    Center,
    Left,
    Up,
    Right,
    Down,
}

impl FlickDirection {
    pub const ALL: [Self; 5] = [Self::Center, Self::Left, Self::Up, Self::Right, Self::Down];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KanaModifier {
    Voiced,
    SemiVoiced,
    Small,
}

/// A modifier selects one character, without rewriting the draft.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KanaPage {
    pub layout: KanaLayout,
    pub modifier: Option<KanaModifier>,
}

impl KanaPage {
    pub fn toggle(&mut self, modifier: KanaModifier) {
        self.modifier = (self.modifier != Some(modifier)).then_some(modifier);
    }

    pub fn flick_char(self, pad: usize, direction: FlickDirection) -> Option<char> {
        if self.layout != KanaLayout::Flick {
            return None;
        }
        // The bottom row separates the two punctuation marks from わ・を・ん.
        let row = direction as usize;
        let (column, row) = match pad {
            0..=8 => (10 - pad, row),
            9 if row == 0 => (1, 3),
            10 if row <= 2 => (1, row),
            11 if row == 0 => (1, 4),
            _ => return None,
        };
        self.letter(column, row)
    }

    pub fn has_flick_pad(self, pad: usize) -> bool {
        FlickDirection::ALL
            .into_iter()
            .any(|d| self.flick_char(pad, d).is_some())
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
            _ if self.layout == KanaLayout::Flick => None,
            _ => self.letter(column, row).map(letter),
        }
    }

    fn letter(self, column: usize, row: usize) -> Option<char> {
        use KanaModifier::*;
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
        match self.modifier {
            None => (base != ' ').then_some(base),
            Some(Voiced) => replace(
                base,
                "かきくけこさしすせそたちつてとはひふへほう",
                "がぎぐげござじずぜぞだぢづでどばびぶべぼゔ",
            ),
            Some(SemiVoiced) => replace(base, "はひふへほ", "ぱぴぷぺぽ"),
            Some(Small) => replace(base, "あいうえおつやゆよわかけ", "ぁぃぅぇぉっゃゅょゎゕゖ"),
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
            let page = KanaPage {
                modifier,
                ..Default::default()
            };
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
    fn flick_keeps_the_side_keys_and_offers_each_letter_exactly_once() {
        use KanaModifier::*;
        let layout = Layout::standard();
        for modifier in [None, Some(Voiced), Some(SemiVoiced), Some(Small)] {
            let grid = KanaPage {
                layout: KanaLayout::Gojuon,
                modifier,
            };
            let page = KanaPage {
                layout: KanaLayout::Flick,
                modifier,
            };
            let ctx = HitContext {
                kana: Some(page),
                ..Default::default()
            };
            let mut wanted = Vec::new();
            let mut seen = Vec::new();
            for (i, rect) in layout.kana.iter().enumerate() {
                if matches!(i % COLUMNS, 0 | 11) {
                    assert_eq!(page.key(i), grid.key(i));
                    assert_eq!(
                        layout.hit(rect.center(), &ctx),
                        page.key(i).map(|_| Target::KanaCell(i))
                    );
                } else if let Some(KeyKind::Char { base, .. }) = grid.key(i) {
                    wanted.push(base);
                }
            }
            for (i, rect) in layout.flick.iter().enumerate() {
                let start = seen.len();
                for d in FlickDirection::ALL {
                    if let Some(ch) = page.flick_char(i, d) {
                        seen.push(ch);
                        assert!(rect.contains(layout.flick_legend(i, d).center()));
                    }
                }
                assert_eq!(
                    layout.hit(rect.center(), &ctx),
                    (seen.len() > start).then_some(Target::FlickPad(i, None))
                );
            }
            seen.sort_unstable();
            wanted.sort_unstable();
            assert_eq!(seen, wanted);
            assert!(!page.has_flick_pad(FLICK_PADS));
            assert!(!grid.has_flick_pad(0));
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
