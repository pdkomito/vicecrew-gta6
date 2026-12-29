//! The language of every text the player sees. The texts are written in the code in English; the other languages are in
//! core/lang, one file each. The mod follows the language the game is set to.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{Arc, OnceLock};

/// The languages of the game. A new translation is a new file here: see core/lang/README.md.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    English,
    French,
    German,
    Italian,
    Spanish,
    Mexican,
    Brazilian,
    Polish,
    Russian,
    Korean,
    Japanese,
    TraditionalChinese,
    SimplifiedChinese,
}
use Lang::*;

/// The language of a thread, and the names the game gives to its own districts, places and gangs in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Locale {
    pub lang: Lang,
    pub places: HashMap<&'static str, String>,
}

thread_local! {
    static NOW: RefCell<Arc<Locale>> = RefCell::new(Arc::default());
}

/// Every thread has its own language: the game's and the painter's get it from the mod, and the tests do not disturb
/// each other.
pub fn set(locale: Arc<Locale>) {
    NOW.with(|n| *n.borrow_mut() = locale);
}
pub fn speak(lang: Lang) {
    set(Arc::new(Locale { lang, ..Default::default() }));
}
pub fn current() -> Arc<Locale> {
    NOW.with(|n| n.borrow().clone())
}
pub fn lang() -> Lang {
    NOW.with(|n| n.borrow().lang)
}

