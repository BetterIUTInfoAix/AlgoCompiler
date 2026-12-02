mod token;
pub use token::{SpannedToken, Token};

use crate::errors::{CompileError, CompileResult, Span};

/// Découpe le source en tokens localisés.
///
/// Retourne `Err(CompileError)` au lieu de paniquer :
/// - `E001` caractère inconnu,
/// - `E003` chaîne (guillemets doubles) non fermée,
/// - `E004` caractère (guillemets simples) non fermé,
/// - `E005` contenu entre guillemets simples qui n'est pas un seul caractère,
/// - `E006` nombre entier trop grand.
///
/// Les positions (`line`, `column`) sont comptées en caractères (1-based).
pub fn tokenize(source: &str) -> CompileResult<Vec<SpannedToken>> {
    let mut lexer = Lexer::new(source);
    lexer.scan(false)?;
    Ok(lexer.finish())
}

/// Comme [`tokenize`], mais continue après une erreur : renvoie les tokens
/// lisibles et toutes les erreurs lexicales (pour un éditeur, qui veut les
/// voir d'un coup). Le caractère fautif, ou la chaîne non fermée jusqu'à la
/// fin de ligne, est ignoré.
pub fn tokenize_all(source: &str) -> (Vec<SpannedToken>, Vec<CompileError>) {
    let mut lexer = Lexer::new(source);
    // En mode collecte, `scan` ne renvoie jamais d'erreur.
    let _ = lexer.scan(true);
    let erreurs = std::mem::take(&mut lexer.errors);
    (lexer.finish(), erreurs)
}

