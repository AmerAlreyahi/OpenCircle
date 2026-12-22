//! Windows OCR in another language drops accents (B-08: en-US on Spanish,
//! French and Portuguese pages; "Såbado", "mahana", "müsica"). Its read
//! stays; each word that has a clearly likelier accented spelling gets it,
//! with the downloaded translation pair's tokenizer as the word list. No
//! second read, no download: milliseconds.
use std::collections::HashMap;

use super::lang;
use crate::features::text_reading::TextBlock;

/// Code, letters and their accented forms, letters never written (there
/// because Windows' reader didn't know the accent), common words.
type Language = (
    &'static str,
    &'static [(char, &'static str)],
    &'static str,
    &'static str,
);

/// The languages measured; the common words show a page is in one (none an
/// English word).
const LANGUAGES: [Language; 4] = [
    (
        "es",
        &[
            ('a', "á"),
            ('e', "é"),
            ('i', "í"),
            ('o', "ó"),
            ('u', "úü"),
            ('n', "ñ"),
        ],
        "åàèìòùâêîôûäëïöçãõ",
        "el la los las de que en una por con del para se su más",
    ),
    (
        "fr",
        &[
            ('a', "àâ"),
            ('e', "éèêë"),
            ('i', "îï"),
            ('o', "ô"),
            ('u', "ùûü"),
            ('c', "ç"),
        ],
        "åäáíìóòöõúüñã",
        "le la les des et est une du que dans pour sur au de avec",
    ),
    (
        "pt",
        &[
            ('a', "áàâã"),
            ('e', "éê"),
            ('i', "í"),
            ('o', "óôõ"),
            ('u', "ú"),
            ('c', "ç"),
        ],
        "åèìòùîûäëïöñü",
        "de que em uma um os com para na ao da dos à é",
    ),
    (
        "de",
        &[('a', "ä"), ('o', "ö"), ('u', "ü")],
        "åáéíóúàèìòùâêîôûñãõç",
        "der die das und ist nicht ein eine mit den von zu auf sich",
    ),
];

/// What Windows' reader writes for an accent it doesn't know: such a letter
/// may also be the plain one.
const STAND_INS: &str = "åäöü";

/// A word's score and pieces (`Unigram::split`).
pub(super) type Split<'a> = dyn Fn(&str) -> (f32, Vec<String>) + 'a;

/// Windows OCR's `lines` (read by its language `tag`) with their lost accents
/// back, if the source is "auto" and the page is clearly in another of the
/// `LANGUAGES`. `words` is that language's word list (the downloaded pair's
/// tokenizer); none = the lines as read.
pub(super) fn restore(
    mut lines: Vec<TextBlock>,
    auto: bool,
    tag: Option<&str>,
    words: impl FnOnce(&'static str) -> Option<Box<Split<'static>>>,
) -> Vec<TextBlock> {
    let Some(language) = foreign_page(&lines, auto, tag) else {
        return lines;
    };
    let Some(split) = words(language.0) else {
        return lines;
    };
    let mut known = HashMap::new();
    let mut fixed = |text: &str| -> String {
        text.split_inclusive(char::is_whitespace)
            .map(|token| {
                // an address, a path or a file name stays
                let core = token.trim_matches(|c: char| !c.is_alphanumeric());
                if core.contains(['.', '@', '/', '\\', '_']) {
                    return token.to_string();
                }
                let mut out = String::new();
                for run in token.split_inclusive(|c: char| !c.is_alphanumeric()) {
                    let word = run.trim_end_matches(|c: char| !c.is_alphanumeric());
                    let better = (known.entry(word.to_string()))
                        .or_insert_with(|| spelling(word, language, &*split));
                    out += better.as_deref().unwrap_or(word);
                    out += &run[word.len()..];
                }
                out
            })
            .collect()
    };
    for line in &mut lines {
        line.text = fixed(&line.text);
        for w in &mut line.words {
            w.0 = fixed(&w.0);
        }
    }
    lines
}

/// The language of a page to repair: clearly not Windows OCR's (`tag`), 8
/// words or more and 3 different common words of it among them (an English
/// menu, code or a product name guessed as one is not).
fn foreign_page(lines: &[TextBlock], auto: bool, tag: Option<&str>) -> Option<&'static Language> {
    let own = tag.filter(|_| auto)?.split(['-', '_']).next()?;
    let page = lang::guess(lines.iter().map(|l| l.text.as_str()))?;
    let language = LANGUAGES.iter().find(|l| l.0 == page)?;
    let words: Vec<String> = (lines.iter().flat_map(|l| l.text.split_whitespace()))
        .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    let shown = (language.3.split(' ')).filter(|c| words.iter().any(|w| w == c));
    let foreign = !page.eq_ignore_ascii_case(own) && words.len() >= 8;
    (foreign && shown.take(3).count() == 3).then_some(language)
}