/// The text in the current language. The English one is the key, and what shows if the translation is missing.
pub fn t(english: &'static str) -> &'static str {
    lang().texts().get(english).copied().unwrap_or(english)
}

/// Marks a text kept in a constant, to be translated by `t` when it is shown.
pub const fn n(english: &'static str) -> &'static str {
    english
}

/// Puts the values in the places of the text: `{name}`.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut s = text.to_string();
    for (name, value) in values {
        s = s.replace(&format!("{{{name}}}"), &value.to_string());
    }
    s
}

/// `tf!("Ready in {hours} h", hours = 3)`: a translated text with values in it.
#[macro_export]
macro_rules! tf {
    ($text:literal $(, $name:ident = $value:expr)+ $(,)?) => {
        $crate::lang::fill($crate::lang::t($text), &[$((stringify!($name), &$value as &dyn std::fmt::Display)),+])
    };
}

/// `plural("{n} card|{n} cards", 2)`: the form the language uses with this number. Each translation has as many forms
/// as its language needs, in the order of `form`.
pub fn plural(english: &'static str, n: usize) -> String {
    let forms: Vec<&str> = t(english).split('|').collect();
    fill(forms[lang().form(n).min(forms.len() - 1)], &[("n", &n)])
}

/// The name of a district, a place or a gang, as the game shows it to this player.
pub fn place(english: &'static str) -> String {
    NOW.with(|n| n.borrow().places.get(english).cloned()).unwrap_or_else(|| english.into())
}

/// Three short texts of the game that are different in all of its languages, and the checksum of each one in the order
/// of `Lang::ALL`: they tell which language the game is in.
const TELLTALES: [(u32, [u32; 13]); 3] = [
    (0xA08A_BCF1, [
        0xC276_2327, 0x014E_3926, 0x4B4C_459C, 0x594D_7F18, 0x7926_A208, 0xE317_7F3D, 0x2EDF_BFC4,
        0xC9C2_3DE7, 0x6026_ACA5, 0x991B_54A7, 0x0ADC_07B2, 0x0BB0_4111, 0x3806_73B8,
    ]),
    (0x1AA0_06EF, [
        0xDE28_1FEB, 0x70E6_4818, 0xFBEE_39C2, 0xD30C_2260, 0x74E6_4E64, 0x40F9_B8E1, 0xB665_DC9A,
        0x34E8_5CDC, 0x8C46_963D, 0xC842_7F35, 0x20E1_F805, 0x2C0B_E80C, 0x9A78_27B1,
    ]),
    (0x5181_EBCA, [
        0x3F20_356B, 0x01F3_F477, 0x12CD_74D7, 0x8714_5F50, 0x71BC_7390, 0xF75D_F8BA, 0xC6EE_D10C,
        0x1BA2_0C5B, 0xDD32_C500, 0x9EC5_6986, 0xB010_A0EF, 0x6F57_C3EE, 0xFD38_34CE,
    ]),
];

/// The language of the game, asked by the texts it returns.
pub fn detect(game_text: impl Fn(u32) -> Option<String>) -> Option<Lang> {
    let checksum = |s: &str| s.bytes().fold(0x811C_9DC5_u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    TELLTALES.iter().find_map(|(key, all)| {
        let found = checksum(&game_text(*key)?);
        all.iter().position(|c| *c == found).map(|i| Lang::ALL[i])
    })
}

impl Lang {
    pub const ALL: [Lang; 13] =
        [English, French, German, Italian, Spanish, Mexican, Brazilian, Polish, Russian, Korean, Japanese, TraditionalChinese, SimplifiedChinese];

    pub fn code(self) -> &'static str {
        ["en", "fr", "de", "it", "es", "es-MX", "pt-BR", "pl", "ru", "ko", "ja", "zh-Hant", "zh-Hans"][self as usize]
    }

    /// The translations, one `English = translation` per line.
    fn file(self) -> &'static str {
        match self {
            Brazilian => include_str!("../lang/pt-BR.txt"),
            // The others show the English text until their file is made.
            _ => "",
        }
    }

    fn texts(self) -> &'static HashMap<&'static str, &'static str> {
        static ALL: [OnceLock<HashMap<&str, &str>>; 13] = [const { OnceLock::new() }; 13];
        ALL[self as usize].get_or_init(|| self.file().lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = ")).collect())
    }

    /// Which form of a word goes with this number.
    fn form(self, n: usize) -> usize {
        let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
        match self {
            French => (n > 1) as usize,
            Polish => if n == 1 { 0 } else if few { 1 } else { 2 },
            Russian => if n % 10 == 1 && n % 100 != 11 { 0 } else if few { 1 } else { 2 },
            Korean | Japanese | TraditionalChinese | SimplifiedChinese => 0,
            _ => (n != 1) as usize,
        }
    }

    /// The letters of the phone keyboard, in lines of ten. The Asian languages type names in Latin letters.
    pub fn keyboard(self) -> [&'static str; 5] {
        let latin = |third, fourth, accents| ["1234567890", "qwertyuiop", third, fourth, accents];
        match self {
            French => latin("asdfghjkl'", "zxcvbnm-.#", "àâçéèêîôùû"),
            German => latin("asdfghjklß", "zxcvbnm-.#", "äöüéèáàóç'"),
            Italian => latin("asdfghjkl'", "zxcvbnm-.#", "àèéìíòóùúç"),
            Spanish | Mexican => latin("asdfghjklñ", "zxcvbnm-.#", "áéíóúüçàè'"),
            Brazilian => latin("asdfghjklç", "zxcvbnm-.#", "áãâéêíóõôú"),
            Polish => latin("asdfghjkl'", "zxcvbnm-.#", "ąćęłńóśźżé"),
            Russian => ["1234567890", "йцукенгшщз", "хъфывапрол", "джэячсмить", "бюё-.#'&!+"],
            _ => latin("asdfghjkl'", "zxcvbnm-.#", "áéíóúñçäöü"),
        }
    }

    /// The words that stay in lowercase in the middle of a name, like "House of Joe".
    pub fn small_words(self) -> &'static [&'static str] {
        match self {
            French => &["de", "du", "des", "la", "le", "les", "et", "à", "au"],
            German => &["der", "die", "das", "von", "und", "im", "am"],
            Italian => &["di", "del", "della", "dei", "e", "il", "la", "a"],
            Spanish | Mexican => &["de", "del", "la", "las", "el", "los", "y", "en"],
            Brazilian => &["de", "do", "da", "dos", "das", "e", "em", "no", "na"],
            Polish => &["i", "w", "z", "na", "od", "do"],
            Russian => &["и", "в", "на", "с", "у", "от"],
            _ => &["of", "the", "and", "in", "on", "at"],
        }
    }
}

