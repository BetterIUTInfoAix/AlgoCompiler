//! Système centralisé de gestion des erreurs du compilateur.
//!
//! Objectifs :
//! - ne plus utiliser `panic!` / `assert!` dans le lexer et le parser ;
//! - localiser chaque erreur (ligne / colonne) ;
//! - afficher un extrait de code avec un curseur `^^^` et une suggestion ;
//! - exposer un type unique [`CompileError`] utilisable avec `Result`.

use std::fmt;

/// Position d'un token ou d'une erreur dans le source.
///
/// `line` et `column` sont indexés à partir de 1 (convention éditeurs).
/// `length` est exprimée en caractères (pas en octets) pour l'affichage `^^^`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub column: usize,
    pub length: usize,
}

impl Span {
    pub fn new(line: usize, column: usize, length: usize) -> Self {
        Self {
            line: line.max(1),
            column: column.max(1),
            length: length.max(1),
        }
    }

    /// Position de fin de fichier (utilisée pour `Eof`).
    pub fn eof(source: &str) -> Self {
        let line = source.lines().count().max(1);
        let column = source
            .lines()
            .last()
            .map(|l| l.chars().count() + 1)
            .unwrap_or(1);
        Self::new(line, column, 1)
    }
}

/// Catégorie d'erreur. Chaque variante possède un code stable `E0xx`/`E1xx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// Caractère non reconnu par le lexer. Ex : `@`, `#`, `&`.
    UnknownCharacter(char),
    /// Chaîne ouverte avec `"` mais jamais fermée.
    UnterminatedString,
    /// Caractère ouvert avec `'` mais jamais fermé. Ex : `'a;`.
    UnterminatedChar,
    /// Contenu entre `'` qui n'est pas un seul caractère. Ex : `'ab'`, `''`.
    InvalidChar(String),
    /// Nombre entier trop grand pour être représenté en `i64`.
    NumberTooLarge(String),
    /// Token inattendu côté parser.
    UnexpectedToken { found: String, expected: String },
    /// Fin de fichier prématurée (il manquait quelque chose).
    UnexpectedEof { expected: String },
    /// Échec d'entrée/sortie (lecture du fichier source).
    Io(String),
    /// Appel avec un nombre d'arguments différent de la déclaration.
    /// Ex : `f()` pour `fonction f(x : in entier) renvoie entier`.
    /// (Détails en `Box` pour garder [`CompileError`] petit.)
    NombreArguments(Box<NombreArguments>),
}

/// Détails d'une erreur [`ErrorKind::NombreArguments`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombreArguments {
    /// « la fonction », « la procédure » ou « la fonction intégrée ».
    pub genre: String,
    pub routine: String,
    pub attendus: usize,
    pub fournis: usize,
    /// Paramètres attendus, tels qu'écrits dans l'en-tête
    /// (`x : in entier, t : in tableau_de entier`), vide si inconnus.
    pub parametres: String,
}

impl ErrorKind {
    /// Code stable pour la documentation et les tests.
    pub fn code(&self) -> &'static str {
        match self {
            ErrorKind::UnknownCharacter(_) => "E001",
            ErrorKind::UnterminatedString => "E003",
            ErrorKind::UnterminatedChar => "E004",
            ErrorKind::InvalidChar(_) => "E005",
            ErrorKind::NumberTooLarge(_) => "E006",
            ErrorKind::UnexpectedToken { .. } => "E101",
            ErrorKind::UnexpectedEof { .. } => "E102",
            ErrorKind::Io(_) => "E201",
            ErrorKind::NombreArguments(_) => "E401",
        }
    }

    /// Phase de compilation concernée.
    pub fn phase(&self) -> &'static str {
        match self {
            ErrorKind::UnknownCharacter(_)
            | ErrorKind::UnterminatedString
            | ErrorKind::UnterminatedChar
            | ErrorKind::InvalidChar(_)
            | ErrorKind::NumberTooLarge(_) => "lexique",
            ErrorKind::UnexpectedToken { .. } | ErrorKind::UnexpectedEof { .. } => "syntaxe",
            ErrorKind::Io(_) => "entrée/sortie",
            ErrorKind::NombreArguments(_) => "sémantique",
        }
    }

    /// Message principal (sans localisation ni aide).
    pub fn message(&self) -> String {
        match self {
            ErrorKind::UnknownCharacter(c) => format!("caractère inconnu {c:?}"),
            ErrorKind::UnterminatedString => {
                "chaîne de caractères non fermée (guillemet `\"` manquant)".to_string()
            }
            ErrorKind::UnterminatedChar => {
                "caractère non fermé (guillemet simple `'` manquant)".to_string()
            }
            ErrorKind::InvalidChar(raw) => format!(
                "contenu invalide entre guillemets simples {raw:?} — un seul caractère attendu"
            ),
            ErrorKind::NumberTooLarge(raw) => format!("nombre entier trop grand : {raw}"),
            ErrorKind::UnexpectedToken { found, expected } => {
                format!("token inattendu {found}, attendu {expected}")
            }
            ErrorKind::UnexpectedEof { expected } => {
                format!("fin de fichier inattendue, attendu {expected}")
            }
            ErrorKind::Io(msg) => msg.to_string(),
            ErrorKind::NombreArguments(detail) => {
                let NombreArguments {
                    genre,
                    routine,
                    attendus,
                    fournis,
                    parametres,
                } = detail.as_ref();
                let pluriel = |n: usize| if n > 1 { "s" } else { "" };
                let recus = if *fournis == 0 {
                    String::new()
                } else {
                    format!(" ({fournis} fourni{})", pluriel(*fournis))
                };
                if *attendus == 0 {
                    return format!("{genre} `{routine}` n'attend aucun argument{recus}");
                }
                let liste = if parametres.is_empty() {
                    String::new()
                } else {
                    format!(" : `{parametres}`")
                };
                format!(
                    "{genre} `{routine}` attend {attendus} argument{}{recus}{liste}",
                    pluriel(*attendus)
                )
            }
        }
    }
}

