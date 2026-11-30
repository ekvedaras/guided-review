//! The one matcher behind every search box that filters a list.

/// How a query matches a text, worst first, so the derived order is the ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum MatchKind {
    /// The letters appear in order, with gaps.
    #[default]
    Fuzzy,
    /// The query is one run of the text, not at the start of a word.
    Substring,
    /// The query starts the text or one of its words or path segments.
    Prefix,
    /// The query is the whole text.
    Exact,
}

/// What a match is worth: its kind first, then, between fuzzy matches, its score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Rank {
    kind: MatchKind,
    score: i32,
}

impl Rank {
    pub const fn kind(self) -> MatchKind {
        self.kind
    }
}

/// A query a text matches or not: words separated by spaces, which a text must all match.
#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    words: Vec<Vec<char>>,
}

/// A match: its rank and, per field, the positions (in chars) of the letters that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    rank: Rank,
    highlights: Vec<Vec<usize>>,
}

impl Found {
    pub const fn rank(&self) -> Rank {
        self.rank
    }

    pub fn highlights(&self) -> &[Vec<usize>] {
        &self.highlights
    }
}

const MATCHED_LETTER: i32 = 16;
const AT_WORD_START: i32 = 8;
const NEXT_TO_THE_LAST: i32 = 8;
const PER_SKIPPED_LETTER: i32 = 3;
/// The letters before the first match cost less than gaps inside it: a name's start is rarely the point.
const MOST_LEADING_LETTERS_COST: usize = 3;

/// A field's letters, lowercased one for one so positions stay the text's own.
struct Field {
    letters: Vec<char>,
    starts_word: Vec<bool>,
}

impl Field {
    fn of(text: &str) -> Self {
        let original: Vec<char> = text.chars().collect();
        let starts_word = original
            .iter()
            .enumerate()
            .map(|(at, here)| {
                at.checked_sub(1)
                    .and_then(|before| original.get(before))
                    .is_none_or(|before| {
                        !before.is_alphanumeric() || (before.is_lowercase() && here.is_uppercase())
                    })
            })
            .collect();
        Self {
            letters: original.iter().map(|c| lowered(*c)).collect(),
            starts_word,
        }
    }

    fn starts_word_at(&self, at: usize) -> bool {
        self.starts_word.get(at) == Some(&true)
    }

    /// How one word matches, with the positions of its letters.
    fn matching(&self, word: &[char]) -> Option<(Rank, Vec<usize>)> {
        let kind_at = |kind, at: usize| {
            Some((
                Rank { kind, score: 0 },
                (at..at + word.len()).collect::<Vec<_>>(),
            ))
        };
        if self.letters == word {
            return kind_at(MatchKind::Exact, 0);
        }
        let runs: Vec<usize> = self
            .letters
            .windows(word.len())
            .enumerate()
            .filter(|(_, window)| *window == word)
            .map(|(at, _)| at)
            .collect();
        if let Some(at) = runs.iter().find(|at| self.starts_word_at(**at)) {
            return kind_at(MatchKind::Prefix, *at);
        }
        if let Some(at) = runs.first() {
            return kind_at(MatchKind::Substring, *at);
        }
        let (score, positions) = self.fuzzy(word)?;
        Some((
            Rank {
                kind: MatchKind::Fuzzy,
                score,
            },
            positions,
        ))
    }

    /// The best way to lay the word's letters over the field's in order: a letter scores for
    /// starting a word or following the last one, and every letter skipped between two costs.
    /// `None` when the letters do not appear in order.
    fn fuzzy(&self, word: &[char]) -> Option<(i32, Vec<usize>)> {
        let width = self.letters.len();
        // Per word letter and field letter: the best score of a layout ending there, and where its previous letter sits.
        let mut cells: Vec<Option<(i32, usize)>> = vec![None; word.len() * width];
        for (row, wanted) in word.iter().enumerate() {
            // The best earlier cell two or more letters back, as it is worth here, skipped letters counted.
            let mut gapped: Option<(i32, usize)> = None;
            for (at, letter) in self.letters.iter().enumerate() {
                let earlier = |col: usize| {
                    row.checked_sub(1)
                        .and_then(|above| cells.get(above * width + col))
                        .copied()
                        .flatten()
                };
                gapped = gapped.map(|(score, from)| (score - PER_SKIPPED_LETTER, from));
                if let Some((score, from)) = at
                    .checked_sub(2)
                    .and_then(earlier)
                    .map(|(score, _)| score)
                    .zip(at.checked_sub(2))
                    && gapped.is_none_or(|(best, _)| score > best)
                {
                    gapped = Some((score, from));
                }
                if letter != wanted {
                    continue;
                }
                let own = MATCHED_LETTER
                    + if self.starts_word_at(at) {
                        AT_WORD_START
                    } else {
                        0
                    };
                let cell = if row == 0 {
                    let leading = i32::try_from(at.min(MOST_LEADING_LETTERS_COST)).unwrap_or(0);
                    Some((own - leading, at))
                } else {
                    let next_to = at.checked_sub(1).and_then(|from| {
                        earlier(from).map(|(score, _)| (score + NEXT_TO_THE_LAST, from))
                    });
                    let apart = gapped.map(|(score, from)| (score - PER_SKIPPED_LETTER, from));
                    match (next_to, apart) {
                        (Some(next_to), Some(apart)) if apart.0 > next_to.0 => Some(apart),
                        (Some(next_to), _) => Some(next_to),
                        (None, apart) => apart,
                    }
                    .map(|(score, from)| (score + own, from))
                };
                if let Some(slot) = cells.get_mut(row * width + at) {
                    *slot = cell;
                }
            }
        }
        let last_row = word.len().checked_sub(1)?;
        let (mut at, (score, _)) = (0..width)
            .filter_map(|at| {
                let cell = cells.get(last_row * width + at).copied().flatten()?;
                Some((at, cell))
            })
            .reduce(|best, next| if next.1.0 > best.1.0 { next } else { best })?;
        let mut positions = vec![at];
        for row in (1..word.len()).rev() {
            let (_, from) = cells.get(row * width + at).copied().flatten()?;
            positions.push(from);
            at = from;
        }
        positions.reverse();
        Some((score, positions))
    }
}

