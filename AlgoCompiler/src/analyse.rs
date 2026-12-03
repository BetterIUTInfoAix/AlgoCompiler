//! Analyse complète d'un source pour un éditeur ou la CLI : toutes les
//! erreurs d'un coup, au lieu de s'arrêter à la première.
//!
//! - erreurs lexicales : toutes (voir [`tokenize_all`]) ; s'il y en a, on
//!   s'arrête là, car des tokens manquants feraient des erreurs de syntaxe
//!   en cascade ;
//! - erreurs de syntaxe : au plus une par routine (voir [`parse_all`]) ;
//! - erreurs sémantiques : appels avec un mauvais nombre d'arguments (`E401`),
//!   vérifiés sur les parties analysées sans erreur.

use std::collections::HashMap;

use crate::errors::{CompileError, ErrorKind, NombreArguments};
use crate::interp::FONCTIONS_CARACTERES;
use crate::lexer::tokenize_all;
use crate::parser::{Signature, SiteAppel, parse_all};

/// Fonctions intégrées et leur nombre d'arguments (comme l'interpréteur,
/// elles passent avant les routines de même nom).
const INTEGREES: &[(&str, usize)] = &[
    ("taille", 1),
    ("modulo", 2),
    ("rand", 2),
    ("redimensionner", 2),
    ("allonger", 2),
];

/// Analyse `source` et renvoie toutes ses erreurs, triées par position.
/// Une liste vide signifie que le programme est valide.
pub fn analyser(source: &str) -> Vec<CompileError> {
    let (tokens, erreurs_lexicales) = tokenize_all(source);
    if !erreurs_lexicales.is_empty() {
        return erreurs_lexicales;
    }
    let analyse = parse_all(&tokens);
    let mut erreurs = analyse.erreurs;
    erreurs.extend(verifier_nombre_arguments(
        &analyse.signatures,
        &analyse.appels,
    ));
    erreurs.sort_by_key(|e| e.span.map(|s| (s.line, s.column)));
    erreurs
}

