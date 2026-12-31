//! A correction can select an existing Mozc candidate, never supply commit text.
use crate::proto::mozc::commands::{Context, Output};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use trimasel_conversion::{CandidateId, CandidateList, ConversionState};
use trimasel_platform::ProcessSupervisor;

pub const SCORER: &str = "trimasel_zenz.exe";

fn prompt(reading: &str, context: Option<&Context>) -> Option<String> {
    if reading.is_empty() || reading.chars().count() > 64 {
        return None;
    }
    let safe = |c: &char| !c.is_control() && !('\u{ee00}'..='\u{ee0f}').contains(c);
    let left = context
        .and_then(|c| c.preceding_text.as_deref())
        .unwrap_or("");
    let right = context
        .and_then(|c| c.following_text.as_deref())
        .unwrap_or("");
    let mut text = String::from("\u{ee02}");
    let tail: Vec<_> = left.chars().rev().take(64).filter(safe).collect();
    text.extend(tail.into_iter().rev());
    if !right.is_empty() {
        text.push('\u{ee07}');
        text.extend(right.chars().take(64).filter(safe));
    }
    text.push('\u{ee00}');
    for c in reading.chars() {
        text.push(match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60)?,
            'ー' | 'ァ'..='ヶ' => c,
            _ => return None,
        });
    }
    text.push('\u{ee01}');
    Some(text)
}

// A single bounded request fits the anonymous pipe. No input appears in
// arguments, environment, files or diagnostics. Dropping cancels inference.
struct Scorer(Child);

impl Drop for Scorer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Scorer {
    fn start(
        supervisor: &dyn ProcessSupervisor,
        dir: &Path,
        model: &Path,
        text: &str,
    ) -> std::io::Result<Self> {
        let mut command = Command::new(dir.join(SCORER));
        command
            .arg(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = Self(supervisor.spawn_helper(command)?);
        child.0.stdin.take().unwrap().write_all(text.as_bytes())?;
        Ok(child)
    }

    fn result(&mut self) -> std::io::Result<Option<String>> {
        let Some(status) = self.0.try_wait()? else {
            return Ok(None);
        };
        let mut text = String::new();
        if status.success() {
            self.0
                .stdout
                .take()
                .unwrap()
                .take(513)
                .read_to_string(&mut text)?;
            if text.len() > 512 {
                text.clear();
            }
        }
        Ok(Some(text))
    }
}

pub(crate) struct Ranking {
    due: Instant,
    prompt: String,
    choices: Vec<(CandidateId, String)>,
    pub(crate) original_id: Option<CandidateId>,
    state: ConversionState,
    child: Option<Scorer>,
}

impl std::fmt::Debug for Ranking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ranking").finish_non_exhaustive()
    }
}

impl Ranking {
    pub fn new(
        state: &ConversionState,
        out: &Output,
        context: Option<&Context>,
        delay: Duration,
    ) -> Option<Self> {
        if state.committed.is_some() || state.async_pending || !state.consumed {
            return None;
        }
        let pos = state.preedit.focused_segment()?;
        let segments = &state.preedit.segments;
        let reading: String = segments
            .iter()
            .map(|s| s.reading.as_deref())
            .collect::<Option<_>>()?;
        let prompt = prompt(&reading, context)?;
        let prefix: String = segments[..pos].iter().map(|s| s.text.as_str()).collect();
        let suffix: String = segments[pos + 1..]
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        let words = out.all_candidate_words.as_ref()?;
        let original_id = words
            .focused_index
            .and_then(|index| words.candidates.get(index as usize))
            .filter(|word| word.value.as_deref() == Some(&segments[pos].text))
            .and_then(|word| word.id)
            .map(CandidateId);
        let choices: Vec<_> = words
            .candidates
            .iter()
            .filter_map(|word| {
                let value = word.value.as_deref().filter(|s| !s.is_empty())?;
                // A full response cannot exceed the scorer's 512-byte output.
                if prefix.len() + value.len() + suffix.len() > 512 {
                    return None;
                }
                Some((CandidateId(word.id?), format!("{prefix}{value}{suffix}")))
            })
            .collect();
        if choices.len() < 2 {
            return None;
        }
        Some(Self {
            due: Instant::now().checked_add(delay)?,
            prompt,
            choices,
            original_id,
            state: state.clone(),
            child: None,
        })
    }

    // Live conversion already waited for the debounce before requesting candidates.
    pub fn start_now(&mut self) {
        self.due = Instant::now();
    }

    pub fn delay(&self) -> Duration {
        if self.child.is_some() {
            Duration::from_millis(10)
        } else {
            self.due.saturating_duration_since(Instant::now())
        }
    }

    // None means still running. Empty or failed responses preserve the original state.
    pub fn poll(
        &mut self,
        supervisor: &dyn ProcessSupervisor,
        dir: &Path,
        model: &Path,
    ) -> Option<String> {
        if Instant::now() < self.due {
            return None;
        }
        if let Some(child) = self.child.as_mut() {
            if self.due.elapsed() >= Duration::from_secs(5) {
                return Some(String::new());
            }
            return child.result().unwrap_or_else(|_| Some(String::new()));
        }
        match Scorer::start(supervisor, dir, model, &self.prompt) {
            Ok(child) => {
                self.child = Some(child);
                self.due = Instant::now();
                None
            }
            Err(_) => Some(String::new()),
        }
    }