/// `word` as `language` more likely spells it: one or two letters accented.
/// A valid accent stays; a letter the language never writes is replaced.
fn spelling(word: &str, language: &Language, split: &Split) -> Option<String> {
    let &(code, _, never, _) = language;
    // a lone "å" or "ä" on a French or Portuguese page is its "à"
    if (code == "fr" || code == "pt") && matches!(word, "å" | "ä") {
        return Some("à".into());
    }
    // (longer than any word: letters read in one run, not worth thousands of spellings)
    if !(3..=32).contains(&word.chars().count()) || !word.chars().all(char::is_alphabetic) {
        return None;
    }
    let lower = word.to_lowercase();
    // Windows also writes "q" for "ç": no French or Portuguese word has a
    // "q" without its "u"
    let cedilla = (code == "fr" || code == "pt")
        && (lower.match_indices('q')).any(|(i, _)| !lower[i + 1..].starts_with('u'));
    let odd = cedilla || lower.chars().any(|c| never.contains(c));
    let (score, pieces) = split(word);
    // a known word plus a plural "s": "recente|s", not "récentes"
    if !odd && code == "pt" && pieces.len() == 2 && pieces[1] == "s" {
        return None;
    }
    // Portuguese never accents a word ending so ("redefinir", "circulou")
    if !odd && code == "pt" && (lower.ends_with("ir") || lower.ends_with("ou")) {
        return None;
    }
    for plain_too in [false, true] {
        let mut best: Option<(f32, Vec<String>, String)> = None;
        for candidate in candidates(word, language, plain_too) {
            // never written: French "é" before a final z or r, Portuguese
            // "í" before a final "a" or "o", a Spanish "-ión" in the plural
            let never_so: &[&str] = match code {
                "es" => &["iónes", "iónés"],
                "fr" => &["éz", "ér", "éur", "éurs"],
                "pt" => &["ía", "ío", "ías", "íos"],
                _ => &[],
            };
            if never_so.iter().any(|e| candidate.ends_with(e)) {
                continue;
            }
            // a verb without its final "é" is a word too ("touches",
            // "efface", "execute")
            let gains_e = [("e", "é"), ("es", "és")]
                .iter()
                .any(|(as_read, new)| lower.ends_with(as_read) && candidate.ends_with(new));
            let verb = match code {
                "fr" => pieces.len() == 1 || (pieces.len() == 2 && word.chars().count() >= 7),
                "pt" => word.chars().count() > 5,
                _ => false,
            };
            if !odd && gains_e && verb {
                continue;
            }
            let (s, p) = split(&candidate);
            if best.as_ref().is_none_or(|b| s > b.0) {
                best = Some((s, p, candidate));
            }
        }
        let Some((s, p, candidate)) = best else {
            continue;
        };
        let gain = s - score;
        if gain <= 1.0 {
            continue;
        }
        // a word Windows read an accent in rarely lost another
        let accented = lower.chars().any(|c| lang::plain(c) != c);
        if !odd && accented && p.len() > 1 {
            return None;
        }
        // a plain word needs more: fewer pieces and a clear gain
        let fewer = p.len() < pieces.len() && (p.len() == 1 || gain >= 3.0);
        let likelier = p.len() == 1 && pieces.len() == 1 && gain > 5.0;
        return (odd || fewer || likelier).then_some(candidate);
    }
    None
}