/// `E401` pour chaque appel dont le nombre d'arguments ne correspond pas à
/// la déclaration. Les noms sont comparés sans tenir compte de la casse,
/// comme à l'exécution ; un nom inconnu n'est pas signalé ici.
pub fn verifier_nombre_arguments(
    signatures: &[Signature],
    appels: &[SiteAppel],
) -> Vec<CompileError> {
    // La première déclaration d'un nom fait foi.
    let mut routines: HashMap<String, &Signature> = HashMap::new();
    for signature in signatures {
        routines
            .entry(signature.nom.to_lowercase())
            .or_insert(signature);
    }
    appels
        .iter()
        .filter_map(|appel| {
            let cle = appel.nom.to_lowercase();
            let (genre, attendus, parametres) =
                if let Some((_, n)) = INTEGREES.iter().find(|(nom, _)| *nom == cle) {
                    ("la fonction intégrée", *n, String::new())
                } else if FONCTIONS_CARACTERES.contains(&cle.as_str()) {
                    ("la fonction intégrée", 1, String::new())
                } else {
                    let routine = routines.get(&cle)?;
                    let genre = if routine.fonction {
                        "la fonction"
                    } else {
                        "la procédure"
                    };
                    let parametres = routine
                        .params
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    (genre, routine.params.len(), parametres)
                };
            (appel.nb_arguments != attendus).then(|| {
                CompileError::new(ErrorKind::NombreArguments(Box::new(NombreArguments {
                    genre: genre.to_string(),
                    routine: appel.nom.clone(),
                    attendus,
                    fournis: appel.nb_arguments,
                    parametres,
                })))
                .with_span(appel.span)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(source: &str) -> Vec<String> {
        analyser(source)
            .iter()
            .map(|e| format!("{} {}", e.code(), e.location().unwrap_or_default()))
            .collect()
    }

    #[test]
    fn programme_valide_sans_erreur() {
        let source = "fonction carre(x : in entier) renvoie entier\ndebut\nrenvoie x * x;\nfin\nalgorithme test\ndebut\nafficher(carre(3));\nfin";
        assert!(analyser(source).is_empty(), "{:?}", analyser(source));
    }

    #[test]
    fn nombre_d_arguments_message_de_l_issue() {
        let source = "fonction mafonction(tabInt : in tableau_de entier) renvoie entier\ndebut\nrenvoie 0;\nfin\nalgorithme test\ndebut\ndeclarer x : entier <- mafonction();\nfin";
        let erreurs = analyser(source);
        assert_eq!(erreurs.len(), 1, "{erreurs:?}");
        assert_eq!(erreurs[0].code(), "E401");
        assert_eq!(erreurs[0].kind.phase(), "sémantique");
        assert_eq!(
            erreurs[0].kind.message(),
            "la fonction `mafonction` attend 1 argument : `tabInt : in tableau_de entier`"
        );
        assert_eq!(erreurs[0].location().as_deref(), Some("7:24"));
    }

    #[test]
    fn nombre_d_arguments_tous_les_cas() {
        let source = "procedure p(a : in entier, b : out string)\ndebut\nfin\nprocedure q\ndebut\nfin\np(1);\nq(1, 2);\nafficher(taille(t, 2));\nafficher(MODULO(7));\np(1, s);";
        let erreurs = analyser(source);
        let textes: Vec<String> = erreurs.iter().map(|e| e.kind.message()).collect();
        assert_eq!(
            textes,
            vec![
                "la procédure `p` attend 2 arguments (1 fourni) : `a : in entier, b : out string`",
                "la procédure `q` n'attend aucun argument (2 fournis)",
                "la fonction intégrée `taille` attend 1 argument (2 fournis)",
                "la fonction intégrée `MODULO` attend 2 arguments (1 fourni)",
            ]
        );
    }

    #[test]
    fn appel_avant_la_declaration_et_casse_ignoree() {
        let source = "algorithme test\ndebut\nafficher(Double());\nfin\nfonction double(x : in entier) renvoie entier\ndebut\nrenvoie 2 * x;\nfin";
        assert_eq!(messages(source), vec!["E401 3:10"]);
    }

    #[test]
    fn plusieurs_erreurs_de_syntaxe_une_par_routine() {
        let source = "procedure a\ndebut\nsi (x <- 1)\nafficher(1);\nfsi\nfin\nprocedure b\ndebut\nafficher(2)\nfin\nprocedure c\ndebut\nafficher(3);\nfin";
        // `a` : condition invalide ; `b` : `;` manquant ; `c` : valide.
        // Pas d'erreur en cascade (`fsi` inattendu…).
        assert_eq!(messages(source), vec!["E101 3:7", "E101 10:1"]);
    }

    #[test]
    fn erreur_hors_routine_puis_routine_valide() {
        let source = "x <- ;\nprocedure ok\ndebut\nafficher(1);\nfin";
        assert_eq!(messages(source), vec!["E101 1:6"]);
    }

    #[test]
    fn routine_sans_fin_ne_boucle_pas() {
        let source = "procedure a\ndebut\nafficher(1);\nprocedure b\ndebut\nfin";
        assert_eq!(analyser(source).len(), 1);
    }

    #[test]
    fn erreurs_lexicales_toutes_signalees() {
        let source = "afficher(1 @ 2);\nafficher(\"non fermee);\ndeclarer c : caractere <- 'ab';";
        let codes: Vec<&str> = analyser(source).iter().map(CompileError::code).collect();
        assert_eq!(codes, vec!["E001", "E003", "E005"]);
    }

    #[test]
    fn appels_d_une_routine_en_erreur_non_verifies() {
        // L'appel `f()` est dans une routine en erreur : seule l'erreur de
        // syntaxe est signalée, pas un E401 sur une analyse incomplète.
        let source = "fonction f(x : in entier) renvoie entier\ndebut\nrenvoie x;\nfin\nprocedure p\ndebut\nafficher(f());\nafficher(\nfin";
        assert_eq!(
            analyser(source)
                .iter()
                .map(CompileError::code)
                .collect::<Vec<_>>(),
            vec!["E101"]
        );
    }

    #[test]
    fn operateur_pourcent_et_integrees_du_cours() {
        // `%` est un opérateur du cours : plus d'E001.
        assert!(analyser("declarer r : entier <- 17 % 5;").is_empty());
        let source = "declarer t : tableau_de [2] entier;\nredimensionner(t, 4);\nallonger(t);";
        let erreurs = analyser(source);
        assert_eq!(erreurs.len(), 1, "{erreurs:?}");
        assert_eq!(
            erreurs[0].kind.message(),
            "la fonction intégrée `allonger` attend 2 arguments (1 fourni)"
        );
    }

    #[test]
    fn fonctions_caracteres_un_argument() {
        assert!(analyser("afficher(isdigit('a'));\nafficher(toupper('b'));").is_empty());
        let erreurs = analyser("afficher(isdigit('a', 'b'));");
        assert_eq!(erreurs.len(), 1, "{erreurs:?}");
        assert_eq!(erreurs[0].code(), "E401");
        assert!(
            erreurs[0]
                .kind
                .message()
                .contains("la fonction intégrée `isdigit`"),
            "{}",
            erreurs[0].kind.message()
        );
    }
}