    pub fn resolve(self, text: &str) -> (ConversionState, Option<CandidateId>) {
        let id = self
            .choices
            .iter()
            .find(|(_, candidate)| candidate == text)
            .map(|(id, _)| *id);
        (self.state, id)
    }
}

pub(crate) fn promote(list: &mut CandidateList, id: CandidateId) {
    if let Some(index) = list.candidates.iter().position(|c| c.id == id) {
        list.candidates[..=index].rotate_right(1);
        list.focused = Some(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn three_segments() -> (ConversionState, Output) {
        use crate::proto::mozc::commands::{CandidateList, CandidateWord};
        use trimasel_conversion::{PreeditSegment, SegmentStyle};
        let mut state = ConversionState {
            consumed: true,
            ..Default::default()
        };
        for (text, reading, style) in [
            ("今日は", "きょうは", SegmentStyle::Underline),
            ("熱い", "あつい", SegmentStyle::Highlight),
            ("です", "です", SegmentStyle::Underline),
        ] {
            state.preedit.segments.push(PreeditSegment {
                text: text.into(),
                reading: Some(reading.into()),
                style,
            });
        }
        let out = Output {
            all_candidate_words: Some(CandidateList {
                candidates: [(7, "熱い"), (-2, "暑い")]
                    .into_iter()
                    .map(|(id, text)| CandidateWord {
                        id: Some(id),
                        value: Some(text.into()),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        (state, out)
    }

    #[test]
    fn original_selection_requires_the_focused_word_to_match_the_active_segment() {
        let (state, mut out) = three_segments();
        out.all_candidate_words
            .as_mut()
            .unwrap()
            .candidates
            .reverse();
        let id = |focus| {
            let mut reply = out.clone();
            reply.all_candidate_words.as_mut().unwrap().focused_index = focus;
            Ranking::new(&state, &reply, None, Duration::ZERO)
                .unwrap()
                .original_id
        };
        assert_eq!(id(Some(1)), Some(CandidateId(7)));
        assert_eq!(id(None), None);
        assert_eq!(id(Some(0)), None);
        assert_eq!(id(Some(2)), None);
    }

    #[test]
    fn output_limit_counts_the_full_utf8_sentence_without_truncating_candidates() {
        let (state, mut out) = three_segments();
        // 9 bytes for 今日は, 497 for the candidate and 6 for です.
        let exact = format!("{}ab", "暑".repeat(165));
        let sentence = format!("今日は{exact}です");
        assert_eq!(sentence.len(), 512);
        let words = out.all_candidate_words.as_mut().unwrap();
        words.candidates[1].value = Some(exact.clone());
        let mut longer = words.candidates[1].clone();
        longer.id = Some(42);
        longer.value = Some(format!("{exact}c"));
        words.candidates.push(longer);

        let rank = || Ranking::new(&state, &out, None, Duration::ZERO).unwrap();
        assert_eq!(rank().resolve(&sentence).1, Some(CandidateId(-2)));
        let (unchanged, selected) = rank().resolve(&format!("今日は{exact}cです"));
        assert_eq!(selected, None);
        assert_eq!(unchanged, state);

        // With only one eligible choice there is nothing to rank.
        out.all_candidate_words
            .as_mut()
            .unwrap()
            .candidates
            .remove(1);
        assert!(Ranking::new(&state, &out, None, Duration::ZERO).is_none());
    }

    #[test]
    fn a_correction_must_preserve_the_surrounding_segments() {
        let (state, out) = three_segments();
        let choose = |text| {
            Ranking::new(&state, &out, None, Duration::ZERO)
                .unwrap()
                .resolve(text)
                .1
        };
        assert_eq!(choose("今日は暑いです"), Some(CandidateId(-2)));
        assert_eq!(choose("暑い"), None);
        assert_eq!(choose("明日は暑いです"), None);
        assert_eq!(choose("今日は暑いよ"), None);
    }

    #[test]
    fn prompt_keeps_only_the_nearest_64_scalars_on_each_side() {
        let left = "𠮷".repeat(64);
        let right = "😀".repeat(64);
        let context = Context {
            preceding_text: Some(format!("除外{left}")),
            following_text: Some(format!("{right}除外")),
            ..Default::default()
        };
        let reading = "あ".repeat(64);
        let expected = format!(
            "\u{ee02}{left}\u{ee07}{right}\u{ee00}{}\u{ee01}",
            "ア".repeat(64)
        );
        assert_eq!(prompt(&reading, Some(&context)), Some(expected));
    }

    #[test]
    fn prompt_uses_only_kana_and_strips_reserved_context_markers() {
        let context = Context {
            preceding_text: Some("お茶が\u{ee01}\n".into()),
            following_text: Some("です".into()),
            ..Default::default()
        };
        assert_eq!(
            prompt("あつい", Some(&context)).unwrap(),
            "\u{ee02}お茶が\u{ee07}です\u{ee00}アツイ\u{ee01}"
        );
        assert!(prompt("あつi", None).is_none());
        assert!(prompt("あ\u{ee01}", None).is_none());
        assert!(prompt(&"あ".repeat(65), None).is_none());
    }
}
