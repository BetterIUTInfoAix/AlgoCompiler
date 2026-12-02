use std::env;
use std::fs;
use std::process;

use betteralgo::analyse::analyser;
use betteralgo::codegen::generate_python;
use betteralgo::errors::CompileError;
use betteralgo::lexer::tokenize;
use betteralgo::parser::parse;

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() != 2 {
        eprintln!("Usage : {} <fichier.algo>", args[0]);
        process::exit(2);
    }

    let path = &args[1];

    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(err) => {
            let error = CompileError::io(format!("impossible de lire {path:?} : {err}"));
            // Pas de contexte source disponible : on affiche la version courte.
            eprintln!("Erreur {}", error.short(Some(path)));
            process::exit(1);
        }
    };

    // Toutes les erreurs d'un coup (lexique, syntaxe, nombre d'arguments).
    let erreurs = analyser(&source);
    if !erreurs.is_empty() {
        for err in &erreurs {
            err.report(&source, Some(path));
        }
        if erreurs.len() > 1 {
            eprintln!("{} erreurs.", erreurs.len());
        }
        process::exit(1);
    }

    // Source valide : l'analyse simple ne peut plus échouer.
    let program = match tokenize(&source).and_then(|tokens| parse(&tokens)) {
        Ok(program) => program,
        Err(err) => {
            err.report(&source, Some(path));
            process::exit(1);
        }
    };

    let python_code = generate_python(&program);
    print!("{python_code}");
}
