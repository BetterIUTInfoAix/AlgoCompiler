use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::interp::FONCTIONS_CARACTERES;
use crate::parser::{BinOp, Expr, Mode, Param, Program, SaisirCible, Statement, Type, UnOp};

/// Niveau d'indentation Python (4 espaces par niveau).
const INDENT: &str = "    ";

/// Contexte de génération : types connus et signatures des procédures.
///
/// Les noms sont stockés en minuscules (les identifiants gardent leur casse,
/// mais la recherche reste tolérante comme le reste du langage).
struct Ctx {
    /// Variable ou paramètre → son type (issu des `declarer` et en-têtes).
    types: HashMap<String, Type>,
    /// Procédure (minuscules) → modes de ses paramètres.
    procs: HashMap<String, Vec<Mode>>,
    /// Fonction (minuscules) → type rendu et modes de ses paramètres.
    fonctions: HashMap<String, (Type, Vec<Mode>)>,
    /// Compteur des variables temporaires `_rN` (appels extraits).
    temporaires: Cell<usize>,
    /// Paramètres `out` / `in_out` de la fonction en cours de génération,
    /// rendus avec la valeur à chaque `renvoie`.
    sorties_fonction: RefCell<Vec<String>>,
}

impl Ctx {
    fn key(name: &str) -> String {
        name.to_lowercase()
    }
}

/// Génère le code Python équivalent à partir de l'AST.
///
/// Les déclarations (`declarer`) sont traduites en annotations Python. Les
/// annotations informent les lecteurs et les vérificateurs de types, mais
/// Python ne les contrôle pas à l'exécution.
pub fn generate_python(program: &Program) -> String {
    let ctx = collect_ctx(program);
    let mut output = String::new();
    // Les routines sont émises en premier : le code principal peut ainsi
    // appeler une `fonction` / `procedure` définie plus loin dans le source.
    for stmt in &program.statements {
        if matches!(
            stmt,
            Statement::Fonction { .. } | Statement::Procedure { .. }
        ) {
            gen_statement(stmt, 0, &mut output, &ctx);
        }
    }
    for stmt in &program.statements {
        if !matches!(
            stmt,
            Statement::Fonction { .. } | Statement::Procedure { .. }
        ) {
            gen_statement(stmt, 0, &mut output, &ctx);
        }
    }
    let mut prelude = String::new();
    if uses_random(program) {
        prelude.push_str("import random\n");
    }
    // Fonctions d'aide, ajoutées seulement si le code les utilise (les
    // identifiants du langage ne peuvent pas commencer par `_`).
    for (nom, code) in AIDES {
        if output.contains(&format!("{nom}(")) {
            prelude.push_str(code);
        }
    }
    prelude + &output
}

/// Fonctions d'aide Python, pour reproduire la sémantique de l'interpréteur.
const AIDES: &[(&str, &str)] = &[
    (
        "_div",
        "def _div(a, b):\n    # `/` comme en maths : entier si la division de deux entiers tombe juste\n    if isinstance(a, int) and isinstance(b, int) and a % b == 0:\n        return a // b\n    return a / b\n",
    ),
    (
        "_saisir_booleen",
        "def _saisir_booleen():\n    texte = input().strip().lower()\n    if texte not in (\"vrai\", \"faux\"):\n        raise ValueError(f\"«{texte}» n'est ni `vrai` ni `faux`\")\n    return texte == \"vrai\"\n",
    ),
    // Fonctions sur les caractères dont la méthode Python diffère de
    // l'interpréteur (ASCII comme en C, casse sur un seul caractère).
    (
        "_toupper",
        "def _toupper(c):\n    # majuscule seulement si elle tient en un caractère\n    m = c.upper()\n    return m if len(m) == 1 else c\n",
    ),
    (
        "_tolower",
        "def _tolower(c):\n    # minuscule seulement si elle tient en un caractère\n    m = c.lower()\n    return m if len(m) == 1 else c\n",
    ),
    (
        "_isdigit",
        "def _isdigit(c):\n    # chiffre de 0 à 9, comme `isdigit` en C\n    return \"0\" <= c <= \"9\"\n",
    ),
    (
        "_isalnum",
        "def _isalnum(c):\n    return c.isalpha() or \"0\" <= c <= \"9\"\n",
    ),
    (
        "_isspace",
        "def _isspace(c):\n    # espace, tabulation ou fin de ligne, comme `isspace` en C\n    return c in \" \\t\\n\\r\\x0b\\x0c\"\n",
    ),
    (
        "_ispunct",
        "def _ispunct(c):\n    # ponctuation ASCII, comme `ispunct` en C\n    return c in \"!\\\"#$%&'()*+,-./:;<=>?@[\\\\]^_`{|}~\"\n",
    ),
    (
        "_saisir_caractere",
        "def _saisir_caractere():\n    texte = input()\n    if len(texte) != 1:\n        raise ValueError(f\"«{texte}» n'est pas un seul caractère\")\n    return texte\n",
    ),
];

/// Collecte les types des variables / paramètres et les signatures des procédures.
fn collect_ctx(program: &Program) -> Ctx {
    let mut ctx = Ctx {
        types: HashMap::new(),
        procs: HashMap::new(),
        fonctions: HashMap::new(),
        temporaires: Cell::new(0),
        sorties_fonction: RefCell::new(Vec::new()),
    };
    for stmt in &program.statements {
        collect_statement(stmt, &mut ctx);
    }
    ctx
}

fn collect_statement(stmt: &Statement, ctx: &mut Ctx) {
    match stmt {
        Statement::Declarer { name, ty, .. } => {
            ctx.types.insert(Ctx::key(name), ty.clone());
        }
        Statement::Constante { name, ty, .. } => {
            ctx.types.insert(Ctx::key(name), ty.clone());
        }
        Statement::Fonction {
            name,
            params,
            body,
            ret,
        } => {
            for p in params {
                ctx.types.insert(Ctx::key(&p.name), p.ty.clone());
            }
            ctx.fonctions.insert(
                Ctx::key(name),
                (ret.clone(), params.iter().map(|p| p.mode).collect()),
            );
            for s in body {
                collect_statement(s, ctx);
            }
        }
        Statement::Procedure { name, params, body } => {
            for p in params {
                ctx.types.insert(Ctx::key(&p.name), p.ty.clone());
            }
            ctx.procs
                .insert(Ctx::key(name), params.iter().map(|p| p.mode).collect());
            for s in body {
                collect_statement(s, ctx);
            }
        }
        Statement::Algorithme { body, .. } => {
            for s in body {
                collect_statement(s, ctx);
            }
        }
        Statement::Si {
            then_branch,
            else_branch,
            ..
        } => {
            for s in then_branch {
                collect_statement(s, ctx);
            }
            if let Some(else_branch) = else_branch {
                for s in else_branch {
                    collect_statement(s, ctx);
                }
            }
        }
        Statement::ChoixSur { cases, default, .. } => {
            for (_, body) in cases {
                for s in body {
                    collect_statement(s, ctx);
                }
            }
            if let Some(default) = default {
                for s in default {
                    collect_statement(s, ctx);
                }
            }
        }
        Statement::Boucle(body) => {
            for s in body {
                collect_statement(s, ctx);
            }
        }
        Statement::Repeter { body, .. } => {
            for s in body {
                collect_statement(s, ctx);
            }
        }
        Statement::Jusqua { body, .. }
        | Statement::TantQue { body, .. }
        | Statement::Pour { body, .. } => {
            for s in body {
                collect_statement(s, ctx);
            }
        }
        _ => {}
    }
}

