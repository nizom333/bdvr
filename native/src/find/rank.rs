//! Насколько строка подходит набранному. Чистая: без GPUI, строки готовят один раз, а считают на каждую букву.

/// Приготовленная к поиску строка.
#[derive(Clone, Debug, Default)]
pub struct Haystack {
    title: String,
    words: Vec<Vec<char>>,
    /// Ключ, пояснение и прочее, чего в названии нет.
    extra: String,
}

/// Регистр и «ё» не различаются.
fn plain(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

impl Haystack {
    pub fn new(title: &str, extra: &str) -> Self {
        let title = plain(title);
        let words = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        let words = words.map(|w| w.chars().collect()).collect();
        Self { title, words, extra: plain(extra) }
    }
}

/// Набранное, разобранное на слова.
pub struct Query(Vec<(String, Vec<char>)>);

impl Query {
    pub fn new(typed: &str) -> Self {
        Self(plain(typed).split_whitespace().map(|w| (w.to_owned(), w.chars().collect())).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Чем меньше, тем ближе; `None` — не подходит. Найтись должно каждое слово.
    pub fn score(&self, hay: &Haystack) -> Option<u32> {
        self.0.iter().map(|(word, chars)| one(word, chars, hay)).sum()
    }

    /// Подходящие по близости, равные — в прежнем порядке: счёт и место.
    pub fn best<'a>(&self, hays: impl Iterator<Item = &'a Haystack>) -> Vec<(u32, usize)> {
        let mut found: Vec<(u32, usize)> = hays.enumerate().filter_map(|(at, h)| Some((self.score(h)?, at))).collect();
        found.sort_by_key(|(score, _)| *score);
        found
    }
}

fn one(word: &str, chars: &[char], hay: &Haystack) -> Option<u32> {
    if hay.words.iter().any(|w| w.starts_with(chars)) {
        Some(0)
    } else if hay.title.contains(word) {
        Some(1)
    } else if hay.extra.contains(word) {
        Some(2)
    } else {
        // В коротком слове опечатка меняет смысл, в длинном их бывает две.
        let allowed = match chars.len() {
            0..4 => return None,
            4..8 => 1,
            _ => 2,
        };
        let off = hay.words.iter().filter_map(|w| typos(chars, w, allowed)).min()?;
        Some(3 + off as u32)
    }
}

/// Сколько опечаток (замена, пропуск, лишняя, перестановка соседних) отделяет `word` от начала `target`,
/// если не больше `allowed`.
fn typos(word: &[char], target: &[char], allowed: usize) -> Option<usize> {
    if target.len() + allowed < word.len() {
        return None;
    }
    let target = &target[..target.len().min(word.len() + allowed)];
    let width = target.len() + 1;
    let mut before = vec![0; width];
    let mut last: Vec<usize> = (0..width).collect();
    let mut row = vec![0; width];
    for i in 1..=word.len() {
        row[0] = i;
        for j in 1..width {
            let swap = usize::from(word[i - 1] != target[j - 1]);
            let mut best = (last[j - 1] + swap).min(last[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && word[i - 1] == target[j - 2] && word[i - 2] == target[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row[j] = best;
        }
        std::mem::swap(&mut before, &mut last);
        std::mem::swap(&mut last, &mut row);
    }
    // Набирают начало слова: хвост цели не считается.
    last.into_iter().min().filter(|off| *off <= allowed)
}