/// Erreur de compilation complète : nature + localisation + aide optionnelle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub kind: ErrorKind,
    pub span: Option<Span>,
    pub hint: Option<String>,
}

impl CompileError {
    pub fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            span: None,
            hint: None,
        }
    }

    pub fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        let h = hint.into();
        if !h.is_empty() {
            self.hint = Some(h);
        }
        self
    }

    // --- Constructeurs pratiques ---

    pub fn unknown_character(c: char, span: Span) -> Self {
        Self::new(ErrorKind::UnknownCharacter(c)).with_span(span).with_hint(
            "caractères attendus ici : `(`, `)`, `;`, `:`, `<-`, `\"...\"`, `'...'` ou un mot-clé",
        )
    }

    pub fn unterminated_string(span: Span) -> Self {
        Self::new(ErrorKind::UnterminatedString)
            .with_span(span)
            .with_hint("fermez la chaîne avec un guillemet `\"` sur la même ligne")
    }

    pub fn unterminated_char(span: Span) -> Self {
        Self::new(ErrorKind::UnterminatedChar)
            .with_span(span)
            .with_hint("fermez le caractère avec un guillemet simple `'` sur la même ligne")
    }

    pub fn invalid_char(raw: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::InvalidChar(raw.into()))
            .with_span(span)
            .with_hint(
                "un caractère primitif contient exactement un caractère : `'a'`, `'1'`, `' '`",
            )
    }

    pub fn number_too_large(raw: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::NumberTooLarge(raw.into()))
            .with_span(span)
            .with_hint("utilisez un nombre plus petit (64 bits maximum)")
    }

    pub fn unexpected_token(
        found: impl Into<String>,
        expected: impl Into<String>,
        span: Span,
    ) -> Self {
        Self::new(ErrorKind::UnexpectedToken {
            found: found.into(),
            expected: expected.into(),
        })
        .with_span(span)
    }

    pub fn unexpected_eof(expected: impl Into<String>, span: Span) -> Self {
        Self::new(ErrorKind::UnexpectedEof {
            expected: expected.into(),
        })
        .with_span(span)
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io(message.into()))
    }

    pub fn code(&self) -> &'static str {
        self.kind.code()
    }

    /// Localisation courte `ligne:colonne`, ou `None` si non localisée.
    pub fn location(&self) -> Option<String> {
        self.span.map(|s| format!("{}:{}", s.line, s.column))
    }

    /// Rendu une ligne, sans extrait de code (utile pour `Display` / logs).
    pub fn short(&self, filename: Option<&str>) -> String {
        let file = filename.unwrap_or("<source>");
        match self.span {
            Some(s) => format!(
                "[{}] erreur de {} à {}:{}:{} : {}{}",
                self.code(),
                self.kind.phase(),
                file,
                s.line,
                s.column,
                self.kind.message(),
                self.hint
                    .as_ref()
                    .map(|h| format!(" — aide : {h}"))
                    .unwrap_or_default(),
            ),
            None => format!(
                "[{}] erreur de {} : {}{}",
                self.code(),
                self.kind.phase(),
                self.kind.message(),
                self.hint
                    .as_ref()
                    .map(|h| format!(" — aide : {h}"))
                    .unwrap_or_default(),
            ),
        }
    }

    /// Rendu complet avec extrait de la ligne fautive et curseur `^^^`.
    ///
    /// Exemple :
    /// ```text
    /// Erreur [E101] erreur de syntaxe à hello.algo:1:1 : token inattendu
    /// l'identifiant `affichr`, attendu le symbole `<-` après un identifiant
    ///   |
    /// 1 | affichr("salut");
    ///   | ^^^^^^^ vouliez-vous dire `afficher` ?
    /// ```
    pub fn render(&self, source: &str, filename: Option<&str>) -> String {
        let mut out = String::from("Erreur ");
        out.push_str(&self.short(filename));

        let Some(span) = self.span else {
            return out;
        };
        let Some(line_text) = source.lines().nth(span.line.saturating_sub(1)) else {
            return out;
        };

        // Largeur du numéro de ligne pour aligner les `|`.
        let gutter = span.line.to_string().len().max(1);
        out.push('\n');
        out.push_str(&format!("{:>width$} |\n", "", width = gutter));
        out.push_str(&format!(
            "{:>width$} | {line_text}\n",
            span.line,
            width = gutter
        ));

        // Le décalage du curseur est calculé en caractères pour supporter l'UTF-8.
        let prefix_chars = line_text.chars().count();
        let start = (span.column.saturating_sub(1)).min(prefix_chars);
        let carets = "^".repeat(span.length.max(1));
        let hint = self
            .hint
            .as_ref()
            .map(|h| format!(" {h}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{:>width$} | {:<pad$}{carets}{hint}",
            "",
            "",
            width = gutter,
            pad = start,
        ));
        out
    }

    /// Affiche l'erreur sur `stderr` avec le contexte source.
    pub fn report(&self, source: &str, filename: Option<&str>) {
        eprintln!("{}", self.render(source, filename));
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.short(None))
    }
}