/// Vrai si le programme utilise `rand(...)` (nécessite `import random`).
fn uses_random(program: &Program) -> bool {
    program.statements.iter().any(statement_uses_random)
}

fn statement_uses_random(stmt: &Statement) -> bool {
    match stmt {
        Statement::Afficher(e) | Statement::Renvoie(e) => expr_uses_random(e),
        Statement::Declarer { init, .. } => init.as_ref().is_some_and(expr_uses_random),
        Statement::Constante { value, .. } => expr_uses_random(value),
        Statement::Affecter { value, .. } => expr_uses_random(value),
        Statement::AffecterIndex { index, value, .. } => {
            expr_uses_random(index) || expr_uses_random(value)
        }
        Statement::Appel { args, .. } => args.iter().any(expr_uses_random),
        Statement::Si {
            condition,
            then_branch,
            else_branch,
        } => {
            expr_uses_random(condition)
                || then_branch.iter().any(statement_uses_random)
                || else_branch
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(statement_uses_random)
        }
        Statement::ChoixSur {
            expr,
            cases,
            default,
        } => {
            expr_uses_random(expr)
                || cases
                    .iter()
                    .any(|(v, b)| expr_uses_random(v) || b.iter().any(statement_uses_random))
                || default
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(statement_uses_random)
        }
        Statement::Boucle(body) => body.iter().any(statement_uses_random),
        Statement::Repeter { body, condition } => {
            expr_uses_random(condition) || body.iter().any(statement_uses_random)
        }
        Statement::Jusqua { condition, body } | Statement::TantQue { condition, body } => {
            expr_uses_random(condition) || body.iter().any(statement_uses_random)
        }
        Statement::Pour {
            start, end, body, ..
        } => {
            expr_uses_random(start)
                || expr_uses_random(end)
                || body.iter().any(statement_uses_random)
        }
        Statement::Fonction {
            params: _, body, ..
        }
        | Statement::Procedure { body, .. } => body.iter().any(statement_uses_random),
        Statement::Algorithme { body, .. } => body.iter().any(statement_uses_random),
        _ => false,
    }
}

fn expr_uses_random(expr: &Expr) -> bool {
    match expr {
        Expr::Appel { name, args } => {
            name.eq_ignore_ascii_case("rand") || args.iter().any(expr_uses_random)
        }
        Expr::Index { base, index } => expr_uses_random(base) || expr_uses_random(index),
        Expr::UnOp { expr, .. } => expr_uses_random(expr),
        Expr::BinOp { left, right, .. } => expr_uses_random(left) || expr_uses_random(right),
        _ => false,
    }
}

fn indent(level: usize, output: &mut String) {
    for _ in 0..level {
        output.push_str(INDENT);
    }
}

fn gen_block(statements: &[Statement], level: usize, output: &mut String, ctx: &Ctx) {
    if statements.is_empty() {
        indent(level, output);
        output.push_str("pass\n");
        return;
    }
    for stmt in statements {
        gen_statement(stmt, level, output, ctx);
    }
}