/// The spellings of `word` with one or two letters changed: a plain letter to
/// its accented forms, a letter `language` never writes (or Spanish "ü") to
/// its plain letter's forms (`plain_too`: or to the plain letter, for
/// Windows' stand-ins), Spanish "h" between vowels to "ñ".
fn candidates(word: &str, language: &Language, plain_too: bool) -> Vec<String> {
    let &(code, forms, never, _) = language;
    let vowel = |c: char| "aeiou".contains(lang::plain(c));
    let changed = |base: &[char]| -> Vec<Vec<char>> {
        let mut out = Vec::new();
        for (i, &c) in base.iter().enumerate() {
            let low = c.to_lowercase().next().unwrap_or(c);
            let plain = lang::plain(low);
            let mut options = String::new();
            if low == plain || never.contains(low) || (code == "es" && low == 'ü') {
                options += forms.iter().find(|f| f.0 == plain).map_or("", |f| f.1);
                if plain_too && low != plain && STAND_INS.contains(low) {
                    options.push(plain);
                }
            }
            let between = i > 0 && i + 1 < base.len() && vowel(base[i - 1]) && vowel(base[i + 1]);
            let no_u = base
                .get(i + 1)
                .is_none_or(|n| !n.eq_ignore_ascii_case(&'u'));
            if (code == "fr" || code == "pt") && low == 'q' && no_u {
                options.push('ç');
            }
            if code == "es" && low == 'h' && between {
                options.push('ñ');
            }
            for new in options.chars().filter(|&n| n != low) {
                let mut spelled = base.to_vec();
                spelled[i] = match c.is_uppercase() {
                    true => new.to_uppercase().next().unwrap_or(new),
                    false => new,
                };
                out.push(spelled);
            }
        }
        out
    };
    let mut once = changed(&word.chars().collect::<Vec<_>>());
    // Windows reads a small "ñ" as "fi" too ("afio")
    if code == "es" {
        once.extend((word.match_indices("fi")).map(|(i, _)| {
            let spelled = [&word[..i], "ñ", &word[i + 2..]].concat();
            spelled.chars().collect()
        }));
    }
    // ponytail: the second change is tried on the first 300 single ones
    // (a 20-letter word has about 40)
    let twice: Vec<Vec<char>> = once.iter().take(300).flat_map(|b| changed(b)).collect();
    once.extend(twice);
    once.into_iter().map(String::from_iter).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::translate::pipeline::tests::tb;

    fn page(lines: &[&str]) -> Vec<TextBlock> {
        (lines.iter().enumerate())
            .map(|(i, t)| tb(t, [120.0, 80.0 + 28.0 * i as f32, 500.0, 18.0]))
            .collect()
    }

    /// What Windows OCR (en-US) really read on the Win10 VM from our rendered
    /// 12-14 px pages.
    fn windows() -> [(&'static str, Vec<TextBlock>); 5] {
        [
            (
                "es",
                page(&[
                    "Mercado del Såbado en la plaza",
                    "Cada såbado par la mahana los nihos acompahan a sus papis al mercado.",
                    "Alli venden jamön ibérico, limön, plåtanos y pan recién horneado",
                    "La senora Munoz prepara café y té para quien Ilega después de las dier",
                    "iTodavia no conoces la fåbrica de jabön? Estå a pocos kilåmetros.",
                    "El pr6xlmo ano habrå müsica, teatra y una exposiciön de fatografia.",
                    "También se organizan talleres de ceråmii:a para los mås pequehos.",
                    "Segün el ayuntamento, la participaciån creciö mås del vante por ciento.",
                    "Anade tu opini6n en la pågina web antes del nmércales",
                ]),
            ),
            (
                "fr",
                page(&[
                    "Le marché du samedi å cöté",
                    "Chaque étéi les éléves préparent une grande féte prés de la riviére.",
                    "On y goüte des patisseries, du café creme et des crepes å la péche.",
                    "La boulangére ouvre trés töt, méme quand il fait un froid glacial.",
                    "Voilå déjå trois années que la société protége cette forét.",
                    "Les bénévoles espérent rénover le théåtre avant l'arrivée de l'hiver.",
                    "Ca coüte moins cher de résetver en février qu'au mois d'aoüt.",
                    "Un garqon recoit un diplöme décerné par la mairie du village.",
                    "Découvrez le musée situé derriére l'église, å cöté du chåteau.",
                ]),
            ),
            (
                "de",
                page(&[
                    "Der Wochenmarkt für die Städter",
                    "Jeden Samstag verkaufen Bäcker frische arötchen und süße Törtchen.",
                    "Die Kinder spielen draußen, während die Eltern Gemüse auswählen.",
                    "Frau Müller erzählt fröhlich über ihre Reise nach Österreich.",
                    "Könnten Sie mir bitte erklären, wie man zum Hauptbahnhof gelangt?",
                    "Nächstes Jahr Wird die arücke über den Fluss vollständig erneuert.",
                    "Das Büro schließt ffüher, weil die Heizung überprüft werden muss.",
                    "Viele Gäste genießen Käse, Äpfel und heißen Kräutertee.",
                    "Die Ausstellung über Vögel eröffnet außerhalb der Öffnungszeiten.",
                ]),
            ),
            (
                "pt",
                page(&[
                    "A feira de såbado na prasa",
                    "Todos os såbados as crianqas väa å feira com os av6s pela manhä.",
                    "LS hå päo, maqäs, limöes e um café muito sabaroso å sombra-",
                    "A programagäa inclui müsica, danga e uma exposiqäo de cerämica",
                    "Vacéjå visitau a fåbrica de sabäo que fica å beira da estacäo?",
                    "Os organizadores estäo å procura de valuntårios para a pröximo més.",
                    "A cåmara anunciou abras na pante até ao inicio do veräo.",
                    "Näo se esqueqa de levar ågua, chapéu e proteqäo contra o calor.",
                    "As informa@es estäo disponiveis na recepqäo do edificia pilblico",
                ]),
            ),
            (
                "en",
                page(&[
                    "The Saturday market in the square",
                    "Every Saturday morning the children walk ta the market with their parents.",
                    "Stalls sell fresh bread, apples, lemans and strong coffee in the shade",
                    "Mrs. Baker prepares tea for anyone who arrives after ten o'clock.",
                    "Have you visited the old soap factory? It is only a few miles away",
                    "Next year there will be music, theatre and a photography exhibition.",
                    "The council announced repairs to the bridge before early summer.",
                    "According to the town hall, attendance grew by mare than 20 percent.",
                    "Leave your comments on the website before Wednesday at 5:30 pnm",
                ]),
            ),
        ]
    }

    /// A word list: the given words are one piece each (higher = commoner),
    /// "a|b" is a word of two pieces, anything else is unknown.
    fn list(words: &'static [(&str, f32)]) -> Option<Box<Split<'static>>> {
        Some(Box::new(move |w: &str| {
            let word = w.to_lowercase();
            (words.iter())
                .find(|(known, _)| known.replace('|', "") == word)
                .map_or_else(
                    || (-40.0, vec![String::new(); 3]),
                    |(known, score)| {
                        let mut pieces: Vec<String> = known.split('|').map(String::from).collect();
                        pieces[0].insert(0, '▁');
                        (*score, pieces)
                    },
                )
        }))
    }

    /// B-08: Windows' words get the accents they lost.
    #[test]
    fn b08_lost_accents_come_back() {
        const WORDS: &[(&str, f32)] = &[
            ("sábado", -9.0),
            ("mañana", -8.0),
            ("música", -9.0),
            ("versión", -9.0),
            ("version", -10.0),
            ("año", -7.0),
            ("an|o", -12.0),
        ];
        let is = |word: &str, code: &str| {
            let language = LANGUAGES.iter().find(|l| l.0 == code).unwrap();
            spelling(word, language, &*list(&[("criança", -9.0)]).unwrap())
        };
        assert_eq!(is("crianqa", "pt").as_deref(), Some("criança"));
        assert_eq!(is("crianqa", "es"), None);
        assert_eq!(is("å", "fr").as_deref(), Some("à"));
        assert_eq!(is("å", "es"), None);
        assert_eq!(
            spelling("afio", &LANGUAGES[0], &*list(&[("año", -7.0)]).unwrap()).as_deref(),
            Some("año")
        );
        let lines = page(&[
            "Cada Såbado por la mahana en el mercado,",
            "la müsica de la versiön del ano (ver www.ano.es/ano)",
        ]);
        let out = restore(lines, true, Some("en-US"), |l| {
            assert_eq!(l, "es");
            list(WORDS)
        });
        assert_eq!(out[0].text, "Cada Sábado por la mañana en el mercado,");
        assert_eq!(
            out[1].text,
            "la música de la versión del año (ver www.ano.es/ano)"
        );
    }

    /// B-08: what is right as read stays.
    #[test]
    fn b08_right_words_stay_right() {
        // [the word as read, its accented twin]: neither wins on a small gain,
        // a short word, or a known word plus an ending
        const WORDS: &[(&str, f32)] = &[
            ("esta", -6.0),
            ("está", -5.0),
            ("si", -5.0),
            ("sí", -4.0),
            ("install|e", -17.0),
            ("installé", -11.0),
            ("recente|s", -15.0),
            ("récentes", -11.0),
            ("red|e|fini|r", -32.0),
            ("re|défini|r", -26.0),
            ("efface", -20.0),
            ("effacé", -9.0),
            ("extension|es", -20.0),
            ("extensiónes", -10.0),
        ];
        let is = |word: &str, code: &str| {
            let language = LANGUAGES.iter().find(|l| l.0 == code).unwrap();
            spelling(word, language, &*list(WORDS).unwrap())
        };
        assert_eq!(is("esta", "es"), None);
        assert_eq!(is("si", "es"), None);
        assert_eq!(is("está", "es"), None);
        assert_eq!(is("installe", "fr"), None);
        assert_eq!(is("recentes", "pt"), None);
        assert_eq!(is("redefinir", "pt"), None);
        assert_eq!(is("efface", "fr"), None);
        assert_eq!(is("Extensiones", "es"), None);
        assert_eq!(is("Toyota", "es"), None);
        assert_eq!(is("B2B", "es"), None);
    }

    /// B-08: only a page clearly in another Latin language, with a word list.
    #[test]
    fn b08_only_a_page_clearly_in_another_latin_language_is_repaired() {
        let [es, fr, de, pt, en] = windows();
        for (code, lines) in [&es, &fr, &de, &pt] {
            let at = |auto, tag| foreign_page(lines, auto, tag).map(|l| l.0);
            assert_eq!(at(true, Some("en-US")), Some(*code));
            assert_eq!(at(true, Some(code)), None, "Windows' own language");
            assert_eq!(at(false, Some("en-US")), None, "source set by hand");
            assert_eq!(at(true, None), None);
        }
        for lines in [
            en.1,
            page(&[
                "Settings",
                "Display",
                "Power & battery",
                "Clipboard",
                "About",
            ]),
            page(&[
                "const el = document.querySelector('a');",
                "  return el.value;",
            ]),
            page(&["Toyota Corolla"]),
            page(&["القائمة الرئيسية", "أحدث التغييرات"]),
        ] {
            let no_read = |_| panic!("no word list wanted");
            assert_eq!(restore(lines.clone(), true, Some("en-US"), no_read), lines);
        }
        // no downloaded pair: as read
        let none = restore(es.1.clone(), true, Some("en-US"), |_| None);
        assert_eq!(none, es.1);
    }

    /// A run of letters longer than any word is left alone: no spelling of it is even scored.
    #[test]
    fn b08_a_very_long_run_of_letters_costs_nothing() {
        let scored = std::cell::Cell::new(0);
        let split = |_: &str| {
            scored.set(scored.get() + 1);
            (0.0, Vec::new())
        };
        assert_eq!(spelling(&"a".repeat(5000), &LANGUAGES[0], &split), None);
        assert_eq!(scored.get(), 0);
    }
}