impl std::error::Error for CompileError {}

/// Alias pratique pour les fonctions du compilateur.
pub type CompileResult<T> = Result<T, CompileError>;

// --- Suggestions de mots-clés (sans dépendance externe) ---

/// Mots-clés reconnus par le lexer (à tenir synchronisés avec `scan_word`
/// dans `crate::lexer`).
const KEYWORDS: &[&str] = &[
    "afficher",
    "declarer",
    "constante",
    "saisir",
    "ligne_suivante",
    "fonction",
    "procedure",
    "algorithme",
    "debut",
    "fin",
    "renvoie",
    "entier",
    "entier_naturel",
    "reel",
    "booleen",
    "caractere",
    "string",
    "tableau_de",
    "vrai",
    "faux",
    "si",
    "sinon",
    "sinon_si",
    "fsi",
    "choix_sur",
    "entre",
    "cas",
    "autre",
    "fchoix",
    "boucle",
    "fboucle",
    "repeter",
    "jusqua",
    "tant_que",
    "pour",
    "variant_de",
    "descendant",
    "faire",
    "ffaire",
    "sortie",
    "continue",
    "ou",
    "ou_sinon",
    "et",
    "et_alors",
    "non",
    "vaut",
    "ne_vaut_pas",
];

/// Retourne le mot-clé le plus proche si la distance d'édition est petite.
///
/// La comparaison ignore la casse (`AFFICHR` → `afficher`).
pub fn suggest_keyword(word: &str) -> Option<&'static str> {
    let word = word.to_lowercase();
    let mut best: Option<(&'static str, usize)> = None;
    for &kw in KEYWORDS {
        let d = levenshtein(&word, kw);
        // Seuil : 2 erreurs max, ou 1/3 du mot pour les mots un peu plus longs.
        let threshold = 2.max(kw.len() / 3);
        if d <= threshold && best.map(|(_, b)| d < b).unwrap_or(true) {
            best = Some((kw, d));
        }
    }
    best.map(|(kw, _)| kw)
}

/// Distance de Levenshtein simple sur les `char` (suffit pour des mots-clés courts).
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min((cur[j] + 1).min(prev[j + 1] + 1)));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_contient_code_et_position() {
        let err = CompileError::unknown_character('@', Span::new(2, 5, 1));
        let s = err.short(Some("test.algo"));
        assert!(s.contains("E001"), "{s}");
        assert!(s.contains("2:5"), "{s}");
    }

    #[test]
    fn render_affiche_extrait_et_curseur() {
        let source = "afficher(\"ok\");\naffichr(\"ko\");\n";
        let err = CompileError::unexpected_token(
            "l'identifiant `affichr`",
            "le symbole `<-` après un identifiant",
            Span::new(2, 1, 6),
        )
        .with_hint("vouliez-vous dire `afficher` ?");
        let rendered = err.render(source, Some("test.algo"));
        assert!(rendered.contains("2 | affichr"), "{rendered}");
        assert!(rendered.contains("^^^^^^"), "{rendered}");
        assert!(rendered.contains("afficher"), "{rendered}");
    }

    #[test]
    fn render_sans_span_ne_panique_pas() {
        let err = CompileError::io("fichier introuvable");
        assert!(err.render("vide", None).contains("E201"));
    }

    #[test]
    fn suggestion_proche() {
        assert_eq!(suggest_keyword("affichr"), Some("afficher"));
        assert_eq!(suggest_keyword("AFFICHR"), Some("afficher"));
        assert_eq!(suggest_keyword("declar"), Some("declarer"));
        assert_eq!(suggest_keyword("xyz"), None);
    }

    #[test]
    fn eof_span_est_coherent() {
        let span = Span::eof("a\nb");
        assert_eq!((span.line, span.column), (2, 2));
    }
}
