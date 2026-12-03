//! Équivalence interpréteur / Python généré : un même programme doit
//! afficher la même chose (ou échouer dans les deux cas) qu'on clique sur
//! « Exécuter » (interpréteur) ou qu'on lance la traduction Python.
//!
//! Nécessite `python3` ; sans lui, le test est sauté (message sur stderr).

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use betteralgo::codegen::generate_python;
use betteralgo::interp::run;
use betteralgo::lexer::tokenize;
use betteralgo::parser::parse;

/// Résultat comparable : sortie si succès, `None` si échec.
fn interpreteur(source: &str, entrees: &[&str]) -> Option<String> {
    let programme = parse(&tokenize(source).ok()?).ok()?;
    let entrees: Vec<String> = entrees.iter().map(|s| s.to_string()).collect();
    run(&programme, &entrees).ok()
}

fn python(source: &str, entrees: &[&str]) -> Option<String> {
    let programme = parse(&tokenize(source).ok()?).ok()?;
    let code = generate_python(&programme);
    let mut processus = Command::new("python3")
        .args(["-I", "-c", &code])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = processus.stdin.take()?;
    for ligne in entrees {
        writeln!(stdin, "{ligne}").ok()?;
    }
    drop(stdin);
    // Une boucle infinie est arrêtée par l'interpréteur (limite de pas) ;
    // côté Python, on la coupe au bout de quelques secondes : échec des deux
    // côtés, donc pas de divergence.
    let limite = Instant::now() + Duration::from_secs(5);
    while processus.try_wait().ok()?.is_none() {
        if Instant::now() > limite {
            let _ = processus.kill();
            let _ = processus.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let sortie = processus.wait_with_output().ok()?;
    sortie
        .status
        .success()
        .then(|| String::from_utf8_lossy(&sortie.stdout).into_owned())
}

fn python_disponible() -> bool {
    let ok = Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|s| s.status.success());
    if !ok {
        eprintln!("python3 absent : test d'équivalence sauté");
    }
    ok
}

/// Compare interpréteur et Python ; renvoie un message si ils divergent.
fn divergence(nom: &str, source: &str, entrees: &[&str]) -> Option<String> {
    let (i, p) = (interpreteur(source, entrees), python(source, entrees));
    (i != p).then(|| format!("{nom} : interpréteur {i:?} ≠ Python {p:?}"))
}

/// Cas trouvés en revue : chacun divergeait avant correction.
const CAS: &[(&str, &str, &[&str])] = &[
    (
        "booleen affiche",
        "declarer b : booleen <- vrai;\nafficher(b);\nafficher(1 < 2);\nafficher(non b);",
        &[],
    ),
    (
        "variable sans valeur",
        "declarer x : entier;\ndeclarer r : reel;\ndeclarer s : string;\nafficher(x);\nafficher(r);\nafficher(s);",
        &[],
    ),
    (
        "modulo negatif",
        "afficher(modulo(-7, 3));\nafficher(modulo(7, -3));\nafficher(-7 % 3);",
        &[],
    ),
    (
        "division",
        "afficher(7 / 2);\nafficher(4 / 2);\nafficher(-7 / 2);\nafficher(7.0 / 2);",
        &[],
    ),
    (
        "milieu",
        "declarer t : tableau_de [4] entier;\ndeclarer n : entier <- 4;\nt[2] <- 7;\nafficher(t[n / 2]);",
        &[],
    ),
    ("division par zero", "afficher(1 / 0);", &[]),
    (
        "repeter continue",
        "declarer i : entier <- 0;\nrepeter\ni <- i + 1;\nsi (i >= 3) continue;\nafficher(i);\njusqua (i >= 3)\nafficher(\"fin\");",
        &[],
    ),
    (
        "repeter tant_que",
        "declarer i : entier <- 0;\nrepeter\ni <- i + 1;\ntant_que (i < 3)\nafficher(i);",
        &[],
    ),
    (
        "fonction out",
        "fonction f(x : in entier, r : out entier) renvoie entier\ndebut\nr <- 5;\nrenvoie x + 1;\nfin\ndeclarer a : entier;\ndeclarer b : entier <- f(1, a);\nafficher(a);\nafficher(b);\nafficher(f(10, a) * 2);",
        &[],
    ),
    (
        "fonction in_out condition",
        "fonction inc(c : in_out entier) renvoie booleen\ndebut\nc <- c + 1;\nrenvoie c < 3;\nfin\ndeclarer n : entier <- 0;\ntant_que (inc(n)) faire\nafficher(n);\nffaire\nafficher(n);",
        &[],
    ),
    (
        "saisir booleen",
        "declarer b : booleen;\nsaisir(b);\nsi (b) afficher(\"oui\");\nsinon afficher(\"non\");\nfsi",
        &["faux"],
    ),
    (
        "saisir booleen invalide",
        "declarer b : booleen;\nsaisir(b);",
        &["peut-etre"],
    ),
    (
        "saisir caractere invalide",
        "declarer c : caractere;\nsaisir(c);",
        &["ab"],
    ),
    (
        "redimensionner allonger",
        "declarer t : tableau_de [2] entier;\nt[0] <- 4;\nredimensionner(t, 3);\nafficher(taille(t));\nallonger(t, 2);\nafficher(taille(t));\nafficher(t[0] + t[4]);\nredimensionner(t, 1);\nafficher(taille(t));",
        &[],
    ),
    (
        "choix et sortie",
        "declarer j : entier <- 2;\nchoix_sur (j)\ncas 1 : afficher(\"un\");\ncas 2 : afficher(\"deux\");\nautre : afficher(\"x\");\nfchoix\ndeclarer i : entier <- 0;\nboucle\ni <- i + 1;\nsi (i vaut 3) sortie;\nfboucle\nafficher(i);",
        &[],
    ),
    (
        // Toutes les fonctions caractères, sur des cas limites : accent,
        // `ß` (majuscule sur deux caractères), exposant `²`, ponctuation,
        // espace, `\` et `"` (échappements des aides Python).
        "fonctions caracteres",
        "declarer s : string <- \"aZ9é²ß! _\\\\\\\"\";\ndeclarer i : entier;\ndeclarer c : caractere;\npour (i variant_de 0 a taille(s) - 1) faire\nc <- s[i];\nafficher(rang(c));\nafficher(succ(c));\nafficher(pred(c));\nafficher(toupper(c));\nafficher(tolower(c));\nafficher(isdigit(c));\nafficher(isalpha(c));\nafficher(isalnum(c));\nafficher(isspace(c));\nafficher(ispunct(c));\nafficher(isupper(c));\nafficher(islower(c));\nffaire",
        &[],
    ),
    (
        "fonction caractere saisie",
        "declarer c : caractere;\nsaisir(c);\nsi (isdigit(c)) afficher(\"chiffre\"); sinon afficher(toupper(c)); fsi",
        &["q"],
    ),
];

#[test]
fn interpreteur_et_python_affichent_la_meme_chose() {
    if !python_disponible() {
        return;
    }
    let ecarts: Vec<String> = CAS
        .iter()
        .filter_map(|(nom, source, entrees)| divergence(nom, source, entrees))
        .collect();
    assert!(ecarts.is_empty(), "\n{}", ecarts.join("\n"));
}

/// Vrai si l'interpréteur refuse le source pour une variable non déclarée.
fn non_declaree(source: &str) -> bool {
    let Ok(programme) = tokenize(source).and_then(|t| parse(&t)) else {
        return false;
    };
    run(&programme, &[]).is_err_and(|e| e.message.starts_with("variable inconnue"))
}

#[test]
fn exemples_du_cours_identiques_en_python() {
    if !python_disponible() {
        return;
    }
    let dossier = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cours/valides");
    let mut ecarts = Vec::new();
    let mut compares = 0;
    for fichier in fs::read_dir(dossier).unwrap() {
        let chemin = fichier.unwrap().path();
        let source = fs::read_to_string(&chemin).unwrap();
        // Saisies clavier et hasard : pas de sortie déterministe à comparer.
        if source.contains("saisir") || source.contains("rand") {
            continue;
        }
        let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
        // Fragments du cours sans `declarer` : l'interpréteur refuse (à raison)
        // une variable non déclarée, Python ne vérifie pas les déclarations.
        if non_declaree(&source) {
            continue;
        }
        compares += 1;
        ecarts.extend(divergence(&nom, &source, &[]));
    }
    assert!(compares >= 20, "trop peu d'exemples comparés : {compares}");
    assert!(ecarts.is_empty(), "\n{}", ecarts.join("\n"));
}
