use super::*;

const EN: Languages = Languages { english: true, french: false };
const FR: Languages = Languages { english: false, french: true };
const BOTH: Languages = Languages { english: true, french: true };

fn wrong(text: &str, languages: Languages) -> Vec<String> {
    check(text, languages, &HashSet::new()).into_iter().map(|f| f.word).collect()
}

fn read(text: &str) -> Vec<String> {
    prose::words(text).iter().map(|w| spelled(w)).collect()
}

#[test]
fn finds_misspelled_words() {
    assert_eq!(wrong("The resluts are good, and the colour of the color is fine.", EN), ["resluts"]);
    assert_eq!(wrong("We don't analyse or analyze ``quoted'' words, don’t we? It's the model's.", EN), Vec::<String>::new());
    assert_eq!(wrong("Les réseaux de neurones aprennent l'équation. Aujourd’hui, c'est peut-être l’idée qu'il faut.", FR), ["aprennent"]);
    assert_eq!(wrong("A-t-il choisi un arc-en-ciel ? Dit-elle vrai ? Où çà, à l'œil nu ?", FR), Vec::<String>::new());
    // Both at once: only what neither language has.
    assert_eq!(wrong("The network, le réseau, teh réseua", BOTH), ["teh", "réseua"]);
    assert!(wrong("le réseau", EN).contains(&"réseau".to_string()));
}

#[test]
fn places_are_those_of_the_source() {
    let text = "Été \\emph{réslutat} et l'\\'equatoin";
    let found = check(text, FR, &HashSet::new());
    let places: Vec<&str> = found.iter().map(|f| &text[f.range.clone()]).collect();
    assert_eq!(places, ["réslutat", "\\'equatoin"]);
    assert_eq!(found[1].word, "équatoin");
}

#[test]
fn only_the_wrong_part_is_pointed_out() {
    assert_eq!(wrong("a well-knwon result", EN), ["knwon"]);
    assert_eq!(wrong("Vaswanix's model", EN), ["Vaswanix"]);
    assert_eq!(wrong("d'Zorglub", FR), ["Zorglub"]);
}

#[test]
fn acronyms_and_numbers_are_left_alone() {
    assert_eq!(wrong("NLP, PhD, LaTeX, GPT4, 3D, 2nd, x", EN), Vec::<String>::new());
    assert_eq!(wrong("L'ADN et l'IA", FR), Vec::<String>::new());
}

#[test]
fn latex_that_isnt_prose_is_left_out() {
    assert_eq!(read("One \\label{sec:intro}\\cite[see][p.~3]{vaswani2017} two % comment\nthree"), ["One", "two", "three"]);
    assert_eq!(read("a $x + yy$ b \\(zz\\) c \\[ ww \\] d $$ vv $$ e 5\\% f \\$ g"), ["a", "b", "c", "d", "e", "f", "g"]);
    assert_eq!(read("\\begin{align*} foo \\end{align*} one \\begin{verbatim} $ bar \\end{verbatim} two"), ["one", "two"]);
    assert_eq!(read("\\begin{tabular}{lrc} one & two \\\\[2pt] three \\end{tabular}"), ["one", "two", "three"]);
    assert_eq!(read("\\includegraphics[width=\\linewidth]{fig} \\caption[Short]{Long \\textbf{bold}}"), ["Short", "Long", "bold"]);
    assert_eq!(read("\\href{http://a.b}{link} \\textcolor{red}{word} \\verb|code x| \\lstinline{more code} end"), ["link", "word", "end"]);
    assert_eq!(read("\\autocites{aa}{bb} \\cref{cc} \\gls{dd} \\SI{3}{\\metre} \\item[Term] text"), ["Term", "text"]);
    assert_eq!(read("see https://spine.app/some/page, me@example.com and main.tex or snake_case ok. Next"), ["see", "and", "or", "ok", "Next"]);
}

#[test]
fn accents_written_as_commands_are_letters() {
    assert_eq!(read("\\'etude \\'{e}tude {\\'e}tude \\^ile \\c{c}a gar\\c con c\\oe ur na\\\"{\\i}f"), ["étude", "étude", "étude", "île", "ça", "garçon", "cœur", "naïf"]);
    // Decomposed accents, as macOS writes some, and hyphenation hints.
    assert_eq!(read("e\u{301}tude ana\\-lysis"), ["étude", "analysis"]);
    assert_eq!(read("em--dash rock-solid 'quoted' users'"), ["em", "dash", "rock-solid", "quoted", "users"]);
}

#[test]
fn a_main_file_gives_its_title_and_body() {
    let text = "\\documentclass{report}\n\\usepackage{foo}\n\\definecolor{zz}{RGB}{1,2,3}\n\\title{My \\emph{Title}}\n\\begin{document}\nBody\n\\end{document}\nafter";
    assert_eq!(read(text), ["My", "Title", "Body"]);
}

