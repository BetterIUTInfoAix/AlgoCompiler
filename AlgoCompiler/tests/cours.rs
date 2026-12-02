//! Conformité au cours : chaque exemple de programme du cours
//! (Wiki-BetterAlgoPapier) doit être accepté, et chaque erreur volontaire
//! de la page « erreurs fréquentes » refusée.
//!
//! Les exemples sont copiés dans `tests/cours/` (voir son README pour la
//! version du cours et la façon de les mettre à jour).

use std::fs;
use std::path::Path;

use betteralgo::analyse::analyser;
use betteralgo::codegen::generate_python;
use betteralgo::lexer::tokenize;
use betteralgo::parser::parse;

fn exemples(dossier: &str) -> Vec<(String, String)> {
    let chemin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/cours")
        .join(dossier);
    let mut fichiers: Vec<_> = fs::read_dir(&chemin)
        .unwrap_or_else(|e| panic!("lecture de {chemin:?} : {e}"))
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "algo"))
        .collect();
    fichiers.sort();
    fichiers
        .into_iter()
        .map(|p| {
            let nom = p.file_name().unwrap().to_string_lossy().into_owned();
            (nom, fs::read_to_string(&p).unwrap())
        })
        .collect()
}

#[test]
fn les_exemples_du_cours_sont_acceptes() {
    let valides = exemples("valides");
    assert!(valides.len() >= 50, "corpus incomplet : {}", valides.len());
    let refus: Vec<String> = valides
        .iter()
        .filter_map(|(nom, source)| {
            let resultat = tokenize(source).and_then(|tokens| parse(&tokens));
            match resultat {
                Ok(programme) => {
                    generate_python(&programme); // ne doit pas paniquer
                    None
                }
                Err(err) => Some(format!("{nom} : {}", err.short(Some(nom)))),
            }
        })
        .collect();
    assert!(
        refus.is_empty(),
        "exemples du cours refusés :\n{}",
        refus.join("\n")
    );
}

/// L'analyse complète (toutes les erreurs, y compris `E401`) ne doit rien
/// signaler sur un programme valide du cours : c'est le garde-fou contre les
/// faux positifs que verrait l'extension VS Code.
#[test]
fn les_exemples_du_cours_passent_l_analyse_complete() {
    let refus: Vec<String> = exemples("valides")
        .into_iter()
        .filter_map(|(nom, source)| {
            let erreurs = analyser(&source);
            (!erreurs.is_empty()).then(|| {
                let details = erreurs
                    .iter()
                    .map(|e| e.short(Some(&nom)))
                    .collect::<Vec<_>>()
                    .join(" | ");
                format!("{nom} : {details}")
            })
        })
        .collect();
    assert!(
        refus.is_empty(),
        "erreurs signalées sur des exemples valides du cours :\n{}",
        refus.join("\n")
    );
}

#[test]
fn les_erreurs_volontaires_du_cours_sont_refusees() {
    for (nom, source) in exemples("invalides") {
        let resultat = tokenize(&source).and_then(|tokens| parse(&tokens));
        assert!(resultat.is_err(), "{nom} devrait être refusé");
    }
}