#[allow(clippy::too_many_lines)]
fn gen_statement(stmt: &Statement, level: usize, output: &mut String, ctx: &Ctx) {
    match stmt {
        Statement::Afficher(value) => {
            let texte = preparer(value, ctx, level, output);
            indent(level, output);
            if est_booleen(value, ctx) {
                // Affiché `vrai` / `faux`, comme l'interpréteur (pas `True`).
                output.push_str(&format!("print(\"vrai\" if {texte} else \"faux\")\n"));
            } else {
                output.push_str(&format!("print({texte})\n"));
            }
        }
        Statement::Declarer { name, ty, init } => {
            let init_texte = init.as_ref().map(|v| preparer(v, ctx, level, output));
            indent(level, output);
            match ty {
                Type::Tableau { size, element_type } => {
                    match size {
                        Some(n) => {
                            let default = tableau_default(element_type);
                            output.push_str(&format!(
                                "{name}: list[{}] = [{default}] * {n}\n",
                                python_type(element_type)
                            ));
                        }
                        // Ne devrait pas arriver : le parser refuse un
                        // `declarer` sans taille. On émet une annotation seule.
                        None => {
                            output.push_str(&format!(
                                "{name}: list[{}]\n",
                                python_type(element_type)
                            ));
                        }
                    }
                }
                Type::Constante(inner) => {
                    // Ne devrait pas arriver : le parser produit `Constante`.
                    output.push_str(&format!("{name}: {} = None\n", python_type(inner)));
                }
                _ => {
                    if let Some(texte) = &init_texte {
                        output.push_str(&format!("{name}: {} = {texte}\n", python_type(ty)));
                    } else {
                        // Même valeur par défaut que l'interpréteur : une
                        // simple annotation ne crée pas la variable en Python.
                        output.push_str(&format!(
                            "{name}: {} = {}\n",
                            python_type(ty),
                            tableau_default(ty)
                        ));
                    }
                }
            }
        }
        Statement::Constante { name, ty, value } => {
            let texte = preparer(value, ctx, level, output);
            indent(level, output);
            output.push_str(&format!("{name}: {} = {texte}\n", python_type(ty)));
        }
        Statement::Affecter { name, value } => {
            let texte = preparer(value, ctx, level, output);
            indent(level, output);
            output.push_str(&format!("{name} = {texte}\n"));
        }
        Statement::AffecterIndex { base, index, value } => {
            let indice = preparer(index, ctx, level, output);
            let texte = preparer(value, ctx, level, output);
            indent(level, output);
            output.push_str(&format!("{base}[{indice}] = {texte}\n"));
        }
        Statement::Si {
            condition,
            then_branch,
            else_branch,
        } => {
            let texte = preparer(condition, ctx, level, output);
            indent(level, output);
            output.push_str(&format!("if {texte}:\n"));
            gen_block(then_branch, level + 1, output, ctx);
            if let Some(else_branch) = else_branch {
                // `sinon_si` désucré : un seul `Si` imbriqué → `elif` (sauf si
                // sa condition demande une extraction, qui doit précéder son test).
                if let [
                    Statement::Si {
                        condition: elif_cond,
                        then_branch: elif_then,
                        else_branch: elif_else,
                    },
                ] = else_branch.as_slice()
                    && !a_extraire(elif_cond, ctx)
                {
                    gen_elif(elif_cond, elif_then, elif_else, level, output, ctx);
                } else {
                    indent(level, output);
                    output.push_str("else:\n");
                    gen_block(else_branch, level + 1, output, ctx);
                }
            }
        }
        Statement::ChoixSur {
            expr,
            cases,
            default,
        } => {
            let scrutinee = preparer(expr, ctx, level, output);
            for (i, (value, body)) in cases.iter().enumerate() {
                indent(level, output);
                if i == 0 {
                    output.push_str(&format!("if {scrutinee} == {}:\n", python_expr(value)));
                } else {
                    output.push_str(&format!("elif {scrutinee} == {}:\n", python_expr(value)));
                }
                gen_block(body, level + 1, output, ctx);
            }
            if let Some(default) = default {
                if cases.is_empty() {
                    // `choix_sur` avec seulement `autre` : exécution inconditionnelle.
                    gen_block(default, level, output, ctx);
                } else {
                    indent(level, output);
                    output.push_str("else:\n");
                    gen_block(default, level + 1, output, ctx);
                }
            } else if cases.is_empty() {
                indent(level, output);
                output.push_str("pass  # choix_sur sans cas\n");
            }
        }
        Statement::Boucle(body) => {
            indent(level, output);
            output.push_str("while True:\n");
            gen_block(body, level + 1, output, ctx);
        }
        Statement::Repeter { body, condition } => {
            // `repeter … jusqua (cond)` : exécute au moins une fois, et la
            // condition est testée même après un `continue` (comme
            // l'interpréteur) : drapeau du premier tour plutôt que
            // `while True: … if cond: break`, que `continue` court-circuite.
            if a_extraire(condition, ctx) {
                // Condition avec extraction : elle doit être recalculée dans
                // la boucle (limite : un `continue` saute alors le test).
                indent(level, output);
                output.push_str("while True:\n");
                gen_block(body, level + 1, output, ctx);
                let texte = preparer(condition, ctx, level + 1, output);
                indent(level + 1, output);
                output.push_str(&format!("if {texte}:\n"));
                indent(level + 2, output);
                output.push_str("break\n");
            } else {
                let drapeau = temporaire(ctx, "_premier");
                indent(level, output);
                output.push_str(&format!("{drapeau} = True\n"));
                indent(level, output);
                output.push_str(&format!(
                    "while {drapeau} or not ({}):\n",
                    python_expr(condition)
                ));
                indent(level + 1, output);
                output.push_str(&format!("{drapeau} = False\n"));
                gen_block(body, level + 1, output, ctx);
            }
        }
        Statement::Jusqua { condition, body } => {
            // `jusqua (cond) faire …` : boucle tant que la condition est fausse.
            gen_boucle_pre_testee(condition, true, body, level, output, ctx);
        }
        Statement::TantQue { condition, body } => {
            gen_boucle_pre_testee(condition, false, body, level, output, ctx);
        }
        Statement::Pour {
            var,
            start,
            end,
            descending,
            body,
        } => {
            let start = preparer(start, ctx, level, output);
            let end = preparer(end, ctx, level, output);
            indent(level, output);
            if *descending {
                // Bornes incluses : `range(debut, fin - 1, -1)`.
                output.push_str(&format!("for {var} in range({start}, ({end}) - 1, -1):\n"));
            } else {
                // Bornes incluses : `range(debut, fin + 1)`.
                output.push_str(&format!("for {var} in range({start}, ({end}) + 1):\n"));
            }
            gen_block(body, level + 1, output, ctx);
        }
        Statement::Sortie => {
            indent(level, output);
            output.push_str("break\n");
        }
        Statement::Continue => {
            indent(level, output);
            output.push_str("continue\n");
        }
        Statement::Fonction {
            name,
            params,
            ret,
            body,
        } => {
            indent(level, output);
            let sorties: Vec<String> = params
                .iter()
                .filter(|p| !matches!(p.mode, Mode::In))
                .map(|p| p.name.clone())
                .collect();
            if sorties.is_empty() {
                output.push_str(&format!(
                    "def {}({}) -> {}:\n",
                    name,
                    python_params(params),
                    python_type(ret)
                ));
            } else {
                // Paramètres `out` / `in_out` : comme pour une procédure, ils
                // sont rendus avec la valeur (`return valeur, sorties…`).
                let recus: Vec<Param> = params
                    .iter()
                    .filter(|p| matches!(p.mode, Mode::In | Mode::InOut))
                    .cloned()
                    .collect();
                output.push_str(&format!("def {}({}):\n", name, python_params(&recus)));
            }
            let avant = ctx.sorties_fonction.replace(sorties);
            gen_block(body, level + 1, output, ctx);
            ctx.sorties_fonction.replace(avant);
        }
        Statement::Procedure { name, params, body } => {
            indent(level, output);
            // Les paramètres `out` purs ne figurent pas dans la signature :
            // ils sont créés dans le corps (via `saisir` ou affectation) et
            // rendus par le `return` implicite. Les `in` / `in_out` sont reçus.
            let received: Vec<Param> = params
                .iter()
                .filter(|p| matches!(p.mode, Mode::In | Mode::InOut))
                .cloned()
                .collect();
            output.push_str(&format!("def {}({}):\n", name, python_params(&received)));
            gen_block(body, level + 1, output, ctx);
            // Les paramètres `out` / `in_out` sont rendus via `return` :
            // Python ne passe pas les scalaires par référence.
            let outs: Vec<&str> = params
                .iter()
                .filter(|p| !matches!(p.mode, Mode::In))
                .map(|p| p.name.as_str())
                .collect();
            if !outs.is_empty() {
                indent(level + 1, output);
                output.push_str(&format!("return {}\n", outs.join(", ")));
            }
        }
        Statement::Renvoie(value) => {
            let texte = preparer(value, ctx, level, output);
            indent(level, output);
            let sorties = ctx.sorties_fonction.borrow();
            if sorties.is_empty() {
                output.push_str(&format!("return {texte}\n"));
            } else {
                output.push_str(&format!("return {texte}, {}\n", sorties.join(", ")));
            }
        }
        Statement::Saisir(cibles) => {
            for cible in cibles {
                indent(level, output);
                match cible {
                    SaisirCible::Variable(var) => {
                        output.push_str(&format!("{var} = {}\n", python_input(var, ctx)));
                    }
                    SaisirCible::Element { base, index } => {
                        output.push_str(&format!(
                            "{base}[{}] = {}\n",
                            python_expr(index),
                            python_input_element(base, ctx)
                        ));
                    }
                }
            }
        }
        Statement::Appel { name, args } => {
            let mut lignes = Vec::new();
            let args: Vec<Expr> = args.iter().map(|a| extraire(a, ctx, &mut lignes)).collect();
            emettre(&lignes, level, output);
            indent(level, output);
            output.push_str(&format!("{}\n", python_call_statement(name, &args, ctx)));
        }
        Statement::LigneSuivante => {
            indent(level, output);
            output.push_str("print()\n");
        }
        Statement::Algorithme { body, .. } => {
            // Le moule `algorithme` n'a pas d'équivalent Python : on émet
            // simplement son corps.
            gen_block(body, level, output, ctx);
        }
    }
}
/// Boucle pré-testée (`tant_que` ou `jusqua` si `jusqua`). Si la condition
/// demande une extraction, elle est recalculée à chaque tour dans la boucle.
fn gen_boucle_pre_testee(
    condition: &Expr,
    jusqua: bool,
    body: &[Statement],
    level: usize,
    output: &mut String,
    ctx: &Ctx,
) {
    indent(level, output);
    if !a_extraire(condition, ctx) {
        let texte = python_expr(condition);
        if jusqua {
            output.push_str(&format!("while not ({texte}):\n"));
        } else {
            output.push_str(&format!("while {texte}:\n"));
        }
    } else {
        output.push_str("while True:\n");
        let texte = preparer(condition, ctx, level + 1, output);
        indent(level + 1, output);
        if jusqua {
            output.push_str(&format!("if {texte}:\n"));
        } else {
            output.push_str(&format!("if not ({texte}):\n"));
        }
        indent(level + 2, output);
        output.push_str("break\n");
    }
    gen_block(body, level + 1, output, ctx);
}