/// Analyseur lexic : état mutable de la progression dans le source.
struct Lexer<'a> {
    /// Source complet, conservé pour calculer le span de fin de fichier.
    source: &'a str,
    chars: Vec<char>,
    /// Index du prochain caractère à lire (en caractères, pas en octets).
    pos: usize,
    line: usize,
    column: usize,
    tokens: Vec<SpannedToken>,
    /// Erreurs collectées en mode reprise ([`tokenize_all`]).
    errors: Vec<CompileError>,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            column: 1,
            tokens: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// Caractère à `offset` positions après le courant (pour les token à 2 caractères).
    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    /// Consomme le caractère courant en maintenant ligne / colonne.
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        self.pos += 1;
        Some(c)
    }

    /// Pousse un token d'un seul caractère (`(`, `;`, `:` …).
    fn push_simple(&mut self, token: Token) {
        let span = Span::new(self.line, self.column, 1);
        self.bump();
        self.tokens.push(SpannedToken::new(token, span));
    }

    /// Parcourt tout le source. Sans `collecter`, s'arrête à la première
    /// erreur ; avec, la range dans `errors` et continue (en avançant d'au
    /// moins un caractère pour ne jamais boucler).
    fn scan(&mut self, collecter: bool) -> CompileResult<()> {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
                continue;
            }
            if c == '/' && self.peek_at(1) == Some('/') {
                self.skip_comment();
                continue;
            }

            let avant = self.pos;
            let resultat = match c {
                '(' => {
                    self.push_simple(Token::LParen);
                    Ok(())
                }
                ')' => {
                    self.push_simple(Token::RParen);
                    Ok(())
                }
                '[' => {
                    self.push_simple(Token::LBracket);
                    Ok(())
                }
                ']' => {
                    self.push_simple(Token::RBracket);
                    Ok(())
                }
                ',' => {
                    self.push_simple(Token::Comma);
                    Ok(())
                }
                ';' => {
                    self.push_simple(Token::Semicolon);
                    Ok(())
                }
                ':' => {
                    self.push_simple(Token::Colon);
                    Ok(())
                }
                '-' => {
                    self.push_simple(Token::Minus);
                    Ok(())
                }
                '+' => {
                    self.push_simple(Token::Plus);
                    Ok(())
                }
                '*' => {
                    self.push_simple(Token::Star);
                    Ok(())
                }
                '/' => {
                    self.push_simple(Token::Slash);
                    Ok(())
                }
                '%' => {
                    self.push_simple(Token::Percent);
                    Ok(())
                }
                '<' => self.scan_lt_or_assign(),
                '>' => self.scan_gt_or_ge(),
                '"' => self.scan_string(),
                '\'' => self.scan_char(),
                c if c.is_ascii_digit() => self.scan_number(),
                c if c.is_alphabetic() => {
                    self.scan_word();
                    Ok(())
                }
                c => Err(CompileError::unknown_character(
                    c,
                    Span::new(self.line, self.column, 1),
                )),
            };
            if let Err(err) = resultat {
                if !collecter {
                    return Err(err);
                }
                self.errors.push(err);
                if self.pos == avant {
                    self.bump();
                }
            }
        }
        Ok(())
    }

    /// Ajoute le token de fin de fichier et rend la liste.
    fn finish(mut self) -> Vec<SpannedToken> {
        let eof_span = Span::eof(self.source);
        self.tokens.push(SpannedToken::new(Token::Eof, eof_span));
        self.tokens
    }

    /// Ignore une fin de ligne après `//` (le retour à la ligne lui-même est
    /// laissé à la gestion des espaces, pour ne pas fausser le comptage).
    fn skip_comment(&mut self) {
        while let Some(c) = self.peek() {
            if c == '\n' {
                break;
            }
            self.bump();
        }
    }

    /// Gère `<` (inférieur), `<=` (inférieur ou égal) et `<-` (affectation).
    fn scan_lt_or_assign(&mut self) -> CompileResult<()> {
        let (line, column) = (self.line, self.column);
        match self.peek_at(1) {
            Some('-') => {
                // `<-` : affectation
                self.bump();
                self.bump();
                self.tokens
                    .push(SpannedToken::new(Token::Assign, Span::new(line, column, 2)));
                Ok(())
            }
            Some('=') => {
                // `<=` : inférieur ou égal
                self.bump();
                self.bump();
                self.tokens
                    .push(SpannedToken::new(Token::Le, Span::new(line, column, 2)));
                Ok(())
            }
            _ => {
                // `<` : inférieur strict
                self.push_simple(Token::Lt);
                Ok(())
            }
        }
    }

    /// Gère `>` (supérieur) et `>=` (supérieur ou égal).
    fn scan_gt_or_ge(&mut self) -> CompileResult<()> {
        let (line, column) = (self.line, self.column);
        if self.peek_at(1) == Some('=') {
            // `>=` : supérieur ou égal
            self.bump();
            self.bump();
            self.tokens
                .push(SpannedToken::new(Token::Ge, Span::new(line, column, 2)));
        } else {
            // `>` : supérieur strict
            self.push_simple(Token::Gt);
        }
        Ok(())
    }

    /// Chaîne entre guillemets doubles, fermée sur la même ligne.
    ///
    /// Les séquences d'échappement sont décodées comme pour les caractères
    /// (`\n`, `\t`, `\r`, `\\`, `\'`, `\"`) : `"AEIOUY\""` est une chaîne
    /// contenant un guillemet (exemple du cours, entrées-sorties).
    fn scan_string(&mut self) -> CompileResult<()> {
        let (start_line, start_col) = (self.line, self.column);
        self.bump(); // saute `"` ouvrant
        let mut raw = String::new();
        loop {
            match self.peek() {
                None | Some('\n') => {
                    let length = self.column.saturating_sub(start_col) + 1;
                    return Err(CompileError::unterminated_string(Span::new(
                        start_line,
                        start_col,
                        length.max(1),
                    )));
                }
                Some('"') => {
                    self.bump(); // saute `"` fermant
                    let length = raw.chars().count() + 2; // guillemets inclus
                    let span = Span::new(start_line, start_col, length);
                    self.tokens.push(SpannedToken::new(
                        Token::StringLit(decode_escapes(&raw)),
                        span,
                    ));
                    return Ok(());
                }
                Some('\\') if !matches!(self.peek_at(1), None | Some('\n')) => {
                    // Garde la séquence brute (`\"`) pour que le guillemet
                    // échappé ne ferme pas la chaîne ; décodée à la fin.
                    raw.push('\\');
                    self.bump();
                    if let Some(c) = self.bump() {
                        raw.push(c);
                    }
                }
                Some(c) => {
                    raw.push(c);
                    self.bump();
                }
            }
        }
    }

    /// Caractère entre guillemets simples, fermé sur la même ligne.
    ///
    /// Les séquences d'échappement de base sont décodées : `\n`, `\t`, `\r`,
    /// `\\`, `\'`, `\"`.
    fn scan_char(&mut self) -> CompileResult<()> {
        let (start_line, start_col) = (self.line, self.column);
        self.bump(); // saute `'` ouvrant
        let mut raw = String::new();
        loop {
            match self.peek() {
                None | Some('\n') => {
                    let length = self.column.saturating_sub(start_col) + 1;
                    return Err(CompileError::unterminated_char(Span::new(
                        start_line,
                        start_col,
                        length.max(1),
                    )));
                }
                Some('\'') => break,
                Some(c) => {
                    raw.push(c);
                    self.bump();
                }
            }
        }
        self.bump(); // saute `'` fermant
        let length = raw.chars().count() + 2;
        let span = Span::new(start_line, start_col, length);

        let decoded = decode_escapes(&raw);
        let mut chars = decoded.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => {
                self.tokens.push(SpannedToken::new(Token::CharLit(c), span));
                Ok(())
            }
            _ => Err(CompileError::invalid_char(raw, span)),
        }
    }

    /// Nombre entier ou réel (au moins un chiffre après le `.`).
    fn scan_number(&mut self) -> CompileResult<()> {
        let (start_line, start_col) = (self.line, self.column);
        let mut text = String::new();
        self.eat_digits(&mut text);

        let is_float =
            self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit());
        if is_float {
            text.push('.');
            self.bump();
            self.eat_digits(&mut text);
        }

        let span = Span::new(start_line, start_col, text.chars().count());
        let token = if is_float {
            let value = text
                .parse::<f64>()
                .map_err(|_| CompileError::number_too_large(text.clone(), span))?;
            Token::FloatLit(value)
        } else {
            match text.parse::<i64>() {
                Ok(value) => Token::IntLit(value),
                Err(_) => return Err(CompileError::number_too_large(text, span)),
            }
        };

        self.tokens.push(SpannedToken::new(token, span));
        Ok(())
    }

    fn eat_digits(&mut self, text: &mut String) {
        while let Some(c) = self.peek() {
            if !c.is_ascii_digit() {
                break;
            }
            text.push(c);
            self.bump();
        }
    }

    /// Mot-clé ou identifiant (insensible à la casse pour les mots-clés).
    ///
    /// À tenir synchronisé avec `KEYWORDS` dans `crate::errors` (suggestions).
    fn scan_word(&mut self) {
        let (start_line, start_col) = (self.line, self.column);
        let mut word = String::new();
        while let Some(c) = self.peek() {
            if !(c.is_alphanumeric() || c == '_') {
                break;
            }
            word.push(c);
            self.bump();
        }
        let span = Span::new(start_line, start_col, word.chars().count());
        let token = match word.to_lowercase().as_str() {
            // Structure
            "afficher" => Token::Afficher,
            "declarer" => Token::Declarer,
            "constante" => Token::Constant,
            "saisir" => Token::Saisir,
            "ligne_suivante" => Token::LigneSuivante,
            // Sous-programmes
            "fonction" => Token::Fonction,
            "procedure" => Token::Procedure,
            "algorithme" => Token::Algorithme,
            "debut" => Token::Debut,
            "fin" => Token::Fin,
            "renvoie" => Token::Renvoie,
            // Types primitifs
            "entier" => Token::TyEntier,
            "entier_naturel" => Token::TyEntierNaturel,
            "reel" => Token::TyReel,
            "booleen" => Token::TyBooleen,
            "caractere" => Token::TyCaractere,
            "string" => Token::TyChaine,
            "tableau_de" => Token::TyTableau,
            // Booléens
            "vrai" => Token::Vrai,
            "faux" => Token::Faux,
            // Conditions
            "si" => Token::Si,
            "sinon" => Token::Sinon,
            "sinon_si" => Token::SinonSi,
            "fsi" => Token::FSi,
            "choix_sur" => Token::ChoixSur,
            "entre" => Token::Entre,
            "cas" => Token::Cas,
            "autre" => Token::Autre,
            "fchoix" => Token::FChoix,
            // Boucles
            "boucle" => Token::Boucle,
            "fboucle" => Token::FBoucle,
            "repeter" => Token::Repeter,
            "jusqua" => Token::Jusqua,
            "tant_que" => Token::TantQue,
            "pour" => Token::Pour,
            "variant_de" => Token::VariantDe,
            "descendant" => Token::Descendant,
            "faire" => Token::Faire,
            "ffaire" => Token::FFaire,
            "sortie" => Token::Sortie,
            "continue" => Token::Continue,
            // Opérateurs logiques
            "ou" => Token::Ou,
            "ou_sinon" => Token::OuSinon,
            "et" => Token::Et,
            "et_alors" => Token::EtAlors,
            "non" => Token::Non,
            // Opérateurs de comparaison
            "vaut" => Token::Vaut,
            "ne_vaut_pas" => Token::NeVautPas,
            _ => Token::Ident(word),
        };
        self.tokens.push(SpannedToken::new(token, span));
    }
}