/// The byte ranges of `text` that the chars at `marks` (sorted, as `highlights_in` gives them) cover, one
/// range per run of neighbouring chars, for drawing.
pub fn byte_runs(text: &str, marks: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (at, (start, letter)) in text.char_indices().enumerate() {
        if !marks.contains(&at) {
            continue;
        }
        let end = start + letter.len_utf8();
        let follows_a_mark = at
            .checked_sub(1)
            .is_some_and(|before| marks.contains(&before));
        match runs.last_mut() {
            Some(run) if follows_a_mark => run.end = end,
            _ => runs.push(start..end),
        }
    }
    runs
}

/// The field a word matches best, with the match.
fn best_field(fields: &[Field], word: &[char]) -> Option<(usize, (Rank, Vec<usize>))> {
    fields
        .iter()
        .enumerate()
        .filter_map(|(at, field)| Some((at, field.matching(word)?)))
        .reduce(|best, next| if next.1.0 > best.1.0 { next } else { best })
}

fn lowered(letter: char) -> char {
    letter.to_lowercase().next().unwrap_or(letter)
}

impl SearchQuery {
    pub fn new(text: &str) -> Self {
        Self {
            words: text
                .split_whitespace()
                .map(|word| word.chars().map(lowered).collect())
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// How the query matches the fields together, or `None` when a word matches none of them. Each
    /// word counts by the field it matches best; the match is as good as its worst word, so a
    /// match of a lower kind is never outranked by a word's better one.
    pub fn find<S: AsRef<str>>(&self, fields: &[S]) -> Option<Found> {
        let fields: Vec<Field> = fields
            .iter()
            .map(|field| Field::of(field.as_ref()))
            .collect();
        let mut highlights: Vec<Vec<usize>> = fields.iter().map(|_| Vec::new()).collect();
        let whole: Vec<char> = self.words.join(&' ');
        if self.words.len() > 1
            && let Some(at) = fields.iter().position(|field| field.letters == whole)
        {
            if let Some(slot) = highlights.get_mut(at) {
                *slot = (0..whole.len()).collect();
            }
            return Some(Found {
                rank: Rank {
                    kind: MatchKind::Exact,
                    score: 0,
                },
                highlights,
            });
        }
        let mut rank: Option<Rank> = None;
        for word in &self.words {
            let (at, (word_rank, positions)) = best_field(&fields, word)?;
            if let Some(slot) = highlights.get_mut(at) {
                slot.extend(positions);
                slot.sort_unstable();
                slot.dedup();
            }
            rank = Some(rank.map_or(word_rank, |so_far| Rank {
                kind: so_far.kind.min(word_rank.kind),
                score: so_far.score + word_rank.score,
            }));
        }
        Some(Found {
            rank: rank.unwrap_or_default(),
            highlights,
        })
    }

    /// Per field, the positions (in chars) of the letters the query's words match in it. Each word
    /// marks the field it matches best; a word no field matches marks nothing, so the fields of a
    /// row that a list shows in parts are marked as far as the query reaches them.
    pub fn highlights_in<S: AsRef<str>>(&self, fields: &[S]) -> Vec<Vec<usize>> {
        let fields: Vec<Field> = fields
            .iter()
            .map(|field| Field::of(field.as_ref()))
            .collect();
        let mut highlights: Vec<Vec<usize>> = fields.iter().map(|_| Vec::new()).collect();
        for word in &self.words {
            if let Some((at, (_, positions))) = best_field(&fields, word)
                && let Some(slot) = highlights.get_mut(at)
            {
                slot.extend(positions);
                slot.sort_unstable();
                slot.dedup();
            }
        }
        highlights
    }

    /// The items the query matches, best first, ties in the items' order; with an empty query all of
    /// them, in order.
    pub fn ranked<T>(&self, items: Vec<T>, fields: impl Fn(&T) -> Vec<String>) -> Vec<T> {
        self.scored(items, fields)
            .into_iter()
            .map(|(_, item)| item)
            .collect()
    }

    /// Like `ranked`, with each item's rank.
    pub fn scored<T>(&self, items: Vec<T>, fields: impl Fn(&T) -> Vec<String>) -> Vec<(Rank, T)> {
        let mut kept: Vec<(Rank, T)> = items
            .into_iter()
            .filter_map(|item| {
                let found = self.find(&fields(&item))?;
                Some((found.rank(), item))
            })
            .collect();
        kept.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
        kept
    }
}