/// Nouveau nom de variable temporaire (`_r1`, `_premier2`…).
fn temporaire(ctx: &Ctx, prefixe: &str) -> String {
    let n = ctx.temporaires.get() + 1;
    ctx.temporaires.set(n);
    format!("{prefixe}{n}")
}

/// Type sans l'enveloppe `constante`.
fn sans_constante(ty: &Type) -> &Type {
    match ty {
        Type::Constante(inner) => sans_constante(inner),
        ty => ty,
    }
}

/// Vrai si `expr` est à coup sûr un booléen (affiché `vrai` / `faux`).
fn est_booleen(expr: &Expr, ctx: &Ctx) -> bool {
    let booleen = |ty: Option<&Type>| matches!(ty.map(sans_constante), Some(Type::Booleen));
    match expr {
        Expr::Booleen(_) => true,
        Expr::BinOp { op, .. } => !matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod
        ),
        Expr::UnOp { op, .. } => *op == UnOp::Not,
        Expr::Ident(name) => booleen(ctx.types.get(&Ctx::key(name))),
        Expr::Index { base, .. } => match base.as_ref() {
            Expr::Ident(name) => match ctx.types.get(&Ctx::key(name)).map(sans_constante) {
                Some(Type::Tableau { element_type, .. }) => booleen(Some(element_type)),
                _ => false,
            },
            _ => false,
        },
        Expr::Appel { name, args } if fonction_caractere_python(name, args).is_some() => {
            Ctx::key(name).starts_with("is")
        }
        Expr::Appel { name, .. } => ctx
            .fonctions
            .get(&Ctx::key(name))
            .is_some_and(|(ret, _)| booleen(Some(ret))),
        _ => false,
    }
}

/// Modes des paramètres d'une fonction qui a des paramètres `out` / `in_out`.
fn modes_avec_sorties<'a>(name: &str, ctx: &'a Ctx) -> Option<&'a Vec<Mode>> {
    ctx.fonctions
        .get(&Ctx::key(name))
        .map(|(_, modes)| modes)
        .filter(|modes| modes.iter().any(|m| *m != Mode::In))
}

/// Vrai si `expr` appelle une fonction à paramètres `out` / `in_out`.
fn a_extraire(expr: &Expr, ctx: &Ctx) -> bool {
    match expr {
        Expr::Appel { name, args } => {
            modes_avec_sorties(name, ctx).is_some() || args.iter().any(|a| a_extraire(a, ctx))
        }
        Expr::Index { base, index } => a_extraire(base, ctx) || a_extraire(index, ctx),
        Expr::UnOp { expr, .. } => a_extraire(expr, ctx),
        Expr::BinOp { left, right, .. } => a_extraire(left, ctx) || a_extraire(right, ctx),
        _ => false,
    }
}

/// Remplace chaque appel d'une fonction à paramètres `out` / `in_out` par
/// une variable temporaire, calculée avant l'instruction : Python ne passe
/// pas les scalaires par référence, la fonction rend `(valeur, sorties…)`.
/// `b <- f(1, a);` → `_r1, a = f(1)` puis `b = _r1`.
///
/// Limite : l'appel extrait est toujours évalué, même à droite d'un
/// `et_alors` / `ou_sinon` qui ne l'aurait pas évalué.
fn extraire(expr: &Expr, ctx: &Ctx, lignes: &mut Vec<String>) -> Expr {
    match expr {
        Expr::Appel { name, args } => {
            let args: Vec<Expr> = args.iter().map(|a| extraire(a, ctx, lignes)).collect();
            if let Some(modes) = modes_avec_sorties(name, ctx).filter(|m| m.len() == args.len()) {
                let mut passes = Vec::new();
                let mut cibles = Vec::new();
                for (mode, arg) in modes.iter().zip(&args) {
                    if *mode != Mode::Out {
                        passes.push(python_expr(arg));
                    }
                    if *mode != Mode::In {
                        // Comme l'interpréteur, une sortie doit être une variable ;
                        // sinon, on garde seulement la valeur.
                        cibles.push(match arg {
                            Expr::Ident(var) => Some(var.clone()),
                            _ => None,
                        });
                    }
                }
                let temp = temporaire(ctx, "_r");
                let appel = format!("{name}({})", passes.join(", "));
                if cibles.iter().all(Option::is_some) {
                    let cibles: Vec<String> = cibles.into_iter().flatten().collect();
                    lignes.push(format!("{temp}, {} = {appel}", cibles.join(", ")));
                } else {
                    lignes.push(format!("{temp} = {appel}[0]"));
                }
                return Expr::Ident(temp);
            }
            Expr::Appel {
                name: name.clone(),
                args,
            }
        }
        Expr::Index { base, index } => Expr::Index {
            base: Box::new(extraire(base, ctx, lignes)),
            index: Box::new(extraire(index, ctx, lignes)),
        },
        Expr::UnOp { op, expr } => Expr::UnOp {
            op: *op,
            expr: Box::new(extraire(expr, ctx, lignes)),
        },
        Expr::BinOp { op, left, right } => Expr::BinOp {
            op: *op,
            left: Box::new(extraire(left, ctx, lignes)),
            right: Box::new(extraire(right, ctx, lignes)),
        },
        other => other.clone(),
    }
}