/// Décode les séquences d'échappement simples d'un caractère.
///
/// Une échappement inconnu est conservé tel quel (il sera rejeté par la
/// validation « un seul caractère » du lexer).
fn decode_escapes(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some('\'') => out.push('\''),
            Some('"') => out.push('"'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(tokens: &[SpannedToken]) -> Vec<Token> {
        tokens.iter().map(|t| t.token.clone()).collect()
    }

    #[test]
    fn test_afficher_simple() {
        let tokens = tokenize(r#"afficher("salut");"#).expect("devrait lexer sans erreur");
        assert_eq!(
            kinds(&tokens),
            vec![
                Token::Afficher,
                Token::LParen,
                Token::StringLit("salut".to_string()),
                Token::RParen,
                Token::Semicolon,
                Token::Eof,
            ]
        );
        // La position du premier token est 1:1.
        assert_eq!(tokens[0].span.line, 1);
        assert_eq!(tokens[0].span.column, 1);
    }

    #[test]
    fn test_positions_multilignes() {
        let tokens = tokenize("afficher(\"a\");\nafficher(\"b\");\n").unwrap();
        // Le 2e `afficher` est ligne 2, colonne 1.
        assert_eq!(tokens[5].token, Token::Afficher);
        assert_eq!((tokens[5].span.line, tokens[5].span.column), (2, 1));
    }

    #[test]
    fn test_declarer_et_affectation() {
        let tokens = tokenize("declarer x : entier; x <- -5;").unwrap();
        assert_eq!(
            kinds(&tokens),
            vec![
                Token::Declarer,
                Token::Ident("x".to_string()),
                Token::Colon,
                Token::TyEntier,
                Token::Semicolon,
                Token::Ident("x".to_string()),
                Token::Assign,
                Token::Minus,
                Token::IntLit(5),
                Token::Semicolon,
                Token::Eof,
            ]
        );
    }

    #[test]
    fn test_mots_cles_insensibles_a_la_casse() {
        let tokens = tokenize("DECLARER x : Entier_Naturel;").unwrap();
        assert_eq!(kinds(&tokens)[0], Token::Declarer);
        assert_eq!(kinds(&tokens)[3], Token::TyEntierNaturel);
        // L'identifiant conserve sa casse d'origine.
        assert_eq!(kinds(&tokens)[1], Token::Ident("x".to_string()));
    }

    #[test]
    fn test_litteraux_scalaires() {
        let tokens = tokenize(r#"b <- vrai; f <- faux; r <- 5.61; c <- 'e';"#).unwrap();
        assert!(kinds(&tokens).contains(&Token::Vrai));
        assert!(kinds(&tokens).contains(&Token::Faux));
        assert!(kinds(&tokens).contains(&Token::FloatLit(5.61)));
        assert!(kinds(&tokens).contains(&Token::CharLit('e')));
    }

    #[test]
    fn test_commentaire_ignore() {
        // Deux tokens : l'`afficher` puis son span commence en ligne 2.
        let tokens = tokenize("// un commentaire\nafficher(\"a\");").unwrap();
        assert_eq!(tokens[0].token, Token::Afficher);
        assert_eq!((tokens[0].span.line, tokens[0].span.column), (2, 1));
    }

    #[test]
    fn test_caractere_inconnu() {
        let err = tokenize("afficher(\"x\"); @").unwrap_err();
        assert_eq!(err.code(), "E001");
        assert_eq!(err.span.unwrap().line, 1);
    }

    #[test]
    fn test_chaine_non_fermee() {
        let err = tokenize("afficher(\"oups);").unwrap_err();
        assert_eq!(err.code(), "E003");
    }

    #[test]
    fn test_guillemet_simple_non_ferme() {
        let err = tokenize("x <- 'a;").unwrap_err();
        assert_eq!(err.code(), "E004");
    }

    #[test]
    fn test_plusieurs_caracteres_entre_guillemets() {
        let err = tokenize("x <- 'ab';").unwrap_err();
        assert_eq!(err.code(), "E005");
    }

    #[test]
    fn test_caractere_vide() {
        let err = tokenize("x <- '';").unwrap_err();
        assert_eq!(err.code(), "E005");
    }

    #[test]
    fn test_caractere_avec_echappement() {
        let tokens = tokenize(r#"c <- '\n';"#).unwrap();
        assert!(kinds(&tokens).contains(&Token::CharLit('\n')));
    }

    #[test]
    fn test_entier_trop_grand() {
        let err = tokenize("x <- 99999999999999999999;").unwrap_err();
        assert_eq!(err.code(), "E006");
    }

    #[test]
    fn test_operateurs_comparaison() {
        let tokens = tokenize("si (a vaut b) afficher(a); fsi").unwrap();
        assert!(kinds(&tokens).contains(&Token::Vaut));
        for (source, token) in [
            ("ne_vaut_pas", Token::NeVautPas),
            ("<", Token::Lt),
            (">", Token::Gt),
            ("<=", Token::Le),
            (">=", Token::Ge),
        ] {
            let tokens = tokenize(&format!("si (a {source} b) afficher(a); fsi")).unwrap();
            assert!(kinds(&tokens).contains(&token), "{source}");
        }
    }

    #[test]
    fn test_operateurs_arithmetiques() {
        let tokens = tokenize("x <- a + b - c * d / e;").unwrap();
        assert!(kinds(&tokens).contains(&Token::Plus));
        assert!(kinds(&tokens).contains(&Token::Minus));
        assert!(kinds(&tokens).contains(&Token::Star));
        assert!(kinds(&tokens).contains(&Token::Slash));
    }

    #[test]
    fn test_mots_cles_conditions_boucles() {
        let tokens = tokenize("si sinon sinon_si fsi choix_sur entre cas autre fchoix").unwrap();
        assert_eq!(
            kinds(&tokens),
            vec![
                Token::Si,
                Token::Sinon,
                Token::SinonSi,
                Token::FSi,
                Token::ChoixSur,
                Token::Entre,
                Token::Cas,
                Token::Autre,
                Token::FChoix,
                Token::Eof,
            ]
        );
        let tokens = tokenize(
            "boucle fboucle repeter jusqua tant_que pour variant_de descendant faire ffaire sortie continue",
        )
        .unwrap();
        assert_eq!(
            kinds(&tokens),
            vec![
                Token::Boucle,
                Token::FBoucle,
                Token::Repeter,
                Token::Jusqua,
                Token::TantQue,
                Token::Pour,
                Token::VariantDe,
                Token::Descendant,
                Token::Faire,
                Token::FFaire,
                Token::Sortie,
                Token::Continue,
                Token::Eof,
            ]
        );
    }

    #[test]
    fn test_mots_cles_sous_programmes() {
        let tokens =
            tokenize("fonction procedure algorithme debut fin renvoie saisir ligne_suivante")
                .unwrap();
        assert_eq!(
            kinds(&tokens),
            vec![
                Token::Fonction,
                Token::Procedure,
                Token::Algorithme,
                Token::Debut,
                Token::Fin,
                Token::Renvoie,
                Token::Saisir,
                Token::LigneSuivante,
                Token::Eof,
            ]
        );
    }

    #[test]
    fn test_mots_cles_sous_programmes_insensibles_a_la_casse() {
        let tokens = tokenize("FONCTION Debut FIN").unwrap();
        assert_eq!(kinds(&tokens)[0], Token::Fonction);
        assert_eq!(kinds(&tokens)[1], Token::Debut);
        assert_eq!(kinds(&tokens)[2], Token::Fin);
    }

    #[test]
    fn test_crochets_virgule_tableau() {
        let tokens = tokenize("declarer t : tableau_de 3 entier; t[0] <- 6;").unwrap();
        assert!(kinds(&tokens).contains(&Token::TyTableau));
        assert!(kinds(&tokens).contains(&Token::LBracket));
        assert!(kinds(&tokens).contains(&Token::RBracket));
        let tokens = tokenize("x <- f(a, b);").unwrap();
        assert!(kinds(&tokens).contains(&Token::Comma));
    }

    #[test]
    fn test_chaine_avec_guillemet_echappe() {
        // Exemple du cours (entrées-sorties) : `afficher ("AEIOUY\"");`.
        let tokens = tokenize(r#"afficher ("AEIOUY\"");"#).unwrap();
        assert!(kinds(&tokens).contains(&Token::StringLit("AEIOUY\"".to_string())));
        // Un `\` final ne doit pas avaler la fin de ligne.
        assert!(tokenize("\"a\\\n\"").is_err());
    }
}