#[test]
fn unfinished_latex_doesnt_panic() {
    for s in ["\\", "$", "\\begin{", "{{{", "\\cite[", "é\\", "\\begin", "\\verb", "\\verb|é", "\\'", "\\c", "{\\'", "\\begin{align}", "a'", "é-", "\\title{\\begin{document}", "\\(é", "$é\\", "\\lstinline[", "x@", "\\cite{\\é", "\\\\é"] {
        read(s);
        for (i, _) in s.char_indices() {
            read(&s[..i]);
            read(&s[i..]);
        }
    }
    // What is still being typed only hides itself, not the rest of the file.
    assert!(read("a $x is open\n\nstill here").contains(&"here".to_string()));
    assert!(read("a \\cite[open\n\nstill here").contains(&"here".to_string()));
}

#[test]
fn project_words_are_accepted_in_any_case() {
    let words: HashSet<String> = ["vaswani".to_string(), "tokeniseur".to_string()].into();
    let found = check("Vaswani's tokeniseur, Tokeniseur and zzgrub", EN, &words);
    let list: Vec<(&str, bool)> = found.iter().map(|f| (f.word.as_str(), f.added)).collect();
    assert_eq!(list, [("Vaswani", true), ("tokeniseur", true), ("Tokeniseur", true), ("zzgrub", false)]);
    assert_eq!(check("l'Vaswani", FR, &words)[0].word, "Vaswani");
}

#[test]
fn corrections_come_with_the_right_word() {
    assert!(suggest("resluts", EN).contains(&"results".to_string()), "{:?}", suggest("resluts", EN));
    assert!(suggest("aprennent", FR).contains(&"apprennent".to_string()), "{:?}", suggest("aprennent", FR));
    assert!(suggest("teh", BOTH).len() <= 5);
    // The French word, not an English one further away.
    assert_eq!(suggest("aprennent", BOTH)[0], "apprennent");
    assert_eq!(suggest("resluts", BOTH)[0], "results");
    assert_eq!(suggest("resluts", EN)[0], "results");
    assert_eq!((distance("été", "ete"), distance("abc", "ab"), distance("", "ab")), (2, 1, 2));
}

#[test]
fn languages_of_a_document() {
    let of = Languages::of_document;
    assert_eq!(of("\\documentclass{article}\n\\usepackage{amsmath}"), EN);
    assert_eq!(of("\\usepackage[french]{babel}"), FR);
    assert_eq!(of("\\usepackage[english,french]{babel}"), BOTH);
    assert_eq!(of("\\documentclass[french,11pt]{report}\n\\usepackage{babel}"), FR);
    assert_eq!(of("\\setdefaultlanguage{french}\n\\setotherlanguages{english}"), BOTH);
    assert_eq!(of("% \\usepackage[french]{babel}\n\\begin{document}\\usepackage[french]{babel}"), EN);
    assert_eq!(SpellCheck::Auto.languages(FR), Some(FR));
    assert_eq!(SpellCheck::Both.languages(EN), Some(BOTH));
    assert_eq!(SpellCheck::Off.languages(EN), None);
}

#[test]
fn project_words_are_saved_and_edited() {
    let dir = tempfile::tempdir().unwrap();
    let none = ProjectWords::load(dir.path()).unwrap();
    assert!(none.list().is_empty());
    let one = none.edited(&WordEdit::Add(" Vaswani ".into())).unwrap();
    assert!(one.edited(&WordEdit::Add("vaswani".into())).is_none(), "already there");
    let two = one.edited(&WordEdit::Add("aujourd’huix".into())).unwrap();
    two.save(dir.path()).unwrap();
    let read = ProjectWords::load(dir.path()).unwrap();
    assert_eq!(read.list(), ["aujourd'huix", "Vaswani"]);
    let left = read.edited(&WordEdit::Remove("VASWANI".into())).unwrap();
    assert_eq!(left.list(), ["aujourd'huix"]);
    assert!(left.edited(&WordEdit::Remove("Vaswani".into())).is_none());
    std::fs::write(ProjectWords::path(dir.path()), "not json").unwrap();
    assert!(ProjectWords::load(dir.path()).is_err());
}

/// Words added on two computers are all there after a pull.
#[test]
fn project_words_merge() {
    let file = |words: &[&str]| {
        let dir = tempfile::tempdir().unwrap();
        let w = words.iter().fold(ProjectWords::default(), |w, x| w.edited(&WordEdit::Add(x.to_string())).unwrap());
        w.save(dir.path()).unwrap();
        std::fs::read_to_string(ProjectWords::path(dir.path())).unwrap()
    };
    let merged = crate::json_merge::merge_text(Some(&file(&["old", "gone"])), &file(&["old", "gone", "ours"]), &file(&["old", "theirs"])).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".spine")).unwrap();
    std::fs::write(ProjectWords::path(dir.path()), merged).unwrap();
    assert_eq!(ProjectWords::load(dir.path()).unwrap().list(), ["old", "ours", "theirs"]);
}