/// Écrit les lignes d'extraction au niveau `level`.
fn emettre(lignes: &[String], level: usize, output: &mut String) {
    for ligne in lignes {
        indent(level, output);
        output.push_str(ligne);
        output.push('\n');
    }
}

/// Texte Python de `expr`, après avoir écrit ses éventuelles extractions
/// d'appels (voir [`extraire`]) au niveau `level`.
fn preparer(expr: &Expr, ctx: &Ctx, level: usize, output: &mut String) -> String {
    if !a_extraire(expr, ctx) {
        return python_expr(expr);
    }
    let mut lignes = Vec::new();
    let expr = extraire(expr, ctx, &mut lignes);
    emettre(&lignes, level, output);
    python_expr(&expr)
}

/// Paramètres formels `nom: type` séparés par des virgules.
fn python_params(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{}: {}", p.name, python_type(&p.ty)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Lecture clavier avec conversion selon le type connu de la variable.
///
/// Sans type connu, on lit une chaîne brute (`input()`).
fn python_input(var: &str, ctx: &Ctx) -> String {
    python_input_type(ctx.types.get(&Ctx::key(var)))
}

/// `input()` converti selon le type des éléments du tableau `base`
/// (`saisir (notes[i]);` → `notes[i] = int(input())`).
fn python_input_element(base: &str, ctx: &Ctx) -> String {
    match ctx.types.get(&Ctx::key(base)) {
        Some(Type::Tableau { element_type, .. }) => python_input_type(Some(element_type)),
        _ => python_input_type(None),
    }
}

fn python_input_type(ty: Option<&Type>) -> String {
    match ty {
        Some(Type::Entier | Type::EntierNaturel) => "int(input())".to_string(),
        Some(Type::Reel) => "float(input())".to_string(),
        Some(Type::Booleen) => "_saisir_booleen()".to_string(),
        Some(Type::Caractere) => "_saisir_caractere()".to_string(),
        Some(Type::Constante(inner)) => python_input_type(Some(inner)),
        _ => "input()".to_string(),
    }
}

/// Appel de procédure en position d'instruction.
///
/// Les arguments `out` / `in_out` (variables modifiées) sont récupérés via
/// le `return` implicite : `incrementer (c);` → `c = incrementer(c)`.
/// Sans signature connue (ou arguments incompatibles), appel simple.
fn python_call_statement(name: &str, args: &[Expr], ctx: &Ctx) -> String {
    let rendered: Vec<String> = args.iter().map(python_expr).collect();
    // Procédures intégrées du cours sur un tableau (nouvelles cases à la
    // valeur par défaut du type, comme l'interpréteur).
    if let [Expr::Ident(tableau), _] = args {
        let defaut = match ctx.types.get(&Ctx::key(tableau)).map(sans_constante) {
            Some(Type::Tableau { element_type, .. }) => tableau_default(element_type),
            _ => "None",
        };
        if name.eq_ignore_ascii_case("redimensionner") {
            let n = &rendered[1];
            return format!("{tableau}[:] = ({tableau} + [{defaut}] * {n})[:{n}]");
        }
        if name.eq_ignore_ascii_case("allonger") {
            return format!("{tableau}.extend([{defaut}] * {})", rendered[1]);
        }
    }
    match ctx.procs.get(&Ctx::key(name)) {
        Some(modes) if modes.len() == args.len() => {
            let mut passed = Vec::new();
            let mut targets = Vec::new();
            let mut compatible = true;
            for (mode, (arg, text)) in modes.iter().zip(args.iter().zip(rendered.iter())) {
                match mode {
                    Mode::In => passed.push(text.clone()),
                    Mode::Out | Mode::InOut => {
                        if matches!(mode, Mode::InOut) {
                            passed.push(text.clone());
                        }
                        match arg {
                            Expr::Ident(var) => targets.push(var.clone()),
                            _ => {
                                compatible = false;
                                break;
                            }
                        }
                    }
                }
            }
            // `out` seul : l'argument n'est pas transmis (la signature ne le
            // déclare pas) ; il est créé dans la procédure et récupéré ici.
            let call = format!("{name}({})", passed.join(", "));
            if !compatible {
                // Cible non assignable (ex : `f(x + 1)` en `out`) : appel
                // simple, l'effet de bord est perdu.
                return call;
            }
            match targets.len() {
                0 => call,
                1 => format!("{} = {call}", targets[0]),
                _ => format!("{} = {call}", targets.join(", ")),
            }
        }
        _ => format!("{name}({})", rendered.join(", ")),
    }
}

/// Émet une chaîne `elif` / `else` pour un `sinon_si` désucré.
fn gen_elif(
    condition: &Expr,
    then_branch: &[Statement],
    else_branch: &Option<Vec<Statement>>,
    level: usize,
    output: &mut String,
    ctx: &Ctx,
) {
    indent(level, output);
    output.push_str(&format!("elif {}:\n", python_expr(condition)));
    gen_block(then_branch, level + 1, output, ctx);
    if let Some(else_branch) = else_branch {
        if let [
            Statement::Si {
                condition: elif_cond,
                then_branch: elif_then,
                else_branch: elif_else,
            },
        ] = else_branch.as_slice()
            && !a_extraire(elif_cond, ctx)
        {
            gen_elif(elif_cond, elif_then, elif_else, level, output, ctx);
        } else {
            indent(level, output);
            output.push_str("else:\n");
            gen_block(else_branch, level + 1, output, ctx);
        }
    }
}

/// Traduit un type algorithmique en annotation Python.
fn python_type(ty: &Type) -> String {
    match ty {
        Type::Entier | Type::EntierNaturel => "int".to_string(),
        Type::Reel => "float".to_string(),
        Type::Booleen => "bool".to_string(),
        Type::Caractere | Type::Chaine => "str".to_string(),
        Type::Tableau { element_type, .. } => format!("list[{}]", python_type(element_type)),
        Type::Constante(inner) => python_type(inner),
    }
}

/// Valeur par défaut d'une variable ou d'un élément de tableau, la même
/// que dans l'interpréteur (`0`, `0.0`, `faux`, `' '`, `""`).
fn tableau_default(ty: &Type) -> &'static str {
    match ty {
        Type::Reel => "0.0",
        Type::Booleen => "False",
        Type::Caractere => "\" \"",
        Type::Chaine => "\"\"",
        Type::Constante(inner) => tableau_default(inner),
        _ => "0",
    }
}