/// The capital of a letter, if it is a single one.
pub fn capital(c: char) -> char {
    let mut all = c.to_uppercase();
    match (all.next(), all.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Every text of the code that goes through `t`, `n`, `tf!` or `plural`.
    fn used_texts() -> BTreeSet<String> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = [root.join("src"), root.join("../plugin/src")].into_iter().flat_map(|d| std::fs::read_dir(d).unwrap()).map(|f| f.unwrap().path());
        let mut found = BTreeSet::new();
        for file in files.filter(|f| f.extension().is_some_and(|e| e == "rs") && !f.ends_with("lang.rs")) {
            let code = std::fs::read_to_string(&file).unwrap();
            let code = code.split("mod tests {").next().unwrap();
            for call in ["t(\"", "n(\"", "tf!(\"", "plural(\""] {
                for (at, _) in code.match_indices(call) {
                    let before = code[..at].chars().next_back().unwrap_or(' ');
                    if !before.is_alphanumeric() && before != '_' && before != '.' {
                        let text = &code[at + call.len()..];
                        found.insert(text[..text.find('"').unwrap()].to_string());
                    }
                }
            }
        }
        found
    }

    fn marks(s: &str) -> BTreeSet<&str> {
        s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect()
    }

    #[test]
    fn every_text_is_translated_in_every_language_and_none_is_left_over() {
        let used = used_texts();
        assert!(used.len() > 150, "{}", used.len());
        for lang in Lang::ALL.into_iter().filter(|l| !l.file().is_empty()) {
            let texts = lang.texts();
            let missing: Vec<_> = used.iter().filter(|u| !texts.contains_key(u.as_str())).collect();
            let extra: Vec<_> = texts.keys().filter(|k| !used.contains(**k)).collect();
            assert!(missing.is_empty() && extra.is_empty(), "{}: missing {missing:#?}, left over {extra:#?}", lang.code());
            let lines = lang.file().lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
            assert_eq!(lines, texts.len(), "{}: a repeated text or a line without \" = \"", lang.code());
            for (english, text) in texts {
                assert!(!text.trim().is_empty() && text.trim() == *text, "{}: {english}", lang.code());
                let forms = text.split('|').count();
                let wanted = if english.contains('|') { (0..200).map(|n| lang.form(n)).max().unwrap() + 1 } else { 1 };
                assert_eq!(forms, wanted, "{}: forms of {english}", lang.code());
                assert!(text.split('|').all(|f| marks(f) == marks(english)), "{}: {english} = {text}", lang.code());
            }
        }
    }

    #[test]
    fn numbers_choose_the_right_form() {
        let of = |lang: Lang| [0, 1, 2, 5, 11, 12, 21, 22].map(|n| lang.form(n));
        assert_eq!(of(English), [1, 0, 1, 1, 1, 1, 1, 1]);
        assert_eq!(of(French), [0, 0, 1, 1, 1, 1, 1, 1]);
        assert_eq!(of(Polish), [2, 0, 1, 2, 2, 2, 2, 1]);
        assert_eq!(of(Russian), [2, 0, 1, 2, 2, 2, 0, 1]);
        assert_eq!(of(Japanese), [0; 8]);
    }

    #[test]
    fn the_language_comes_from_the_games_own_texts() {
        // "Game" and "Shower" in Portuguese, as the game returns them.
        let game = |key: u32| match key {
            0xA08A_BCF1 => Some("Jogo".to_string()),
            _ => None,
        };
        assert_eq!(detect(game), Some(Brazilian));
        assert_eq!(detect(|key| (key == 0x5181_EBCA).then(|| "Shower".to_string())), Some(English));
        assert_eq!(detect(|_| Some("something a mod wrote".into())), None);
        assert_eq!(detect(|_| None), None);
    }

    #[test]
    fn a_place_uses_the_games_name_and_a_missing_text_stays_in_english() {
        speak(Brazilian);
        assert_eq!((t("no such text"), place("Downtown").as_str()), ("no such text", "Downtown"));
        set(Arc::new(Locale { lang: Brazilian, places: [("Downtown", "Centro".to_string())].into() }));
        assert_eq!((place("Downtown").as_str(), place("Capri").as_str()), ("Centro", "Capri"));
        assert_eq!(fill("{a} and {b}", &[("a", &1), ("b", &"x")]), "1 and x");
    }

    #[test]
    fn every_keyboard_has_five_lines_of_ten_different_keys() {
        for lang in Lang::ALL {
            let keys: Vec<char> = lang.keyboard().iter().flat_map(|l| l.chars()).collect();
            assert!(lang.keyboard().iter().all(|l| l.chars().count() == 10), "{lang:?}");
            assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), 50, "{lang:?}");
            assert!(keys.iter().all(|c| crate::gang::name_letter(*c) && crate::gang::name_letter(capital(*c))), "{lang:?}");
        }
        assert_eq!((capital('é'), capital('ß'), capital('ж')), ('É', 'ß', 'Ж'));
    }
}