/// Traduit une expression algorithmique en expression Python.
fn python_expr(expr: &Expr) -> String {
    python_expr_min(expr, 0)
}

/// Traduit une expression en ne parenthésant que si sa précédence est
/// strictement inférieure à `min_prec`.
///
/// Niveaux : `ou` = 1, `et` = 2, comparaisons = 3, `+`/`-` = 4, `*`/`/` = 5.
/// L'associativité gauche autorise `a + b + c` sans parenthèses, tandis que
/// l'opérande droit impose `min_prec + 1` (`a - (b - c)` garde ses parenthèses).
fn python_expr_min(expr: &Expr, min_prec: u8) -> String {
    match expr {
        Expr::Entier(n) => n.to_string(),
        Expr::Reel(f) => format_reel(*f),
        Expr::Chaine(s) => python_string(s),
        Expr::Caractere(c) => python_string(&c.to_string()),
        Expr::Booleen(true) => "True".to_string(),
        Expr::Booleen(false) => "False".to_string(),
        Expr::Ident(name) => name.clone(),
        Expr::Index { base, index } => {
            format!("{}[{}]", python_expr(base), python_expr(index))
        }
        Expr::UnOp { op, expr } => match op {
            UnOp::Neg => format!("-{}", python_atom(expr)),
            UnOp::Not => format!("not {}", python_atom(expr)),
        },
        Expr::Appel { name, args } => {
            // `taille(t)` (longueur d'un tableau / string) → `len(t)`.
            if name.eq_ignore_ascii_case("taille") {
                let args = args.iter().map(python_expr).collect::<Vec<_>>().join(", ");
                format!("len({args})")
            // `modulo(a, b)` (reste de la division) → `(a % b)` : même reste
            // « comme en maths » que l'interpréteur (signe du diviseur).
            } else if name.eq_ignore_ascii_case("modulo") && args.len() == 2 {
                format!("({} % {})", python_expr(&args[0]), python_expr(&args[1]))
            // `rand(min, max)` (entier au hasard, inclus) → `random.randint`.
            } else if name.eq_ignore_ascii_case("rand") {
                let args = args.iter().map(python_expr).collect::<Vec<_>>().join(", ");
                format!("random.randint({args})")
            } else if let Some(code) = fonction_caractere_python(name, args) {
                code
            } else {
                let args = args.iter().map(python_expr).collect::<Vec<_>>().join(", ");
                format!("{name}({args})")
            }
        }
        // `/` : même sémantique que l'interpréteur (entier si la division de
        // deux entiers tombe juste, réel sinon), via l'aide `_div`.
        Expr::BinOp {
            op: BinOp::Div,
            left,
            right,
        } => format!("_div({}, {})", python_expr(left), python_expr(right)),
        Expr::BinOp { op, left, right } => {
            let prec = python_prec(op);
            let text = format!(
                "{} {} {}",
                python_expr_min(left, prec),
                python_binop(op),
                python_expr_min(right, prec + 1)
            );
            if prec < min_prec {
                format!("({text})")
            } else {
                text
            }
        }
    }
}

/// Précédence d'un opérateur binaire (plus le nombre est haut, plus il lie).
fn python_prec(op: &BinOp) -> u8 {
    match op {
        BinOp::Or => 1,
        BinOp::And => 2,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => 3,
        BinOp::Add | BinOp::Sub => 4,
        BinOp::Mul | BinOp::Div | BinOp::Mod => 5,
    }
}

/// Parenthèse un atome si nécessaire pour les opérateurs unaires.
/// Traduction d'une fonction intégrée sur un caractère (`rang(c)` →
/// `ord(c)`…), ou `None` si `name` n'en est pas une (ou mauvais nombre
/// d'arguments : l'appel est alors laissé tel quel).
fn fonction_caractere_python(name: &str, args: &[Expr]) -> Option<String> {
    let nom = name.to_lowercase();
    if args.len() != 1 || !FONCTIONS_CARACTERES.contains(&nom.as_str()) {
        return None;
    }
    let c = python_expr(&args[0]);
    Some(match nom.as_str() {
        "rang" => format!("ord({c})"),
        "succ" => format!("chr(ord({c}) + 1)"),
        "pred" => format!("chr(ord({c}) - 1)"),
        "isalpha" | "isupper" | "islower" => format!("{}.{nom}()", python_atom(&args[0])),
        // toupper, tolower, isdigit, isalnum, isspace, ispunct : aide `_nom`.
        _ => format!("_{nom}({c})"),
    })
}

fn python_atom(expr: &Expr) -> String {
    match expr {
        Expr::BinOp { .. } | Expr::UnOp { .. } => format!("({})", python_expr(expr)),
        _ => python_expr(expr),
    }
}

/// Traduit un opérateur binaire algorithmique en opérateur Python.
fn python_binop(op: &BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::And => "and",
        BinOp::Or => "or",
    }
}

/// Affiche un réel avec au moins un chiffre après la virgule (`5.0` au lieu
/// de `5`), pour préserver le type `float` en Python.
fn format_reel(value: f64) -> String {
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains("inf") || text.contains("nan") {
        text
    } else {
        format!("{text}.0")
    }
}

/// Produit un littéral Python entre guillemets doubles, avec échappements.
fn python_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;
    use crate::parser::parse;

    fn python(source: &str) -> String {
        let tokens = tokenize(source).expect("lexing valide");
        let program = parse(&tokens).expect("parse valide");
        generate_python(&program)
    }

    #[test]
    fn afficher_une_chaine() {
        assert_eq!(python(r#"afficher("salut");"#), "print(\"salut\")\n");
    }

    #[test]
    fn afficher_une_variable() {
        assert_eq!(python("afficher(unEntier);"), "print(unEntier)\n");
    }

    #[test]
    fn declarer_genere_annotation() {
        assert_eq!(python("declarer x : entier;"), "x: int = 0\n");
    }

    #[test]
    fn declarer_genere_les_annotations_python() {
        // Avec la valeur par défaut de l'interpréteur : une simple annotation
        // ne crée pas la variable en Python.
        for (source_type, python_type, defaut) in [
            ("entier", "int", "0"),
            ("entier_naturel", "int", "0"),
            ("reel", "float", "0.0"),
            ("booleen", "bool", "False"),
            ("caractere", "str", "\" \""),
            ("string", "str", "\"\""),
        ] {
            assert_eq!(
                python(&format!("declarer x : {source_type};")),
                format!("x: {python_type} = {defaut}\n")
            );
        }
    }

    #[test]
    fn declarer_tableau_genere_liste() {
        assert_eq!(
            python("declarer t : tableau_de 3 entier;"),
            "t: list[int] = [0] * 3\n"
        );
    }

    #[test]
    fn declarer_avec_init() {
        assert_eq!(python("declarer x : entier <- 42;"), "x: int = 42\n");
    }

    #[test]
    fn constante_genere_affectation() {
        assert_eq!(
            python("declarer Kpi : constante reel <- 3.14;"),
            "Kpi: float = 3.14\n"
        );
    }

    #[test]
    fn affectation_entier() {
        assert_eq!(python("x <- 42;"), "x = 42\n");
    }

    #[test]
    fn affectation_negative() {
        assert_eq!(python("x <- -5;"), "x = -5\n");
    }

    #[test]
    fn affectation_booleen() {
        assert_eq!(python("x <- faux;"), "x = False\n");
        assert_eq!(python("y <- vrai;"), "y = True\n");
    }

    #[test]
    fn affectation_reel_reste_un_float() {
        assert_eq!(python("x <- 5.61;"), "x = 5.61\n");
        assert_eq!(python("x <- 5.0;"), "x = 5.0\n");
    }

    #[test]
    fn affectation_caractere_devient_une_chaine() {
        assert_eq!(python(r#"c <- 'e';"#), "c = \"e\"\n");
        assert_eq!(python(r#"c <- '\"';"#), "c = \"\\\"\"\n");
    }

    #[test]
    fn affectation_index() {
        assert_eq!(python("t[0] <- 6;"), "t[0] = 6\n");
    }

    #[test]
    fn arithmetique() {
        assert_eq!(python("x <- a + b * 2;"), "x = a + b * 2\n");
        assert!(python("x <- (a + b) / 2;").ends_with("x = _div(a + b, 2)\n"));
        assert_eq!(python("x <- a - -b;"), "x = a - -b\n");
    }

    #[test]
    fn appel_taille_devient_len() {
        assert_eq!(python("x <- taille(t);"), "x = len(t)\n");
    }

    #[test]
    fn operateurs_comparaison() {
        for (algo, py) in [
            ("vaut", "=="),
            ("ne_vaut_pas", "!="),
            ("<", "<"),
            (">", ">"),
            ("<=", "<="),
            (">=", ">="),
        ] {
            assert_eq!(
                python(&format!("si (a {algo} b) afficher(a); fsi")),
                format!("if a {py} b:\n    print(a)\n"),
                "{algo}"
            );
        }
    }

    #[test]
    fn operateurs_logiques() {
        assert_eq!(
            python("si (a et b) afficher(a); fsi"),
            "if a and b:\n    print(a)\n"
        );
        assert_eq!(
            python("si (a et_alors b) afficher(a); fsi"),
            "if a and b:\n    print(a)\n"
        );
        assert_eq!(
            python("si (a ou b) afficher(a); fsi"),
            "if a or b:\n    print(a)\n"
        );
        assert_eq!(
            python("si (a ou_sinon b) afficher(a); fsi"),
            "if a or b:\n    print(a)\n"
        );
        assert_eq!(
            python("si (non a) afficher(a); fsi"),
            "if not a:\n    print(a)\n"
        );
    }

    #[test]
    fn si_sinon() {
        assert_eq!(
            python("si (a vaut b) afficher(a); sinon afficher(b); fsi"),
            "if a == b:\n    print(a)\nelse:\n    print(b)\n"
        );
    }

    #[test]
    fn si_sinon_si() {
        assert_eq!(
            python("si (a vaut 1) afficher(a); sinon_si (a vaut 2) afficher(b); fsi"),
            "if a == 1:\n    print(a)\nelif a == 2:\n    print(b)\n"
        );
    }

    #[test]
    fn choix_sur() {
        assert_eq!(
            python("choix_sur x entre cas 1 : afficher(1); autre : afficher(0); fchoix"),
            "if x == 1:\n    print(1)\nelse:\n    print(0)\n"
        );
    }

    #[test]
    fn boucle_infinie() {
        assert_eq!(
            python("boucle afficher(1); fboucle"),
            "while True:\n    print(1)\n"
        );
    }

    #[test]
    fn boucle_sortie() {
        assert_eq!(
            python("boucle si (x vaut 1) sortie; fsi fboucle"),
            "while True:\n    if x == 1:\n        break\n"
        );
    }

    #[test]
    fn repeter_jusqua() {
        assert_eq!(
            python("repeter afficher(1); jusqua (x vaut 5);"),
            "_premier1 = True\nwhile _premier1 or not (x == 5):\n    _premier1 = False\n    print(1)\n"
        );
    }

    #[test]
    fn jusqua_faire() {
        assert_eq!(
            python("jusqua (x vaut 5) faire afficher(1); ffaire"),
            "while not (x == 5):\n    print(1)\n"
        );
    }

    #[test]
    fn tant_que() {
        assert_eq!(
            python("tant_que (x vaut 5) faire afficher(1); ffaire"),
            "while x == 5:\n    print(1)\n"
        );
    }

    #[test]
    fn pour_croissant() {
        assert_eq!(
            python("pour (i variant_de 1 a 3) faire afficher(i); ffaire"),
            "for i in range(1, (3) + 1):\n    print(i)\n"
        );
    }

    #[test]
    fn pour_descendant() {
        assert_eq!(
            python("pour (i variant_de 3 a 1 descendant) faire afficher(i); ffaire"),
            "for i in range(3, (1) - 1, -1):\n    print(i)\n"
        );
    }

    #[test]
    fn format_reel_toujours_avec_virgule() {
        assert_eq!(format_reel(5.0), "5.0");
        assert_eq!(format_reel(5.61), "5.61");
        assert_eq!(format_reel(-5.61), "-5.61");
    }

    #[test]
    fn python_string_echappe() {
        assert_eq!(python_string("a\"b"), "\"a\\\"b\"");
        assert_eq!(python_string("a\\b"), "\"a\\\\b\"");
        assert_eq!(python_string("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn programme_complet() {
        let source = "declarer x : entier;\nx <- 42;\nafficher(\"valeur :\");\nafficher(x);\n";
        assert_eq!(
            python(source),
            "x: int = 0\nx = 42\nprint(\"valeur :\")\nprint(x)\n"
        );
    }

    #[test]
    fn programme_boucle_complete() {
        let source = "declarer i : entier;\npour (i variant_de 1 a 3) faire afficher(i); ffaire\n";
        assert_eq!(
            python(source),
            "i: int = 0\nfor i in range(1, (3) + 1):\n    print(i)\n"
        );
    }

    #[test]
    fn si_court_sans_fsi() {
        assert_eq!(
            python("boucle si (k vaut 2) sortie; fboucle"),
            "while True:\n    if k == 2:\n        break\n"
        );
        assert_eq!(
            python("si (a vaut b) afficher(a);"),
            "if a == b:\n    print(a)\n"
        );
    }

    #[test]
    fn fonction_double() {
        assert_eq!(
            python("fonction double(x : in entier) renvoie entier debut renvoie x * 2; fin"),
            "def double(x: int) -> int:\n    return x * 2\n"
        );
    }

    #[test]
    fn procedure_in_out_genere_return() {
        assert_eq!(
            python("procedure incrementer(c : in_out entier) debut c <- c + 1; fin"),
            "def incrementer(c: int):\n    c = c + 1\n    return c\n"
        );
    }

    #[test]
    fn appel_procedure_in_out_reassigne() {
        // `incrementer (compteur);` → `compteur = incrementer(compteur)`.
        let source = "procedure incrementer(c : in_out entier) debut c <- c + 1; fin\ndeclarer compteur : entier <- 5;\nincrementer (compteur);\n";
        assert_eq!(
            python(source),
            "def incrementer(c: int):\n    c = c + 1\n    return c\ncompteur: int = 5\ncompteur = incrementer(compteur)\n"
        );
    }

    #[test]
    fn appel_procedure_out_simple() {
        // `out` pur : absent de la signature (créé dans le corps), récupéré
        // à l'appel : `lire_note (note);` → `note = lire_note()`.
        let source = "procedure lire_note(n : out entier) debut n <- 10; fin\ndeclarer note : entier;\nlire_note (note);\n";
        assert_eq!(
            python(source),
            "def lire_note():\n    n = 10\n    return n\nnote: int = 0\nnote = lire_note()\n"
        );
    }

    #[test]
    fn saisir_typed() {
        assert_eq!(
            python("declarer n : entier;\nsaisir (n);\n"),
            "n: int = 0\nn = int(input())\n"
        );
        assert_eq!(
            python("declarer r : reel;\nsaisir (r);\n"),
            "r: float = 0.0\nr = float(input())\n"
        );
        assert_eq!(
            python("declarer s : string;\nsaisir (s);\n"),
            "s: str = \"\"\ns = input()\n"
        );
    }

    #[test]
    fn algorithme_moule() {
        assert_eq!(
            python("algorithme mon_premier debut afficher(\"Bonjour\"); fin"),
            "print(\"Bonjour\")\n"
        );
    }

    #[test]
    fn ligne_suivante() {
        assert_eq!(python("ligne_suivante;"), "print()\n");
    }

    #[test]
    fn builtins_modulo_rand() {
        assert_eq!(python("x <- modulo (17, 5);"), "x = (17 % 5)\n");
        assert_eq!(
            python("declarer d : entier;\nd <- rand (1, 6);\n"),
            "import random\nd: int = 0\nd = random.randint(1, 6)\n"
        );
    }

    #[test]
    fn predicat_est_pair() {
        // Exemple de la doc : fonction + `si` qui l'appelle.
        let source = "fonction est_pair(x : in entier) renvoie booleen debut renvoie modulo (x, 2) vaut 0; fin\nsi (est_pair (n)) afficher (\"pair\"); sinon afficher (\"impair\"); fsi\n";
        assert_eq!(
            python(source),
            "def est_pair(x: int) -> bool:\n    return (x % 2) == 0\nif est_pair(n):\n    print(\"pair\")\nelse:\n    print(\"impair\")\n"
        );
    }

    #[test]
    fn saisir_case_de_tableau_en_python() {
        let code = python("declarer notes : tableau_de [2] entier;\nsaisir (notes[1]);");
        assert!(code.contains("notes[1] = int(input())"), "{code}");
    }

    #[test]
    fn booleens_affiches_vrai_faux() {
        let code =
            python("declarer b : booleen <- vrai;\nafficher(b);\nafficher(1 < 2);\nafficher(3);");
        assert!(
            code.contains("print(\"vrai\" if b else \"faux\")"),
            "{code}"
        );
        assert!(
            code.contains("print(\"vrai\" if 1 < 2 else \"faux\")"),
            "{code}"
        );
        assert!(code.ends_with("print(3)\n"), "{code}");
    }

    #[test]
    fn fonction_out_extraite_avant_l_instruction() {
        let code = python(
            "fonction f(x : in entier, r : out entier) renvoie entier\ndebut\nr <- 5;\nrenvoie x;\nfin\ndeclarer a : entier;\ndeclarer b : entier <- f(1, a);",
        );
        assert!(code.contains("def f(x: int):"), "{code}");
        assert!(code.contains("    return x, r\n"), "{code}");
        assert!(code.contains("_r1, a = f(1)\nb: int = _r1\n"), "{code}");
    }

    #[test]
    fn aides_seulement_si_utilisees() {
        assert!(!python("afficher(1 + 2);").contains("def _div"));
        assert!(python("afficher(1 / 2);").starts_with("def _div(a, b):"));
        assert!(python("declarer b : booleen;\nsaisir(b);").contains("def _saisir_booleen():"));
        assert!(python("declarer c : caractere;\nsaisir(c);").contains("c = _saisir_caractere()"));
    }

    #[test]
    fn redimensionner_allonger_en_python() {
        let code =
            python("declarer t : tableau_de [2] entier;\nredimensionner(t, 4);\nallonger(t, 1);");
        assert!(code.contains("t[:] = (t + [0] * 4)[:4]"), "{code}");
        assert!(code.contains("t.extend([0] * 1)"), "{code}");
    }

    #[test]
    fn fonctions_caracteres_en_python() {
        let code = python(
            "declarer c : caractere <- 'a';\nafficher(rang(c));\nafficher(succ(c));\nafficher(pred(c));\nafficher(toupper(c));\nafficher(isalpha(c));\nafficher(isdigit(c));",
        );
        assert!(code.contains("print(ord(c))"), "{code}");
        assert!(code.contains("print(chr(ord(c) + 1))"), "{code}");
        assert!(code.contains("print(chr(ord(c) - 1))"), "{code}");
        assert!(code.contains("print(_toupper(c))"), "{code}");
        assert!(code.contains("def _toupper(c):"), "{code}");
        // Questions : affichées vrai / faux comme l'interpréteur.
        assert!(
            code.contains("print(\"vrai\" if c.isalpha() else \"faux\")"),
            "{code}"
        );
        assert!(
            code.contains("print(\"vrai\" if _isdigit(c) else \"faux\")"),
            "{code}"
        );
        assert!(code.contains("def _isdigit(c):"), "{code}");
        // Aides absentes si inutilisées.
        assert!(!code.contains("def _ispunct"), "{code}");
    }
}
